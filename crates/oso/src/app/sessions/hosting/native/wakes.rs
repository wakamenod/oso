//! A worker's turn end wakes its space's orchestrator (ADR 0302, steps 2a and 4): the end is
//! kept for the space, and its wake is written to a native orchestrator's standard input once
//! nothing holds it, as oso's own row, never the person's, or typed into a TUI one's input box
//! (`tui`).
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - The rules are the pure wake module's: this only gives it the facts and carries out what it
//!   says.
//! - A worker is a hosted session whose `parent` is an orchestrator of its space, current or
//!   earlier, and that is no orchestrator itself; its end is kept for the space, and goes to the
//!   space's current orchestrator while it runs. A stopped orchestrator's wake waits, and the
//!   space's row in *Spaces* says so.
//! - A worker's rule is its own, given with `session-wake` and kept in the sessions record, else
//!   `[sessions] wake` (step 2b). With `[sessions] wakes = false` no end is kept, and a waiting
//!   wake is dropped, said once; with one orchestrator's wakes off (`session-wakes-toggle`), the
//!   same for its space, and its modeline says `wakes off`.
//! - It goes after the person's: never while a turn runs or the orchestrator is not running,
//!   while the person's messages wait, a request waits on the person, the queue is paused, or
//!   the person typed in the last 20 s into a composer that holds text.
//! - An end that went well while the worker's own queue goes on is held (`going_on`): one wake
//!   comes, after the last turn.
//! - The `all` barrier counts the workers whose turn runs, native or TUI.
//! - The log says, at debug under its own target, what each end came to and why a wake waits:
//!   keys and flags, no name and no text.

mod carried;
mod going_on;
mod letters;
mod report;
mod tui;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use super::Native;
use crate::app::App;
use crate::channel::protocol::sessions::RunMode;
use crate::sessions::driver::event::Event;
use crate::sessions::hosted::Hosted;
use crate::sessions::identity::SessionId;
use crate::sessions::native::ending::{TurnEnd, TurnWatch};
use crate::sessions::native::letters::Letter;
use crate::sessions::native::queue::Run;
use crate::sessions::spaces::SpaceId;
use crate::sessions::tools::runs_natively;
use crate::sessions::tools::wake::Off;
use crate::sessions::wake::{Ending, Failure, Holds, Next, Rule, State, Wakes, Why};
use crate::sessions::worker::SessionKey;

/// The log's target.
const TARGET: &str = "oso::wakes";

/// The wakes that wait, one a space, and when one that waits on the clock may go.
#[derive(Debug, Default)]
pub(super) struct Waking {
    spaces: HashMap<SpaceId, Wakes>,
    /// Why each space's wake waited at the last look.
    why: HashMap<SpaceId, Why>,
    /// The earliest a wake that waits on the clock may go.
    retry: Option<Instant>,
    /// The TUI sessions whose turn the person interrupted: its end is theirs.
    interrupted: HashSet<SessionKey>,
    /// Whether a wake waits on a TUI orchestrator's box or turn, which may change with no
    /// event, as a terminal no window shows takes its screen before the loop waits.
    on_tui: bool,
    /// When a message of another agent's that waits on the clock may go (ADR 0370).
    letters: Option<Instant>,
    /// Those a restart carried, until its sessions are resumed or looked for.
    carried_letters: Vec<(SessionId, Letter)>,
}

/// A native session's turn as it goes, and its ends not yet kept.
#[derive(Debug, Default)]
pub(super) struct Turn {
    watch: TurnWatch,
    pub(super) ends: Vec<TurnEnd>,
    /// A turn ended by the person's interrupt since the last look: only a report it left is told.
    persons: bool,
    /// A message that waited started the next turn after the last of `ends`.
    goes_on: bool,
}

