//! A native session on opencode in the app (ADR 0341, step 6.6): what its start is given, and how
//! long it takes; its plugin's word, told to its stream; and why oso ends it.
//!
//! Must not depend on: how a frame is drawn, or opencode's lines, which `driver::opencode` reads.
//!
//! - **It is ended once its plugin's word is gone:** nothing says any more that opencode asks. It
//!   is stopped as the person's own stop does (`Stream::stop_turn`): its turn is cancelled first,
//!   then its process group is signalled.
//! - While the word is only away, as opencode loads the plugin again, its stream takes no message.

#[cfg(unix)]
pub(super) mod earlier;
mod resuming;
mod setting;
mod steering;
#[cfg(unix)]
mod taking;
mod turning;

pub(super) use resuming::Cut;
#[cfg(test)]
pub(super) use resuming::UNKNOWN;
pub(super) use steering::{able, reads_on};
pub(super) use turning::holds_ends;

use std::time::Instant;

use super::NativeState;
use super::permissions::QUESTION_DECLINED;
use crate::app::App;
use crate::sessions::driver::acp::connection::Said;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::ask::{Reply, Unasked};
use crate::sessions::driver::opencode::begin::{Clock, Due, SLOW, Why};
use crate::sessions::driver::opencode::config::{Permissions, Tools};
use crate::sessions::driver::opencode::plugin::state::Standing;
use crate::sessions::driver::opencode::reader::{Own, Start};
use crate::sessions::identity::Origin;
use crate::sessions::native::control::Control;
use crate::sessions::native::interrupt::Interrupt;
use crate::sessions::native::options::Offered;
use crate::sessions::native::queue::Run;
use crate::sessions::start::NativeOrder;
use crate::sessions::start::opencode::Opencode;
use crate::sessions::state::{Reason, Target};
use crate::sessions::stream::{Failed, NotSent, Stream};
use crate::sessions::worker::SessionKey;

/// Of a request that does not say all of what would run, so that oso offers no allow.
const UNREADABLE: &str = "opencode asked something oso could not read whole, so it cannot be \
                          allowed here: interrupt the turn to refuse it";

/// What the app keeps of a session's process on opencode.
#[derive(Debug)]
pub(super) struct Watch {
    /// Its start's time, until it takes messages.
    clock: Option<Clock>,
    /// When it has something to do with no event, as the last look at it left it.
    next: Option<Instant>,
    /// What its stream was told of the plugin's word.
    told: bool,
    /// It is being stopped, so nothing more is said or told of it.
    ended: bool,
    /// oso stopped it for a reason its transcript says, which stays to be read.
    failed: bool,
    /// opencode's own configuration says what it asks.
    own: bool,
    /// What a resume's row says once its start is over.
    pub(super) resumed: Option<String>,
    /// What is said once its start is over of a version that oso was not tested with, but not after a restart.
    untested: Option<String>,
    /// It resumes a session after `oso-restart` or a crash.
    pub(super) after_restart: bool,
    /// The turns opencode starts itself.
    pub(super) turning: turning::Turning,
    /// The first message, until opencode has it: its host keeps it for the next oso.
    pub(super) first: Option<String>,
    /// The number of the oso whose socket's name its plugin knows, if it is not this one.
    pub(super) name: Option<u32>,
    /// Why oso declined its question unasked, until the turn that this ends is over: said before, it would be
    /// folded away with the turn.
    declined: Option<String>,
    /// The person denied a request of the turn's with no word, which was its last refusal.
    denied: bool,
    /// What it can be set to, and its slash commands.
    pub(super) offered: Offered,
    /// Its process was taken over from its host, its session open already.
    taken_over: bool,
    /// Its earlier turns, until they are in its rows.
    #[cfg(unix)]
    above: Option<earlier::Above>,
}

/// What says why a turn ended that the person's plain denial ended, and what lets one go on.
const ENDED_BY_DENIAL: &str = "opencode ended the turn because you denied its request. To let it go on, deny with a reason: C-c D";

/// The row that says why `native`'s turn ended, once `event` ends one after oso declined its question, or
/// because the person denied a request.
pub(super) fn declined_row(native: &mut super::Native, event: &Event) -> Option<String> {
    let watch = native.opencode.as_mut()?;
    let Event::TurnEnded { turn, .. } = event else {
        return None;
    };
    let denied = std::mem::take(&mut watch.denied) && turn.by_denial;
    (watch.declined.take()).or_else(|| denied.then(|| ENDED_BY_DENIAL.to_owned()))
}

