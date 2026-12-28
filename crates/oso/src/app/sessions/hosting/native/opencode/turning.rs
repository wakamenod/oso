//! The turns opencode starts itself, in the app (ADR 0341, step 6.8): what its plugin says of them is
//! given to the session as its stream's events are, and an interrupt goes the way its turn takes.
//!
//! Must not depend on: how a frame is drawn. The rules are `driver::opencode::turns`'s.
//!
//! - An interrupt is `session/cancel` for the turn of oso's prompt, and the plugin's for a turn of
//!   opencode's own, which a cancel does nothing to. Which one is judged each time it is sent.
//! - Neither reaches a subagent, so with no turn of the session's own the person's interrupt is told to
//!   each subagent's (step 6.9). opencode may then start a turn about it, which is one of its own.
//! - The session works as long as any session of its process does, a subagent's too, and its turn's end
//!   wakes nobody before that. So does the end of a turn whose request was denied with words, until
//!   those were answered, or wait for the person themselves.

use std::time::{Duration, Instant};

use super::super::Native;
use crate::app::App;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::opencode::plugin::lines::How;
use crate::sessions::driver::opencode::plugin::state::Change;
use crate::sessions::driver::opencode::turns::{Do, Seen, Turns};
use crate::sessions::driver::request::Request;
use crate::sessions::native::queue::Queue;
use crate::sessions::state::Target;
use crate::sessions::stream::cancel_turns;
use crate::sessions::worker::SessionKey;

/// How long the turns with no prompt of oso's have to stop as oso exits, once the plugin was told: measured,
/// a command of theirs is gone within 40 ms, and oso reads no word of it then (ADR 0341, step 6.8).
const OWN_WAIT: Duration = Duration::from_millis(100);

/// What is left of [`OWN_WAIT`] at `now` for the turns whose plugins were told at `told`: nothing if none
/// was.
fn own_left(told: Option<Instant>, now: Instant) -> Duration {
    told.map_or(Duration::ZERO, |told| {
        (told + OWN_WAIT).saturating_duration_since(now)
    })
}

/// What the app keeps of the turns of a process on opencode.
#[derive(Debug, Default)]
pub(in crate::app::sessions::hosting::native) struct Turning {
    turns: Turns,
    /// oso had the plugin interrupt the turn of opencode's own.
    cut: bool,
    told: Told,
    /// The turns' ends still to come before what the person wrote as they denied a request is answered.
    worded: u8,
    /// The process was taken over, and its plugin has not said here what runs.
    unheard: bool,
}

/// What the tracker was told of the session's turns. It hears of an end once, when nothing of the process
/// works any more: told at once and then of a subagent's work, it would ring twice, and take the end of a
/// turn that failed for a plain one.
#[derive(Debug, Default)]
struct Told {
    /// The last turn's end, until it is told.
    held: Option<Target>,
    /// The last turn failed.
    failed: bool,
}

impl Told {
    /// What the tracker is told as the stream says `target`, and something of the process `works` on or not.
    fn turn(&mut self, target: Target, works: bool) -> Option<Target> {
        self.held = None;
        self.failed = target == Target::TurnFailed;
        if works && matches!(target, Target::Idle { .. } | Target::TurnFailed) {
            self.held = Some(target);
            return None;
        }
        Some(target)
    }

    /// What it is told as the turns were looked at: the end held, once nothing `works` any more, or that
    /// `others` work while the session has no turn and was told idle.
    fn looked(&mut self, works: bool, others: bool) -> Option<Target> {
        if !works {
            return self.held.take();
        }
        if !others || self.held.is_some() {
            return None;
        }
        self.held = Some(match self.failed {
            true => Target::TurnFailed,
            false => Target::Idle { visible: true },
        });
        Some(Target::Working)
    }
}

impl Turning {
    /// Those of a process taken over, a turn of opencode's `own` under way as the oso before had it.
    #[cfg(unix)]
    pub(super) fn taken_over(own: bool) -> Self {
        Self {
            turns: Turns::taken_over(own),
            unheard: true,
            ..Self::default()
        }
    }

    /// Whether a turn of opencode's own is under way, a prompt open or not.
    pub(in crate::app::sessions::hosting::native) fn runs_own(&self, prompted: bool) -> bool {
        self.turns.by_plugin(prompted)
    }

    /// Whether something may start a turn of the session's own, or does: a subagent's end, or what still runs
    /// after an answer.
    pub(super) fn goes_on(&self) -> bool {
        self.turns.goes_on()
    }

    /// The person's words go as the next message once the turn under way ends.
    pub(in crate::app::sessions::hosting::native) fn goes_on_with_words(&mut self) {
        self.worded = 2;
    }