/// Gives `native`'s turn `event`, before its rows take it: the end it says waits to be kept,
/// unless the person's interrupt caused it (ADR 0302, section 1), the oso before told it, as
/// it is not `new`, or no turn began, as another agent's message was refused and waits again.
pub(super) fn watch_turn(native: &mut Native, event: &Event, new: bool) {
    let new = new && !native.letter_refused(event);
    if let Some(end) = native.turn.watch.event(event)
        && new
    {
        native.turn.goes_on = false;
        if native.interrupt.interrupting() {
            native.turn.persons = true;
            return;
        }
        let ends = &mut native.turn.ends;
        // Held, the turn before went on with this one.
        let end = match native.opencode.is_some().then(|| ends.pop()).flatten() {
            Some(before) => before.joined(end),
            None => end,
        };
        ends.push(end);
    }
}

impl App {
    /// Whether an end of native session `key` waits in this oso to wake its orchestrator, or
    /// to be told with the next wake.
    pub(super) fn wake_waits_for(&self, key: SessionKey) -> bool {
        let natives = &self.hosting.natives;
        let unkept = (natives.map.get(&key)).is_some_and(|native| !native.turn.ends.is_empty());
        unkept
            || (self.hosting.table().get(key)).is_some_and(|worker| {
                (natives.waking.spaces.values()).any(|wakes| wakes.waits_for(&worker.id))
            })
    }

    /// The native sessions' turn ends since the last look are kept: a worker's for its space's
    /// orchestrator.
    pub(in crate::app) fn keep_turn_ends(&mut self) {
        self.list_reports_of_ended();
        let ended: Vec<(SessionKey, Vec<TurnEnd>, bool)> = (self.hosting.natives.map.iter_mut())
            .filter(|(_, native)| {
                !native.turn.ends.is_empty() && !super::opencode::holds_ends(native)
            })
            .map(|(key, native)| {
                let goes_on = native.takes_going_on();
                (*key, std::mem::take(&mut native.turn.ends), goes_on)
            })
            .collect();
        for (key, ends, goes_on) in ended {
            for end in ends {
                let numbers = (end.took, end.cost_usd);
                self.keep_end(key, end.state, numbers, Some(&end.sent_to), goes_on);
            }
        }
    }

    /// Native session `key`'s process ended, `failed` with `status` and not as the person or a
    /// resume asked: a worker's failure is kept as its turn's end, and any end may free the
    /// ends that waited for it.
    pub(in crate::app::sessions::hosting) fn wake_on_process_end(
        &mut self,
        key: SessionKey,
        failed: bool,
        status: Option<i32>,
    ) {
        // Its turn's end, if it ended first.
        self.keep_turn_ends();
        if failed {
            let state = State::Failed(Failure::ProcessEnded(status));
            self.keep_end(key, state, (None, None), None, false);
        }
        self.wake_worker_gone(key);
    }

    fn keep_end(
        &mut self,
        key: SessionKey,
        state: State,
        (took, cost_usd): (Option<Duration>, Option<f64>),
        sent_to: Option<&[String]>,
        goes_on: bool,
    ) {
        let Some(configured) = self.configuration.wake_rule() else {
            return;
        };
        let Some(worker) = self.hosting.table().get(key) else {
            return;
        };
        let Some((at, space)) = self.wake_space_of(worker) else {
            return;
        };
        if self.orchestrator_wakes_off(at) {
            return;
        }
        let rule = worker.wake.rule.unwrap_or(configured);
        let names = self.orchestrator_names(at, worker);
        let reported = sent_to.map(|sent| sent.iter().any(|to| names.contains(to)));
        let ending = Ending {
            worker: worker.id.clone(),
            name: worker.name.clone(),
            state,
            took,
            cost_usd,
            reported,
            report: self.hosting.new_report(&worker.id),
        };
        let (id, left) = (worker.id.clone(), ending.report);
        let all = rule == Rule::All && self.workers_working(at, Some(key));
        let waking = &mut self.hosting.natives.waking;
        let wakes = waking.spaces.entry(space).or_default();
        let kept = match goes_on {
            true => wakes.goes_on(ending, rule, all),
            false => wakes.ended(ending, rule, all),
        };
        let told = left.is_some_and(|number| wakes.tells(&id, number));
        log::debug!(target: TARGET, "session {key:?} ended in space {at}: {kept:?}");
        if told {
            self.hosting.report_told(&id);
        }
        self.draw_wake(at);
    }

