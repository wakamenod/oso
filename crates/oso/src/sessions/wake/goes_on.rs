//! An end that went well while a message waits in the worker's own queue (ADR 0302, section 1, as
//! amended): it wakes no one yet, as the worker goes on with that message, and is held until it
//! goes on no more.
//!
//! Must not depend on: threads, the stream, the UI or the app; the caller says who goes on.
//!
//! - It is never lost: the next end of the worker's joins it, and where none comes, as the message
//!   was taken back or the session ended, [`Wakes::over`] lets it wake.

use super::{Ending, Entry, Kept, MAX_WORKERS, Rule, SessionId, Wakes};

impl Wakes {
    /// A worker's turn ended under `rule`, and its next message goes by itself. A failed end is not
    /// held, nor one that would wake no one: [`Wakes::ended`] keeps it.
    pub fn goes_on(&mut self, ending: Ending, rule: Rule, all_still_working: bool) -> Kept {
        let held = match rule {
            Rule::End | Rule::All => true,
            Rule::Failure => ending.report.is_some(),
            Rule::Quiet | Rule::None => false,
        };
        if ending.state.failed() || !held {
            return self.ended(ending, rule, all_still_working);
        }
        let barrier = rule == Rule::All;
        if let Some(entry) = (self.waiting.iter_mut()).find(|e| e.ending.worker == ending.worker) {
            entry.ends = entry.ends.saturating_add(1);
            // One that wakes already goes as it would have.
            entry.goes_on = !entry.wakes;
            entry.barrier = barrier && !entry.wakes;
            let report = ending.report.or(entry.ending.report);
            entry.ending = Ending { report, ..ending };
        } else if self.waiting.len() < MAX_WORKERS {
            self.waiting.push(Entry {
                ending,
                ends: 1,
                wakes: false,
                barrier,
                goes_on: true,
            });
        } else {
            // Only counted, it could not be let go later.
            self.more += 1;
            self.more_wakes = true;
        }
        match self.due() {
            true => Kept::Wakes,
            false => Kept::Listed,
        }
    }

    /// The workers whose end is held as they go on.
    pub fn going_on(&self) -> impl Iterator<Item = &SessionId> {
        (self.waiting.iter())
            .filter(|entry| entry.goes_on)
            .map(|entry| &entry.ending.worker)
    }