impl Watch {
    /// The watch of a process started at `now`, which asks as opencode's `own` configuration says or
    /// as oso does.
    fn new(now: Instant, own: bool) -> Self {
        Self {
            clock: Some(Clock::new(now)),
            next: None,
            told: false,
            ended: false,
            failed: false,
            own,
            resumed: None,
            untested: None,
            after_restart: false,
            turning: turning::Turning::default(),
            first: None,
            declined: None,
            denied: false,
            name: None,
            offered: Offered::default(),
            taken_over: false,
            #[cfg(unix)]
            above: None,
        }
    }

    /// The watch of a process taken over at `now`, whose plugin knows the socket of the oso `name`, as
    /// that asked by opencode's `own` configuration or by oso, and had a turn of `own_turn` under way.
    #[cfg(unix)]
    fn of_taken_over(now: Instant, own: bool, own_turn: bool, name: Option<u32>) -> Self {
        Self {
            clock: Some(Clock::taken_over(now)),
            turning: turning::Turning::taken_over(own_turn),
            name: name.filter(|name| *name != std::process::id()),
            taken_over: true,
            ..Self::new(now, own)
        }
    }

    /// Whether its session was opened, so that its end cuts off what ran.
    fn opened(&self) -> bool {
        self.clock.is_none() || self.taken_over
    }

    /// Whether opencode's own configuration says what it asks.
    pub(super) fn own(&self) -> bool {
        self.own
    }

    /// Whether oso stopped it.
    pub(super) fn ended(&self) -> bool {
        self.ended
    }

    /// Whether oso stopped it for a reason of its own, not at the person's word.
    pub(super) fn failed(&self) -> bool {
        self.failed
    }

    /// Whether its session is not open yet, and it is not being stopped.
    pub(super) fn starts(&self) -> bool {
        self.clock.is_some() && !self.ended
    }

    /// Whether its stream takes a message now, but for a turn under way: what is sent before that
    /// is queued, as to a process that starts.
    pub(super) fn takes_messages(&self) -> bool {
        self.clock.is_none() && self.told && !self.ended
    }

    /// Where its process, which runs, is for what is sent to it: it runs before its session is open and its
    /// plugin's word stands, and goes on for a moment once it was stopped.
    pub(super) fn run(&self) -> Run {
        if self.takes_messages() {
            Run::Running
        } else if self.ended {
            Run::Ended
        } else {
            Run::Starting
        }
    }

    /// Stops its process, `stream`, after its turn is cancelled.
    pub(super) fn stop(&mut self, stream: Option<&Stream>) {
        self.ended = true;
        if let Some(stream) = stream {
            stream.stop_turn();
        }
    }
}