    /// Native session `key`'s process ended: with no other worker of its space in a turn, the
    /// ends the `all` barrier held wake (ADR 0302, section 3).
    fn wake_worker_gone(&mut self, key: SessionKey) {
        let Some(worker) = self.hosting.table().get(key) else {
            return;
        };
        let Some((at, space)) = self.wake_space_of(worker) else {
            return;
        };
        let working = self.workers_working(at, Some(key));
        if let Some(wakes) = self.hosting.natives.waking.spaces.get_mut(&space) {
            wakes.all_changed(working);
            self.draw_wake(at);
        }
    }

    /// The space whose orchestrator hosted session `worker` works for, current or earlier; none
    /// for an orchestrator, or a session no orchestrator started (ADR 0302, step 3).
    pub(in crate::app) fn workers_space(&self, worker: &Hosted) -> Option<SpaceId> {
        self.wake_space_of(worker).map(|(_, id)| id)
    }

    /// The rule hosted session `session`'s turn ends wake by: its own, else the person's
    /// default, whether wakes are on or off.
    pub(in crate::app) fn wake_rule_of(&self, session: &Hosted) -> Rule {
        (session.wake.rule).unwrap_or_else(|| self.configuration.default_wake_rule())
    }

    /// Who turned off the wakes that would go to orchestrator `session`: the configuration,
    /// for every orchestrator, or the person's toggle, for it.
    pub(in crate::app) fn wakes_off_for(&self, session: &Hosted) -> Option<Off> {
        if self.configuration.wake_rule().is_none() {
            Some(Off::Configured)
        } else {
            session.wake.off.then_some(Off::Yours)
        }
    }

    /// Whether a worktree session started now as `mode` asks runs natively, as a trusted
    /// worktree with a brief does under `[sessions] mode`.
    pub(in crate::app) fn natively(&self, mode: Option<RunMode>) -> bool {
        runs_natively(mode, self.configuration.native_sessions(), true)
    }

    /// Whether a session the person starts now from `starter`, natively if `native`, wakes it at its turn's end, for
    /// the brief's report-back line (ADR 0302, section 7, as amended): the default rule wakes on a turn that ended
    /// well, wakes are on, for it too, it is its space's current orchestrator, and both run natively.
    pub(in crate::app) fn wakes_starter(&self, starter: &Hosted, native: bool) -> bool {
        native
            && starter.native
            && self.configuration.default_wake_rule().wakes_on_a_good_end()
            && self.takes_wakes(starter)
    }

    /// Whether orchestrator `session` is woken at all: it is its space's current one, and its wakes are on.
    fn takes_wakes(&self, session: &Hosted) -> bool {
        self.wakes_off_for(session).is_none()
            && self.watch.spaces().orchestrated_by(&session.id).is_some()
    }

    /// The space whose orchestrator hosted session `worker` works for, current or earlier, and
    /// its id; none for an orchestrator, or a session no orchestrator started.
    fn wake_space_of(&self, worker: &Hosted) -> Option<(usize, SpaceId)> {
        let spaces = self.watch.spaces();
        if spaces.orchestrated_by(&worker.id).is_some() {
            return None;
        }
        let parent = worker.parent.as_ref()?;
        let at = spaces.orchestrated_by(parent).or_else(|| {
            (0..spaces.iter().count())
                .find(|&at| (spaces.stored(at)).is_some_and(|s| s.earlier.contains(parent)))
        })?;
        Some((at, spaces.stored(at)?.id.clone()))
    }

    /// The names a worker's `SendMessage` reaches its orchestrator by: the space `at`'s current
    /// orchestrator's and the one that started `worker`'s, as Claude Code knows them.
    fn orchestrator_names(&self, at: usize, worker: &Hosted) -> Vec<String> {
        let current = (self.watch.spaces().stored(at)).and_then(|s| s.orchestrator.clone());
        let table = self.hosting.table();
        [current.as_ref(), worker.parent.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|id| table.iter().find(|session| session.id == *id))
            .map(|session| self.messaging_name(session))
            .collect()
    }