    fn one_ended(&mut self) {
        self.worded = self.worded.saturating_sub(1);
    }

    /// Whether the person's words are still to be answered, the session `busy` or not. Those in a `queue` that
    /// waits for the person, as after an interrupt, are not: the session is done until they let it go on.
    fn words_go(&self, busy: bool, queue: &Queue) -> bool {
        self.worded > 0 && (busy || queue.goes_by_itself())
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.turns.deadline()
    }
}

/// Whether the ends of `native`'s turns are not told yet, as its work goes on.
pub(in crate::app::sessions::hosting::native) fn holds_ends(native: &Native) -> bool {
    let Some(watch) = native.opencode.as_ref().filter(|watch| !watch.ended) else {
        return false;
    };
    if native.stream.is_none() {
        return false;
    }
    let (busy, queue) = (native.composing.busy, native.composing.queue());
    watch.turning.words_go(busy, queue)
        || watch.turning.turns.goes_on()
        || native.composing.steering.reads_on()
        // A turn may come with a message that opencode has not answered for.
        || native.composing.steering.deadline().is_some()
}

impl App {
    /// What native session `key`'s plugin said, `changes`, of its conversation's turns.
    pub(in crate::app::sessions::hosting::native) fn opencode_turned(
        &mut self,
        key: SessionKey,
        changes: Vec<Change>,
    ) {
        let session = self.hosting.table.get(key);
        let Some(conversation) = session.and_then(|session| session.conversation.clone()) else {
            return;
        };
        let now = Instant::now();
        for change in changes {
            let Some(native) = self.hosting.natives.map.get_mut(&key) else {
                return;
            };
            let (Some(watch), Some(stream)) = (&mut native.opencode, &native.stream) else {
                return;
            };
            let turns = &mut watch.turning.turns;
            let then = match change {
                Change::Started(session) if session == conversation => {
                    turns.started(stream.prompted())
                }
                Change::Ended(session, how) if session == conversation => {
                    turns.ended(how, stream.prompted(), now);
                    Vec::new()
                }
                Change::Said(session, how) if session == conversation => {
                    turns.said(how);
                    Vec::new()
                }
                _ => Vec::new(),
            };
            for then in then {
                self.turn_step(key, then);
            }
        }
        self.first_word_after_takeover(key, &conversation, now);
    }

    /// The plugin of native session `key`, taken over, said what runs for the first time here: a turn it
    /// does not name ended while no oso was there.
    fn first_word_after_takeover(&mut self, key: SessionKey, conversation: &str, now: Instant) {
        let (runs, _) = (self.hosting.natives.permissions.plugins).runs(key, conversation);
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        if let (Some(watch), Some(stream)) = (&mut native.opencode, &native.stream)
            && std::mem::take(&mut watch.turning.unheard)
            && !runs
        {
            (watch.turning.turns).ended(How::Unsaid, stream.prompted(), now);
        }
    }

    /// After each event, at `now`: what is due of native session `key`'s turns, and whether its
    /// process still works.
    pub(super) fn sync_turns(&mut self, key: SessionKey, now: Instant) {
        let session = self.hosting.table.get(key);
        let Some(conversation) = session.and_then(|session| session.conversation.clone()) else {
            return;
        };
        let (runs, others) = (self.hosting.natives.permissions.plugins).runs(key, &conversation);
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let (Some(watch), Some(stream)) = (&mut native.opencode, &native.stream) else {
            return;
        };
        let seen = Seen {
            prompted: stream.prompted(),
            runs,
            others,
        };
        if let Some(then) = watch.turning.turns.due(seen, now) {
            self.turn_step(key, then);
        }
        let works = self.process_works(key);
        if let Some(native) = self.hosting.natives.map.get_mut(&key)
            && let Some(watch) = &mut native.opencode
            && let Some(target) =
                (watch.turning.told).looked(works, others && !native.composing.busy)
        {
            self.tell_tracker(key, target);
        }
        // The last that held them is over.
        let native = self.hosting.natives.map.get(&key);
        if native.is_some_and(|native| !native.turn.ends.is_empty() && !holds_ends(native)) {
            self.keep_turn_ends();
        }
    }

    /// The stream of native session `key` says `target` of its turn: the tracker is told, but an end only
    /// once nothing of its process on opencode works any more.
    pub(in crate::app::sessions::hosting::native) fn tell_turn(
        &mut self,
        key: SessionKey,
        target: Target,
    ) {
        let works = self.process_works(key);
        let native = self.hosting.natives.map.get_mut(&key);
        let told = match native.and_then(|native| native.opencode.as_mut()) {
            Some(watch) => watch.turning.told.turn(target, works),
            None => Some(target),
        };
        if let Some(target) = told {
            self.tell_tracker(key, target);
        }
    }