impl App {
    /// Has `order`, of native session `key`, run on opencode, new or in the `conversation` it has: with
    /// the person's own rules only for one the person started, `origin`, and opencode's own tools only
    /// for such a one with no parent (`has_parent`). Neither for one that `orchestrates` a space, now or before.
    pub(in crate::app::sessions::hosting) fn on_opencode(
        &mut self,
        key: SessionKey,
        order: NativeOrder,
        (origin, has_parent, orchestrates): (Origin, bool, bool),
        conversation: Option<String>,
    ) -> NativeOrder {
        // An orchestrator acts on what other agents write, so oso's rules always hold for it (step 9.5).
        let own = self.configuration.opencode_own_permissions() && !orchestrates;
        let permissions = Permissions::of(origin, own);
        // Before the process is started, so that its plugin never comes first.
        let plugins = &mut self.hosting.natives.permissions.plugins;
        plugins.wait_for(key, permissions == Permissions::Ask);
        // Its lists count their changes from the start again.
        self.hosting.natives.slash_listed = None;
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.driver = crate::sessions::driver::Driver::Opencode;
            native.rows.runs_on(native.driver.name());
            native.control = Some(Control::none());
            native.interrupt = Interrupt::cancelling();
            native.opencode = Some(Watch::new(Instant::now(), permissions == Permissions::Own));
        }
        let opencode = Opencode {
            program: (self.configuration.session_opencode()).map(std::path::Path::to_path_buf),
            socket: self.sessions_socket(),
            permissions,
            tools: Tools::of(origin, has_parent, orchestrates),
            conversation,
            earlier: false,
        };
        NativeOrder {
            opencode: Some(Box::new(opencode)),
            ..order
        }
    }

    /// Native session `key`, which starts on opencode, sends `first` once its session is open.
    pub(in crate::app::sessions::hosting) fn first_on_opencode(
        &mut self,
        key: SessionKey,
        first: Option<String>,
    ) {
        let native = self.hosting.natives.map.get_mut(&key);
        if let Some(watch) = native.and_then(|native| native.opencode.as_mut()) {
            watch.first = first.filter(|first| super::has_brief(Some(first)));
        }
    }

    /// No host runs a session here, so none was taken over.
    #[cfg(not(unix))]
    pub(super) fn read_earlier_again(&mut self, _: SessionKey) {
        (self.editor).message("No earlier messages wait to be read here");
    }

    /// The native sessions whose process on opencode runs with no host: a restart ends them, for the new oso to
    /// resume, as it cannot carry their pipes (ADR 0341, step 7.3). One in a host is left to it, as Claude Code's.
    pub(in crate::app) fn opencodes_with_no_host(&self) -> impl Iterator<Item = SessionKey> + '_ {
        (self.hosting.natives.map.iter())
            .filter(|(_, native)| {
                native.opencode.is_some()
                    && (native.stream.as_ref()).is_some_and(|stream| !stream.hosted())
            })
            .map(|(key, _)| *key)
    }

    /// What `events` of native session `key` say of its start, and what opencode asks in them that
    /// no common request says, which would keep its turn waiting without a word.
    pub(super) fn opencode_said(&mut self, key: SessionKey, events: &[Event]) {
        self.turns_heard(key, events);
        self.options_heard(key, events);
        #[cfg(unix)]
        self.earlier_heard(key, events);
        for event in events {
            let own = match event {
                Event::Ready { ready, .. } => {
                    self.opencode_opened(key, &ready.conversation);
                    continue;
                }
                Event::Opencode(own) => own,
                _ => continue,
            };
            let start = match &**own {
                Own::Start(start) => start,
                Own::Ask(_) => {
                    self.native_note_row(key, UNREADABLE);
                    self.tell_tracker(key, Target::NeedsInput(Reason::Permission));
                    continue;
                }
                Own::Form(name) => {
                    self.decline_form(key, name);
                    continue;
                }
                // Loaded turns come as `Out::Past`.
                #[cfg(unix)]
                Own::Replayed => {
                    // Those read later go above what the log told.
                    if let Some(native) = self.hosting.natives.map.get_mut(&key) {
                        native.composing.commands_past_is_in();
                    }
                    self.read_earlier(key);
                    continue;
                }
                Own::Said(said) => {
                    let why = match **said {
                        Said::Refused => "oso does not serve it, or too many wait",
                        Said::Closed(_) => "its id is another waiting request's, refused too",
                        _ => continue,
                    };
                    self.refused_unasked(key, why);
                    continue;
                }
                Own::Loaded(_) => continue,
            };
            let native = self.hosting.natives.map.get_mut(&key);
            let Some(watch) = native.and_then(|native| native.opencode.as_mut()) else {
                return;
            };
            match start {
                Start::Waits => {
                    if let Some(clock) = &mut watch.clock {
                        clock.waits(Instant::now());
                    }
                }
                Start::Untested(version) => {
                    let said = (!watch.after_restart).then(|| untested(version));
                    if watch.clock.is_some() {
                        watch.untested = said;
                    } else if let Some(said) = said {
                        // The plugin's word ended the start before this was heard.
                        self.native_note_row(key, &said);
                    }
                }
                Start::Ready => self.opencode_takes_messages(key),
                Start::Failed(why) => {
                    let why = not_started(why);
                    self.end_opencode(key, &why);
                }
            }
        }
    }

    /// Native session `key` is open on opencode, as `conversation`: the record keeps it, as opencode
    /// knows it by no other name.
    fn opencode_opened(&mut self, key: SessionKey, conversation: &str) {
        let on_opencode =
            (self.hosting.natives.map.get(&key)).is_some_and(|native| native.opencode.is_some());
        if let Some(session) = (self.hosting.table.get_mut(key)).filter(|_| on_opencode) {
            session.conversation = Some(conversation.to_owned());
            self.hosting.unsaved = true;
        }
    }

    /// Declines the form `name` of native session `key`'s, which is not readably a call's questions.
    fn decline_form(&mut self, key: SessionKey, name: &str) {
        let native = self.hosting.natives.map.get(&key);
        let Some(stream) = native.and_then(|native| native.stream.as_ref()) else {
            return;
        };
        match stream.answer(name, Reply::Deny(String::new())) {
            Ok(()) => self.declined_unasked(key, &Unasked::Unread.words()),
            Err(_) => self.native_note_row(key, UNREADABLE),
        }
    }

    /// oso declined a question of native session `key` unasked, for `why`: its transcript says so once the turn
    /// ended for it.
    pub(super) fn declined_unasked(&mut self, key: SessionKey, why: &str) {
        let native = self.hosting.natives.map.get_mut(&key);
        if let Some(watch) = native.and_then(|native| native.opencode.as_mut()) {
            watch.declined = Some(format!("{QUESTION_DECLINED}: {why}"));
        }
    }

    /// The last refusal of a request of native session `key`'s, if it is on opencode, was the person's and had no
    /// word, if `plain`: the turn's end says so, if opencode ends it for that.
    pub(super) fn denied_plainly(&mut self, key: SessionKey, plain: bool) {
        let native = self.hosting.natives.map.get_mut(&key);
        if let Some(watch) = native.and_then(|native| native.opencode.as_mut()) {
            watch.denied = plain;
        }
    }

    /// After each event: tells each session on opencode whether its plugin's word stands, ends one
    /// whose word is gone, and does what its start's time brings.
    pub(super) fn sync_opencode(&mut self) {
        self.judge_early_plugins();
        #[cfg(unix)]
        self.sync_reading();
        let now = Instant::now();
        for key in self.hosting.natives.permissions.plugins.keys() {
            let standing = self.hosting.natives.permissions.plugins.standing(key, now);
            let Some(native) = self.hosting.natives.map.get_mut(&key) else {
                self.hosting.natives.permissions.plugins.forget(key);
                continue;
            };
            let (Some(watch), Some(stream)) = (&mut native.opencode, &native.stream) else {
                continue;
            };
            if watch.ended {
                continue;
            }
            let stands = standing == Some(Standing::Stands);
            // One that found no place is told at the next event.
            if watch.told != stands && stream.word(stands).is_ok() {
                watch.told = stands;
            }
            // The word may be the last its start waited for, which no line of opencode's then says.
            if watch.clock.is_some() && watch.told && stream.takes_messages() {
                self.opencode_takes_messages(key);
            }
            self.sync_turns(key, now);
            if standing == Some(Standing::Gone) {
                self.end_opencode(key, "its plugin of oso's is gone, so nothing would ask you");
                continue;
            }
            let native = self.hosting.natives.map.get_mut(&key);
            let Some((watch, stream)) = native
                .and_then(|native| Some((native.opencode.as_mut()?, native.stream.as_ref()?)))
            else {
                continue;
            };
            match watch.clock.as_mut().and_then(|clock| clock.due(now)) {
                None => {}
                Some(Due::Slow) => {
                    let said = format!("opencode still starts after {} s.", SLOW.as_secs());
                    self.native_note_row(key, &said);
                }
                Some(Due::Again) => {
                    if stream.again() == Err(NotSent::Full)
                        && let Some(clock) = &mut watch.clock
                    {
                        clock.waits(now);
                    }
                }
                Some(Due::Over) => {
                    let why = match standing {
                        Some(Standing::Stands) => "it did not answer in time",
                        _ => "its plugin of oso's did not come in time, so nothing would ask you",
                    };
                    self.end_opencode(key, why);
                }
            }
        }
        for key in self.hosting.natives.permissions.plugins.keys() {
            let next = self.next_of_opencode(key);
            let native = self.hosting.natives.map.get_mut(&key);
            if let Some(watch) = native.and_then(|native| native.opencode.as_mut()) {
                watch.next = next;
            }
        }
    }

    /// Whether a time that [`App::sync_opencode`] waits for came: the look at it is one of an event's.
    pub(in crate::app) fn opencode_is_due(&self) -> bool {
        (self.opencode_deadline()).is_some_and(|at| at <= Instant::now())
    }

    /// When [`App::sync_opencode`] has something to do with no event. A time that came stays until then,
    /// though [`App::next_of_opencode`] does not name one that is past.
    pub(in crate::app) fn opencode_deadline(&self) -> Option<Instant> {
        let plugins = &self.hosting.natives.permissions.plugins;
        let mut next = plugins.held_until();
        for key in plugins.keys() {
            let native = self.hosting.natives.map.get(&key);
            let watch = native.and_then(|native| native.opencode.as_ref());
            let kept = (watch.filter(|watch| !watch.ended)).and_then(|watch| watch.next);
            let times = [next, kept, self.next_of_opencode(key)];
            next = times.into_iter().flatten().min();
        }
        next
    }

    /// The next time that something changes for native session `key` on opencode with nothing heard.
    fn next_of_opencode(&self, key: SessionKey) -> Option<Instant> {
        let native = self.hosting.natives.map.get(&key)?;
        let watch = native.opencode.as_ref().filter(|watch| !watch.ended)?;
        native.stream.as_ref()?;
        let plugin = (self.hosting.natives.permissions.plugins).changes_at(key, Instant::now());
        let start = watch.clock.as_ref().map(Clock::next);
        let times = [start, watch.turning.deadline(), plugin];
        times.into_iter().flatten().min()
    }

    /// Ends native session `key`, as `why` says, in its transcript and the echo area.
    fn end_opencode(&mut self, key: SessionKey, why: &str) {
        let name = (self.hosting.table.get(key)).map(|session| session.name.clone());
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        if let Some(watch) = &mut native.opencode {
            watch.stop(native.stream.as_ref());
            watch.failed = true;
        }
        debug_assert!(native.state != NativeState::Starting || native.stream.is_none());
        // What waited for its earlier turns is said now, as none come.
        self.native_past_given_up(key);
        let said = format!("oso ended it: {why}.");
        self.native_note_row(key, &said);
        if let Some(name) = name {
            self.editor.error(format!("Session {name}: {said}"));
        }
    }
}