    /// After each event, once the person's queues went: each space's wake that is due goes to
    /// its running orchestrator, native or TUI, if nothing holds it.
    pub(super) fn send_waiting_wakes(&mut self) {
        self.keep_turn_ends();
        self.let_go_ended();
        self.hosting.natives.waking.on_tui = false;
        if self.hosting.natives.waking.spaces.is_empty() {
            return;
        }
        if self.configuration.wake_rule().is_none() {
            return self.drop_all_wakes();
        }
        let now = Instant::now();
        self.hosting.natives.waking.retry = None;
        let due: Vec<SpaceId> = (self.hosting.natives.waking.spaces.iter())
            .filter(|(_, wakes)| wakes.due())
            .map(|(id, _)| id.clone())
            .collect();
        for id in due {
            self.send_wake(&id, now);
        }
    }

    /// Space `id`'s due wake goes to its running orchestrator now, unless something holds it.
    fn send_wake(&mut self, id: &SpaceId, now: Instant) {
        let Some(at) = self.watch.spaces().find(id) else {
            return;
        };
        // A stopped orchestrator's wake waits.
        let Some(key) = self.live_orchestrator(at) else {
            return;
        };
        let native = self.hosting.natives.map.contains_key(&key);
        let holds = if native {
            self.wake_holds(key, now)
        } else {
            self.tui_wake_holds(key)
        };
        let waking = &mut self.hosting.natives.waking;
        let Some(wakes) = waking.spaces.get_mut(id) else {
            return;
        };
        let changed = match wakes.next(holds, now) {
            Next::Nothing => waking.why.remove(id).is_some(),
            Next::Wait(why) => {
                let changed = waking.why.insert(id.clone(), why) != Some(why);
                if changed {
                    log::debug!(target: TARGET, "space {at}'s wake waits: {why:?}");
                }
                if let Why::Typing(left) | Why::Minute(left) | Why::Hour(left) = why {
                    let at = now + left;
                    waking.retry = Some(waking.retry.map_or(at, |retry| retry.min(at)));
                } else if !native {
                    // A terminal's box may empty with no event: looked at before each wait.
                    waking.on_tui = true;
                }
                changed
            }
            Next::Go => {
                waking.why.remove(id);
                let Some(notice) = wakes.take(now) else {
                    return;
                };
                log::debug!(target: TARGET, "space {at}'s wake goes to {key:?}");
                if !native {
                    self.type_wake(key, id, &notice);
                } else if !self.write_wake(key, &notice.text(), &notice.summary()) {
                    self.editor
                        .error("oso's wake was not written; the ends it held are lost");
                }
                // Its row, also when only the clock brought it.
                self.request_redraw();
                true
            }
        };
        if native {
            self.draw_queue(key);
        } else if changed {
            self.sessions_views_stale();
        }
    }