    /// Whether something of native session `key`'s process on opencode works, by the rule that holds its
    /// turns' ends back, and by the plugin's newest word.
    pub(in crate::app::sessions::hosting::native) fn process_works(&self, key: SessionKey) -> bool {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return false;
        };
        let session = self.hosting.table.get(key);
        let conversation = session.and_then(|session| session.conversation.as_deref());
        let (runs, others) = conversation.map_or((false, false), |conversation| {
            (self.hosting.natives.permissions.plugins).runs(key, conversation)
        });
        runs || others || holds_ends(native)
    }

    fn turn_step(&mut self, key: SessionKey, then: Do) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let (Some(watch), Some(stream)) = (&mut native.opencode, &native.stream) else {
            return;
        };
        log::debug!("native session {key}: opencode's turn: {then:?}");
        let events = match then {
            Do::Began => {
                watch.turning.cut = false;
                vec![Event::TurnStarted]
            }
            Do::Ended(how) => {
                watch.turning.one_ended();
                stream.over(how, std::mem::take(&mut watch.turning.cut))
            }
            Do::Free(how) => {
                let _ = stream.free(how);
                return;
            }
        };
        self.native_events(key, events);
        // Whether the turn under way is opencode's own is known here alone.
        self.keep_in_host(key);
    }

    /// The stream of native session `key` said something, `events`.
    pub(super) fn turns_heard(&mut self, key: SessionKey, events: &[Event]) {
        let native = self.hosting.natives.map.get_mut(&key);
        if let Some(watch) = native.and_then(|native| native.opencode.as_mut()) {
            let turning = &mut watch.turning;
            turning.turns.heard(Instant::now());
            for _ in (events.iter()).filter(|event| matches!(event, Event::TurnEnded { .. })) {
                turning.one_ended();
            }
        }
    }

    /// As oso exits: stops the turns under way of each process on opencode that is killed next, a subagent's
    /// too, each the way that reaches it, as a shell command may live on for seconds otherwise. It waits at
    /// most 1 s for the answers to oso's own prompts, and [`OWN_WAIT`] for every other turn, both at once;
    /// with no turn it does not wait. One a restart carries, or leaves to its host, runs on.
    pub(in crate::app::sessions::hosting::native) fn stop_turns_for_exit(&self) {
        let natives = &self.hosting.natives;
        let ending = || {
            (natives.map.iter()).filter_map(|(key, native)| {
                let stays = natives.going.lets_go(*key) || natives.going.detaches(*key);
                let stream = native.stream.as_ref().filter(|_| !stays)?;
                Some((*key, stream))
            })
        };
        let mut told = None;
        for (key, stream) in ending() {
            let session = self.hosting.table.get(key);
            // The turn of an open prompt is the cancel's.
            let spared = (session.and_then(|session| session.conversation.as_deref()))
                .filter(|_| stream.prompted());
            if natives.permissions.plugins.interrupt_all(key, spared) {
                told = Some(Instant::now());
            }
        }
        cancel_turns(ending().map(|(_, stream)| stream));
        std::thread::sleep(own_left(told, Instant::now()));
    }

    /// The person's interrupt with no turn of native session `key`'s own: has its plugin stop the turns of its
    /// subagents. Whether any was told. The queue does not wait for them, as nothing of it was under way.
    pub(in crate::app::sessions::hosting::native) fn stop_subagents(
        &mut self,
        key: SessionKey,
    ) -> bool {
        let session = self.hosting.table.get(key);
        let Some(conversation) = session.and_then(|session| session.conversation.as_deref()) else {
            return false;
        };
        let plugins = &self.hosting.natives.permissions.plugins;
        let told = plugins.interrupt_all(key, Some(conversation));
        if told {
            self.editor
                .message("Stopping the subagents: opencode may go on with a turn about it");
        }
        told
    }

    /// Cancels native session `key`'s turn on opencode, the way that reaches it. One not written is
    /// sent again when its wait ends.
    pub(in crate::app::sessions::hosting::native) fn cancel_on_opencode(
        &mut self,
        key: SessionKey,
    ) {
        let session = self.hosting.table.get(key);
        let conversation = session.and_then(|session| session.conversation.as_deref());
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let (Some(watch), Some(stream)) = (&mut native.opencode, &native.stream) else {
            return;
        };
        match conversation {
            Some(conversation) if watch.turning.turns.by_plugin(stream.prompted()) => {
                watch.turning.cut = true;
                (self.hosting.natives.permissions.plugins).interrupt(key, conversation);
            }
            _ => {
                let _ = stream.request(0, Request::Interrupt);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{OWN_WAIT, Told, Turning, own_left};
    use crate::sessions::native::queue::{Queue, Run, Turn};
    use crate::sessions::state::{State, Target, Tracker};
    use crate::sessions::stream::CANCEL_WAIT;

    /// With no turn of opencode's own the exit does not wait; with one, the wait for answers counts in.
    #[test]
    fn an_exit_waits_for_a_turn_of_opencodes_own_alone() {
        let now = Instant::now();
        assert_eq!(own_left(None, now), Duration::ZERO, "no such turn");
        assert_eq!(own_left(Some(now), now), OWN_WAIT);
        assert_eq!(
            own_left(Some(now), now + CANCEL_WAIT),
            Duration::ZERO,
            "a second in all"
        );
        assert!(OWN_WAIT < CANCEL_WAIT);
    }

    /// Words that wait for the person hold no turn's end back: the session would seem to work for good.
    #[test]
    fn the_words_of_a_denial_hold_an_end_only_while_they_go_by_themselves() {
        let mut turning = Turning::default();
        let mut queue = Queue::default();
        queue.ahead("use ls".to_owned());
        assert!(!turning.words_go(true, &queue), "no request was denied");
        turning.goes_on_with_words();
        assert!(turning.words_go(false, &queue), "they go next");

        queue.interrupted();
        turning.one_ended();
        assert!(!turning.words_go(false, &queue), "the person interrupted");
        queue.ahead("now".to_owned());
        assert!(turning.words_go(false, &queue), "it goes on");
        let first = queue.waiting().next().unwrap().id;
        queue.edit(first);
        assert!(!turning.words_go(false, &queue), "the person edits them");
        queue.give_up_edit();

        let idle = Turn {
            busy: false,
            run: Run::Running,
            leaving: false,
        };
        let text = queue.idle(idle);
        assert!(turning.words_go(true, &Queue::default()), "being answered");
        queue.failed(text);
        assert!(!turning.words_go(false, &queue), "they were not written");
        turning.one_ended();
        assert!(!turning.words_go(true, &queue), "answered");
    }

    const DONE: Target = Target::Idle { visible: true };

    /// The states a tracker goes through as `targets` come, and how many of them end a turn, which is what
    /// rings.
    fn rings(targets: impl IntoIterator<Item = Option<Target>>) -> (Vec<State>, usize) {
        let now = Instant::now();
        let mut tracker = Tracker::stream(now);
        let changes: Vec<_> = (targets.into_iter().flatten())
            .filter_map(|target| tracker.verdict(target, now))
            .collect();
        let ends = changes.iter().filter(|change| change.turn_ended).count();
        (changes.iter().map(|change| change.state).collect(), ends)
    }

    /// A session whose subagents outlive its turn is done once, as the last of them ends, and a turn that
    /// failed is not taken for a plain one.
    #[test]
    fn an_end_is_told_once_as_the_last_subagent_ends() {
        for (end, state) in [(DONE, State::Done), (Target::TurnFailed, State::TurnFailed)] {
            let mut told = Told::default();
            let targets = [
                told.turn(Target::Working, true),
                told.turn(end, true),
                told.looked(true, true),
                told.looked(true, true),
                told.looked(false, false),
                told.looked(false, false),
            ];
            assert_eq!(rings(targets), (vec![State::Working, state], 1));
        }
    }

    /// A turn that the subagent's end starts takes the held end's place, and its own is the one told.
    #[test]
    fn a_turn_that_goes_on_is_told_by_its_last_end() {
        let mut told = Told::default();
        let targets = [
            told.turn(Target::Working, false),
            told.turn(Target::TurnFailed, true),
            told.turn(Target::Working, true),
            told.looked(true, false),
            told.turn(DONE, false),
            told.looked(false, false),
        ];
        assert_eq!(rings(targets), (vec![State::Working, State::Done], 1));
    }

    /// One that works again with no turn of its own is done again, or failed still, once.
    #[test]
    fn a_subagent_that_starts_after_the_end_is_work() {
        for (end, state) in [(DONE, State::Done), (Target::TurnFailed, State::TurnFailed)] {
            let mut told = Told::default();
            let targets = [
                told.turn(Target::Working, false),
                told.turn(end, false),
                told.looked(true, true),
                told.looked(true, true),
                told.looked(false, false),
            ];
            let states = vec![State::Working, state, State::Working, state];
            assert_eq!(rings(targets), (states, 2));
        }
    }
}