/// Why its stream ended a session's process itself, for the person.
pub(super) fn failed(why: Failed) -> &'static str {
    match why {
        Failed::NotReading => "oso ended it: opencode does not read what oso answers.",
        Failed::Broken => "oso ended it: oso lost track of what opencode said.",
    }
}

/// What opencode `said`, cut and with no control characters.
fn short(said: &str) -> String {
    said.chars().filter(|c| !c.is_control()).take(200).collect()
}

/// `version` as opencode says it, cut and with no control characters.
fn short_version(version: &str) -> String {
    version
        .chars()
        .filter(|c| !c.is_control())
        .take(32)
        .collect()
}

/// The row of a session whose opencode is `version`, which oso was not tested with.
fn untested(version: &str) -> String {
    let version = short_version(version);
    format!(
        "oso was tested with opencode 2.6, and this is {version}: look closely at what it asks you, and at what it does not."
    )
}

/// Why a start came to nothing, for the person.
fn not_started(why: &Why) -> String {
    match why {
        Why::Version(version) => {
            let version = short_version(version);
            format!("oso knows opencode from 2.6 up to 3.0, and this is \"{version}\"")
        }
        Why::SignedOut => "opencode is not signed in; run opencode auth login in a terminal".into(),
        Why::Elsewhere(directory) => format!(
            "it works in {} now, and oso resumes it only in the directory it started in",
            short(directory)
        ),
        Why::Refused(said) => format!("opencode gave no session: {}", short(said)),
        Why::Unread => "opencode's answer cannot be read".into(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{Run, Watch, Why, not_started, untested};

    /// Once its session is open and its plugin's word stands, until the word is away or it stops.
    #[test]
    fn messages_wait_until_opencode_can_take_them() {
        let mut watch = Watch::new(Instant::now(), false);
        assert_eq!(watch.run(), Run::Starting);
        watch.told = true;
        assert_eq!(watch.run(), Run::Starting, "its session is not open");
        watch.clock = None;
        assert_eq!(watch.run(), Run::Running);
        watch.told = false;
        assert_eq!(watch.run(), Run::Starting, "its plugin loads again");
        watch.told = true;
        watch.stop(None);
        // Its process still runs: what is sent now waits for a resume, as after its end.
        assert_eq!(watch.run(), Run::Ended, "it is being stopped");
    }

    #[test]
    fn what_opencode_says_of_a_failed_start_is_cut_and_has_no_control_characters() {
        assert_eq!(
            not_started(&Why::Version("3.1.0\u{1b}[2J".into())),
            "oso knows opencode from 2.6 up to 3.0, and this is \"3.1.0[2J\""
        );
        assert_eq!(
            untested(&format!("2.7.0\u{1b}[2J{}", "x".repeat(90))),
            format!(
                "oso was tested with opencode 2.6, and this is 2.7.0[2J{}: look closely at what it asks you, and at what it does not.",
                "x".repeat(24)
            )
        );
        assert_eq!(
            not_started(&Why::Elsewhere("/w/o\u{1b}ther".into())),
            "it works in /w/other now, and oso resumes it only in the directory it started in"
        );
        let long = not_started(&Why::Refused("a\n".repeat(900)));
        assert_eq!(
            long,
            format!("opencode gave no session: {}", "a".repeat(200))
        );
    }
}