    /// What holds a wake for native orchestrator `key` at `now`.
    fn wake_holds(&self, key: SessionKey, now: Instant) -> Holds {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return Holds {
                busy: true,
                ..Holds::default()
            };
        };
        let turn = self.turn(key);
        let busy = turn.is_none_or(|turn| turn.busy || turn.run != Run::Running || turn.leaving);
        let queue = native.composing.queue();
        // A draft is not interrupted while the person writes it; an empty composer holds none.
        let typed_ago = (!self.composer_empty(key))
            .then(|| self.person_typed_at().last)
            .flatten()
            .map(|at| now.saturating_duration_since(at));
        Holds {
            off: (self.hosting.table().get(key)).is_some_and(|session| session.wake.off),
            busy,
            persons_queued: !queue.is_empty(),
            request: self.native_asks_person(key),
            paused: queue.paused().is_some(),
            typed_ago,
        }
    }

    /// Wakes went off: every waiting wake is dropped, said once.
    fn drop_all_wakes(&mut self) {
        let waking = &mut self.hosting.natives.waking;
        let kept = Waking {
            letters: waking.letters,
            carried_letters: std::mem::take(&mut waking.carried_letters),
            ..Waking::default()
        };
        let waking = std::mem::replace(waking, kept);
        let dropped: usize = (waking.spaces.into_values())
            .map(|mut wakes| wakes.drop_waiting())
            .sum();
        if dropped > 0 {
            self.editor.message(format!(
                "Wakes are off: oso's waiting wake of {dropped} worker(s) was dropped"
            ));
        }
        self.draw_wakes_of_all();
    }

    /// `d` on the wake's row in native orchestrator `key`'s queue: its ends are dropped, said in
    /// the echo area.
    pub(super) fn drop_wake(&mut self, key: SessionKey) {
        let Some(id) = self.wake_space_for(key) else {
            return;
        };
        let waking = &mut self.hosting.natives.waking;
        let dropped = (waking.spaces.get_mut(&id)).map_or(0, Wakes::drop_waiting);
        waking.why.remove(&id);
        self.editor.message(format!(
            "oso's wake was dropped, with the ends of {dropped} worker(s)"
        ));
        self.draw_queue(key);
    }

    /// The space session `key` is the current orchestrator of.
    fn wake_space_for(&self, key: SessionKey) -> Option<SpaceId> {
        let id = &self.hosting.table().get(key)?.id;
        let spaces = self.watch.spaces();
        let at = spaces.orchestrated_by(id)?;
        Some(spaces.stored(at)?.id.clone())
    }

    /// The row of the wake that waits for native orchestrator `key`, under its queue: its words
    /// and why it waits.
    pub(super) fn wake_row(&self, key: SessionKey) -> Option<String> {
        let id = self.wake_space_for(key)?;
        let waking = &self.hosting.natives.waking;
        let wakes = waking.spaces.get(&id).filter(|wakes| !wakes.is_empty())?;
        let (what, why) = match waking.why.get(&id) {
            Some(why) => ("Woken by oso", format!(" · {}", why_said(*why))),
            // Ends that wake no one yet.
            None if !wakes.due() => ("To tell with the next wake", String::new()),
            None => ("Woken by oso", String::new()),
        };
        Some(format!(
            "  ▸ {what} · {}{why} · d drops it\n",
            wakes.summary()
        ))
    }

    /// What orchestrator `key`'s modeline says of its wake: how long it waits past the rates
    /// (ADR 0302, section 5).
    pub(in crate::app) fn wake_note(&self, key: SessionKey) -> Option<String> {
        let id = self.wake_space_for(key)?;
        if (self.hosting.table().get(key)).is_some_and(|session| session.wake.off) {
            return Some("wakes off".to_owned());
        }
        match self.hosting.natives.waking.why.get(&id)? {
            Why::Minute(left) | Why::Hour(left) => Some(format!("wake waits {}", minutes(*left))),
            _ => None,
        }
    }

    /// Whether the person turned off the wakes of space `at`'s current orchestrator.
    fn orchestrator_wakes_off(&self, at: usize) -> bool {
        (self.orchestrator_of(at))
            .and_then(|key| self.hosting.table().get(key))
            .is_some_and(|session| session.wake.off)
    }

    /// `session-wake` on session `key` (step 2b): a worker's turn ends wake its orchestrator by
    /// the rule `name` from now on, kept in the sessions record.
    pub(in crate::app) fn set_session_wake(&mut self, key: SessionKey, name: &str) {
        let Some(rule) = Rule::parse(name) else {
            return self.editor.message(format!("No wake rule {name:?}"));
        };
        let Some(session) = self.hosting.table().get(key) else {
            return;
        };
        if self.wake_space_of(session).is_none() {
            return self
                .editor
                .message("Only a worker of a space's orchestrator wakes it");
        }
        if let Some(session) = self.hosting.table.get_mut(key) {
            session.wake.rule = Some(rule);
        }
        self.remember_sessions();
        self.editor.message(format!(
            "Its turn ends wake its orchestrator by the rule {}",
            rule.name()
        ));
    }

    /// `session-wakes-toggle` on session `key` (step 2b): a space's orchestrator's wakes go off,
    /// its waiting wake dropped, or come back on; kept in the sessions record.
    pub(in crate::app) fn toggle_session_wakes(&mut self, key: SessionKey) {
        let Some(id) = self.wake_space_for(key) else {
            return self
                .editor
                .message("Only a space's orchestrator has wakes to turn off");
        };
        let Some(session) = self.hosting.table.get_mut(key) else {
            return;
        };
        session.wake.off ^= true;
        let off = session.wake.off;
        self.remember_sessions();
        let said = if off {
            let waking = &mut self.hosting.natives.waking;
            waking.why.remove(&id);
            match (waking.spaces.get_mut(&id)).map_or(0, Wakes::drop_waiting) {
                0 => "Wakes are off for this orchestrator".to_owned(),
                n => format!(
                    "Wakes are off for this orchestrator: the wake of {n} worker(s) was dropped"
                ),
            }
        } else {
            "Wakes are on for this orchestrator".to_owned()
        };
        self.editor.message(said);
        if self.hosting.natives.map.contains_key(&key) {
            self.draw_queue(key);
        }
        self.request_redraw();
    }

    /// When a wake, or a message of another agent's, that waits on the clock may go.
    pub(in crate::app) fn wakes_deadline(&self) -> Option<Instant> {
        let waking = &self.hosting.natives.waking;
        [waking.retry, waking.letters].into_iter().flatten().min()
    }

    /// Before the loop waits: a wake that waited on the clock looks again once its time came,
    /// and one that waits on a TUI orchestrator each time, with no event to bring either.
    pub(in crate::app) fn wakes_due(&mut self) {
        let clock = self.wakes_deadline().is_some_and(|at| at <= Instant::now());
        if clock || self.hosting.natives.waking.on_tui {
            self.send_waiting_letters();
            self.send_waiting_wakes();
        }
    }

    /// Space `at`'s orchestrator's queue, which shows the wake, is drawn again, if it is native;
    /// a TUI one's modeline and the space's row in *Spaces* are, with the list.
    fn draw_wake(&mut self, at: usize) {
        if let Some(key) = self.orchestrator_of(at)
            && self.hosting.natives.map.contains_key(&key)
        {
            self.draw_queue(key);
        }
        self.sessions_views_stale();
    }

    /// Whether ends wait for space `id` while its orchestrator does not run, as its row in
    /// *Spaces* says (ADR 0302, section 4).
    pub(in crate::app) fn wake_waits_stopped(&self, id: &SpaceId) -> bool {
        let waits = (self.hosting.natives.waking.spaces.get(id)).is_some_and(|w| !w.is_empty());
        waits
            && (self.watch.spaces().find(id)).is_some_and(|at| self.live_orchestrator(at).is_none())
    }

    fn draw_wakes_of_all(&mut self) {
        let count = self.watch.spaces().iter().count();
        for at in 0..count {
            self.draw_wake(at);
        }
    }
}