    /// `worker` goes on no more, and no end of its said so: the one held wakes, or waits for the
    /// others with rule `all`, if `all_still_working`.
    pub fn over(&mut self, worker: &SessionId, all_still_working: bool) {
        let held = (self.waiting.iter_mut()).find(|e| e.goes_on && e.ending.worker == *worker);
        let Some(entry) = held else {
            return;
        };
        entry.goes_on = false;
        if entry.barrier {
            self.all_changed(all_still_working);
        } else {
            entry.wakes = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::{Failure, Holds, Next, State};
    use super::{Ending, Kept, MAX_WORKERS, Rule, SessionId, Wakes};

    fn id(n: u8) -> SessionId {
        SessionId::from_random([n; 16])
    }

    fn end(n: u8, state: State, report: Option<u64>) -> Ending {
        Ending {
            worker: id(n),
            name: format!("w{n}"),
            state,
            took: None,
            cost_usd: None,
            reported: None,
            report,
        }
    }

    fn good(n: u8) -> Ending {
        end(n, State::TurnEnded, None)
    }

    /// What the one wake says that is due now.
    fn told(wakes: &mut Wakes) -> String {
        let now = Instant::now();
        assert_eq!(wakes.next(Holds::default(), now), Next::Go);
        let text = wakes.take(now).expect("due").text();
        assert!(wakes.is_empty(), "one wake tells it all");
        text
    }

    #[test]
    fn an_end_with_a_message_after_it_wakes_with_the_last_one() {
        for rule in [Rule::End, Rule::All] {
            let mut wakes = Wakes::default();
            assert_eq!(wakes.goes_on(good(1), rule, false), Kept::Listed);
            assert_eq!(wakes.goes_on(good(1), rule, false), Kept::Listed);
            assert!(!wakes.due(), "{rule:?}");
            assert_eq!(wakes.ended(good(1), rule, false), Kept::Wakes);
            assert_eq!(wakes.going_on().count(), 0);
            let text = told(&mut wakes);
            assert!(
                text.contains("the last of 3 ends this note tells"),
                "{text}"
            );
        }
    }

    #[test]
    fn a_failed_end_wakes_at_once() {
        for rule in [Rule::End, Rule::Failure, Rule::All] {
            let mut wakes = Wakes::default();
            wakes.goes_on(good(1), rule, false);
            let failed = end(1, State::Failed(Failure::ApiError), None);
            assert_eq!(wakes.goes_on(failed, rule, false), Kept::Wakes);
            assert_eq!(wakes.going_on().count(), 0);
        }
    }

    /// The message was taken back or refused, its turn was interrupted, or the session ended.
    #[test]
    fn with_no_other_end_the_one_held_wakes_once_the_worker_goes_on_no_more() {
        let mut wakes = Wakes::default();
        wakes.goes_on(good(1), Rule::End, false);
        wakes.over(&id(2), false);
        assert!(!wakes.due(), "another worker's is not its");
        assert_eq!(wakes.going_on().collect::<Vec<_>>(), [&id(1)]);
        wakes.over(&id(1), false);
        assert!(told(&mut wakes).contains("w1: turn ended"));
        wakes.over(&id(1), false);
        assert!(wakes.is_empty());
    }

    #[test]
    fn with_all_the_others_wait_for_a_worker_that_goes_on_and_it_for_them() {
        let mut wakes = Wakes::default();
        wakes.goes_on(good(1), Rule::All, true);
        // The other ends while the first goes on, which works.
        assert_eq!(wakes.ended(good(2), Rule::All, true), Kept::Listed);
        wakes.all_changed(false);
        assert!(wakes.due());
        let held = wakes.take(Instant::now()).expect("the other's");
        assert!(!held.text().contains("w1"), "{}", held.text());
        wakes.over(&id(1), true);
        assert!(!wakes.due(), "a third works");
        wakes.all_changed(false);
        assert!(wakes.due());
    }

    #[test]
    fn a_wake_for_another_worker_leaves_the_held_end() {
        let mut wakes = Wakes::default();
        wakes.goes_on(good(1), Rule::End, false);
        wakes.ended(good(2), Rule::End, false);
        let text = wakes.take(Instant::now()).expect("due").text();
        assert!(text.contains("w2") && !text.contains("w1"), "{text}");
        assert!(wakes.waits_for(&id(1)));
    }

    #[test]
    fn an_end_that_wakes_already_is_not_held_by_a_later_one() {
        let mut wakes = Wakes::default();
        wakes.ended(good(1), Rule::End, false);
        assert_eq!(wakes.goes_on(good(1), Rule::End, false), Kept::Wakes);
        assert_eq!(wakes.going_on().count(), 0);
    }

    #[test]
    fn under_failure_only_a_report_is_held() {
        let mut wakes = Wakes::default();
        assert_eq!(wakes.goes_on(good(1), Rule::Failure, false), Kept::Ignored);
        assert!(wakes.is_empty());
        let report = end(1, State::TurnEnded, Some(2));
        assert_eq!(wakes.goes_on(report, Rule::Failure, false), Kept::Listed);
        // The last end left no new one, and is not kept.
        assert_eq!(wakes.ended(good(1), Rule::Failure, false), Kept::Ignored);
        wakes.over(&id(1), false);
        assert!(told(&mut wakes).contains("report 2"));
    }

    #[test]
    fn one_past_the_most_is_counted_and_wakes() {
        let mut wakes = Wakes::default();
        for n in 0..u8::try_from(MAX_WORKERS).unwrap() {
            wakes.ended(good(n), Rule::Quiet, false);
        }
        assert_eq!(wakes.goes_on(good(200), Rule::End, false), Kept::Wakes);
    }

    #[test]
    fn a_restart_carries_a_held_end_as_held() {
        let now = Instant::now();
        let mut wakes = Wakes::default();
        wakes.goes_on(good(1), Rule::End, false);
        let mut back = Wakes::from_carried(wakes.carried(now), now);
        assert!(!back.due());
        back.over(&id(1), false);
        assert!(back.due());
    }
}