/// Why a wake waits, as its row says it.
fn why_said(why: Why) -> String {
    match why {
        Why::Off => "wakes off".to_owned(),
        Why::Busy => "after the turn".to_owned(),
        Why::PersonsQueued => "after your messages".to_owned(),
        Why::Request => "after the request".to_owned(),
        Why::Paused => "the queue is paused".to_owned(),
        Why::Typing(_) => "while you type".to_owned(),
        Why::Minute(left) | Why::Hour(left) => format!("in {}", minutes(left)),
    }
}

/// `left`, in whole minutes rounded up, at least one: `4m`.
fn minutes(left: Duration) -> String {
    format!("{}m", left.as_secs().div_ceil(60).max(1))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Why, minutes, why_said};

    #[test]
    fn session_wake_offers_the_rules_by_their_names() {
        use crate::commands::agent_sessions::WAKE_RULES;
        use crate::sessions::wake::Rule;
        let offered: Vec<&str> = WAKE_RULES.iter().map(|(name, _)| *name).collect();
        let every: Vec<&str> = Rule::EVERY.iter().map(|rule| rule.name()).collect();
        assert_eq!(offered, every);
        assert!(offered.iter().all(|name| Rule::parse(name).is_some()));
    }

    #[test]
    fn a_wait_is_said_in_whole_minutes() {
        assert_eq!(minutes(Duration::from_secs(0)), "1m");
        assert_eq!(minutes(Duration::from_secs(61)), "2m");
        assert_eq!(minutes(Duration::from_secs(240)), "4m");
        assert_eq!(why_said(Why::Hour(Duration::from_secs(600))), "in 10m");
        assert_eq!(why_said(Why::PersonsQueued), "after your messages");
    }
}
