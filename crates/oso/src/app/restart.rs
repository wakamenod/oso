//! `oso-restart` on the UI thread (ADR 0133): in the instance going, checking that it may hand
//! over, stopping the agent channel and starting the restart's thread, then answering what that
//! thread asks; in the new instance, starting the thread that reads the pair once the window is
//! up, and answering what it asks. On focus, a new binary in place is looked for, off the UI
//! thread, and said once (step 4). Both answer with the same handover code as `oso dev`'s
//! restart (`handover`, `terminals/carry.rs`, `terminals/adopt.rs`), as the parent.
//!
//! Must not depend on: sockets or processes; the restart's threads hold the pair and the
//! child.

mod agent;
mod channel;
mod ending;
mod ends;
mod hosts;
mod lingers;
mod wait;

pub(super) use agent::AgentRestart;
pub use agent::Looked;
pub(super) use ends::Ends;

#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
use std::time::Instant;

use super::idle_quit::IdleClock;
use super::shell::Loop;
use super::{App, UserEvent};
use crate::carry::natives::NativeResume;
use oso_core::buffer::BufferId;

use crate::carry::{self, Asked, Passed};
use crate::sessions::worker::SessionKey;

/// What a restart keeps on the UI thread.
#[derive(Default)]
pub(super) struct Restart {
    /// The binary and arguments a restart starts, as this instance started.
    pub(super) start: Option<carry::going::Start>,
    /// A restart of this instance is under way.
    under_way: bool,
    /// How the agent channel was on when it began, if it was: it comes back so if the restart
    /// stops short.
    channel_was: Option<Wanted>,
    /// What the echo area said as the restart stopped short, or of what it carried, while the
    /// channel it turned on starts: said once more then, as the channel's coming on takes the
    /// echo area.
    stayed: Option<String>,
    /// The restart ends the native sessions first, as the new oso cannot take them over
    /// running, or as this build never carries them (ADR 0281, section 6).
    old_way: bool,
    /// The new oso could not take the native sessions over running: the restart waits for them
    /// to be idle, as part 4b's, and ends them first (ADR 0281, section 6). Until the person or
    /// an agent asks for another restart.
    skewed: bool,
    /// In a new instance: the pair from the instance before, until the window is up.
    coming: Option<carry::coming::Inherited>,
    /// In a new instance: the pair is being read.
    taking_over: bool,
    /// In a new instance: the instance before's process id, which may still be ending its
    /// browser after the pair has closed (ADR 0206, B2).
    before: Option<u32>,
    /// In a new instance: the instance before, still there after the pair ended (ADR 0296).
    lingering: Option<u32>,
    /// Who asked for the agent channel while a restart held it off: it starts once the
    /// restart is over (ADR 0133, T-agent).
    channel_wanted: Option<Wanted>,
    /// Not a restart's, but of the binary it would start (step 4): the thread that looks at
    /// the binary on focus, on Unix, where `oso-restart` runs, and what was said of it.
    looker: Option<carry::notice::Looker>,
    notice: carry::notice::Notice,
    /// Since when every native session has been idle, while a restart waits for them (ADR
    /// 0165, part 4b).
    pub(super) wait: IdleClock,
    /// The native sessions a restart ends before its thread starts, until each has (part 4c).
    ending: Option<ending::Ending>,
    /// The native sessions this instance ended for the restart under way, which the state
    /// resumes in the new instance, or which resume here if it stays (part 4c).
    ended: Vec<(SessionKey, NativeResume)>,
    /// The native sessions that had background work when `oso-restart` ran, which its
    /// question named: work in another, once it waited, stops it (part 4b, amended
    /// 2026-11-29). Until the restart is over, its second start included.
    agreed: Vec<BufferId>,
    /// The shell commands and Flutter apps `oso-restart`'s question named as it opened.
    named: Ends,
    /// Those the person's `y` agreed to end, until the restart is over; empty for any other
    /// restart.
    pub(super) ends: Ends,
    /// What the new oso's looks at the sessions' hosts found (ADR 0312).
    hosts: hosts::HostLooks,
    /// The restart's thread waits for CEF to end before it swaps a build in: by when the pages
    /// must have closed, and where the answer goes (ADR 0206, B2).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browser_ending: Option<(Instant, std::sync::mpsc::Sender<Result<(), String>>)>,
    /// Agents' restarts: whether they ask, and the one that waits or is under way (ADR 0230).
    pub(super) agent: AgentRestart,
}

/// Why an export under `oso-restart` refuses native sessions that run, when the new instance
/// cannot take them over running: the restart starts again, ending them first.
pub(in crate::app) const NATIVES_OLD_WAY: &str =
    "the new oso cannot take running claude sessions over";

/// Who asked for the agent channel while a restart held it off.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Wanted {
    /// The person, or the configuration.
    Person,
    /// A hosted session that started or came back.
    Session,
}

impl App {
    /// What this instance starts on `oso-restart`, and, if it takes over from the instance
    /// `parent` through `pair`, those two, until the window is up. With `own`, the identity of
    /// that binary as this instance started, it also starts the thread that looks at it on
    /// focus.
    pub fn set_restart(
        &mut self,
        start: carry::going::Start,
        own: Option<carry::notice::Identity>,
        taking_over: Option<carry::coming::Inherited>,
    ) {
        // `oso-restart` runs on Unix only, so only there is a changed binary worth saying.
        self.restart.agent.own = own;
        #[cfg(not(unix))]
        let _ = own;
        #[cfg(unix)]
        if let (Some(path), Some(own)) = (start.binary.clone(), own) {
            let waker = self.waker.clone();
            match carry::notice::Looker::start(path, own, move |found| {
                waker.send(UserEvent::BinaryChanged(found));
            }) {
                Ok(looker) => self.restart.looker = Some(looker),
                Err(e) => log::warn!("cannot look for a new binary: {e}"),
            }
        }
        self.restart.start = Some(start);
        self.restart.before = taking_over.as_ref().map(carry::coming::Inherited::parent);
        self.restart.coming = taking_over;
    }

    /// On focus: looks at the binary this instance came from again, off the UI thread.
    pub(super) fn look_at_binary(&self) {
        if let Some(looker) = &self.restart.looker {
            looker.look_again();
        }
    }

    /// The binary changed: says so once, unless a restart is under way or this
    /// instance still takes over, when a later focus says it.
    pub(super) fn binary_found(&mut self, found: &carry::notice::Found) {
        if self.restart.under_way || self.restart.taking_over || self.restart.coming.is_some() {
            return;
        }
        if let Some(said) = self.restart.notice.say(found) {
            self.editor.message(said);
            self.request_redraw();
        }
    }

    /// After each event: in a new instance whose window is up, starts the thread that reads
    /// the pair.
    pub(super) fn sync_restart(&mut self) {
        if self.view.is_some()
            && let Some(inherited) = self.restart.coming.take()
        {
            self.read_the_pair(inherited);
        }
    }

    fn read_the_pair(&mut self, inherited: carry::coming::Inherited) {
        // A new instance that ends before it speaks, for an end-to-end flow.
        #[cfg(feature = "dev")]
        if dev_fails_at("hello") {
            std::process::exit(3);
        }
        let waker = self.waker.clone();
        // Whether it attaches the hosts the instance going lets go, and looks at them first (ADR
        // 0312, step 5).
        #[cfg(unix)]
        let hosts = crate::sessions::stream::host::may_attach().then(|| {
            Box::new(crate::sessions::hosts::restart_look::look_before_restart)
                as carry::host_looks::Looker
        });
        #[cfg(not(unix))]
        let hosts = None;
        match carry::coming::spawn(inherited, hosts, move |asked| {
            waker.send(UserEvent::Restart(asked))
        }) {
            Ok(()) => self.restart.taking_over = true,
            Err(e) => log::warn!("oso-restart: cannot read the pair: {e}"),
        }
    }

    /// Whether a restart holds the agent channel off: while one is under way here, or this
    /// instance still takes over. `wanted` is who asked, for when it is over.
    pub(super) fn restart_holds_the_channel(&mut self, wanted: Wanted) -> bool {
        let holds = self.restart_holds();
        if holds && self.restart.channel_wanted != Some(Wanted::Person) {
            self.restart.channel_wanted = Some(wanted);
        }
        holds
    }

    /// Whether a restart under way here carries the native sessions that run, rather than
    /// ending them first (ADR 0281).
    pub(in crate::app) fn restart_carries_natives(&self) -> bool {
        self.restart.under_way && !self.restart.old_way
    }

    /// Whether this instance is going: a restart under way here, ending the native sessions
    /// first or not. Nothing resumes then (ADR 0165, part 4c).
    pub(in crate::app) fn restart_going(&self) -> bool {
        self.restart.under_way || self.restart.ending.is_some()
    }

    /// In a new instance: the instance before's process id, if a restart started this one.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(in crate::app) fn instance_before(&self) -> Option<u32> {
        self.restart.before
    }

    /// Whether `oso-restart` started this instance.
    #[cfg_attr(not(unix), expect(dead_code, reason = "hosts run on Unix only"))]
    pub(in crate::app) fn restarted_into(&self) -> bool {
        self.restart.before.is_some()
    }

    /// Whether a restart is under way here, ending the native sessions first or not, or this
    /// instance still takes over.
    pub(in crate::app) fn restart_holds(&self) -> bool {
        self.restart_going() || self.restart.taking_over
    }

    /// Whether a restart's state may still come to this instance, or a restart holds it.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(in crate::app) fn restart_may_come(&self) -> bool {
        self.restart.coming.is_some() || self.restart_holds()
    }

    /// Starts the agent channel if it was asked for while a restart held it off.
    fn start_the_channel_held_off(&mut self) {
        match self.restart.channel_wanted.take() {
            Some(Wanted::Person) => self.start_agent_channel(),
            Some(Wanted::Session) => self.turn_agent_channel_on_for_a_session(),
            None => {}
        }
        // Nothing starts: no later start says again what was said of this restart.
        if !self.agent_channel_starting() {
            self.restart.stayed = None;
        }
    }

    /// `oso-restart`: starts the restart's thread, if this instance may hand over, or waits
    /// for the native sessions to be idle first (ADR 0165, part 4b).
    pub(super) fn begin_restart(&mut self) {
        let refused = if self.restart_going() {
            Err("a restart is under way".to_owned())
        } else {
            self.check_handover_ending(true, true, &self.restart.ends)
                .map(drop)
        };
        let Some(start) = self.restart.start.clone().filter(|_| refused.is_ok()) else {
            let why = refused
                .err()
                .unwrap_or_else(|| "this instance cannot restart".into());
            self.agent_restart_dropped();
            self.restart.hosts = hosts::HostLooks::default();
            self.editor.set_restart_when_idle(false);
            self.editor.message(format!("oso-restart: {why}"));
            self.request_redraw();
            return;
        };
        // The restart replaces an exit that waits, which would end what it carries.
        if self.editor.quit_when_idle() {
            self.editor.set_quit_when_idle(false);
            self.editor.reset_exit_guard();
        }
        // Nor does it end work no question named in a session whose host the new oso cannot
        // attach, which may have started while the restart waited.
        if let Some(why) = self.unattachable_work_unasked() {
            self.editor.set_restart_when_idle(false);
            self.restart_stays(why);
            self.request_redraw();
            return;
        }
        if self.wait_to_restart() {
            self.request_redraw();
            return;
        }
        // A build that cannot take running sessions over carries none either: on Unix only,
        // and a dev build's end-to-end flow says so with `OSO_DEV_NO_NATIVE_PIPES`.
        let old_way = !self.restart_carries_next();
        // Once it waited, a session may have left work running that no question named, which
        // ending the sessions would end; a carried session's runs on.
        if old_way && self.background_since_asked() {
            self.request_redraw();
            return;
        }
        self.editor.set_restart_when_idle(false);
        self.restart.channel_was = self.channel_mode_now();
        // An agent must not see or steer the restart (ADR 0133, T-agent). A call it made that
        // had not run is answered so, and its bridge holds it for the new instance (ADR 0281).
        self.stop_agent_channel_for_restart();
        self.restart.old_way = old_way;
        self.end_natives_then_start(start);
    }

    /// The restart's thread asks for CEF to end before it swaps a build into `oso.app` (ADR
    /// 0206, B2): at once if no page is open, else once every page has closed, and an error if
    /// they have not in [`RESTART_CLOSE_LIMIT`](super::browser::RESTART_CLOSE_LIMIT) or this
    /// instance is leaving. Only a restart that swaps a build ends CEF before the new instance
    /// starts; any other leaves it running until this instance exits, so that its pages stay
    /// usable if the restart stays.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(in crate::app) fn end_browser_for_swap(
        &mut self,
        reply: std::sync::mpsc::Sender<Result<(), String>>,
    ) {
        if self.leaving.is_under_way() || !self.restart.under_way {
            let _ = reply.send(Err("no restart is under way".into()));
            return;
        }
        if self.end_browser_for_restart() {
            let _ = reply.send(Ok(()));
            return;
        }
        let by = Instant::now() + super::browser::RESTART_CLOSE_LIMIT;
        self.restart.browser_ending = Some((by, reply));
        self.editor.message("Restarting: the web pages close…");
        self.request_redraw();
    }

    /// The browser told that a page closed: once every page has, CEF ends for the swap that
    /// waits for it, and the restart's thread is told.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(in crate::app) fn browser_closed_for_restart(&mut self) {
        if self.restart.browser_ending.is_none() || self.browser_open_pages() > 0 {
            return;
        }
        let Some((_, reply)) = self.restart.browser_ending.take() else {
            return;
        };
        let ended = if self.leaving.is_under_way() {
            Err("oso is quitting".to_owned())
        } else if self.end_browser_for_restart() {
            self.editor.message("Restarting…");
            Ok(())
        } else {
            Err("the browser did not end".to_owned())
        };
        let _ = reply.send(ended);
        self.request_redraw();
    }

    /// The native sessions the state resumes in the new instance: those ended for this
    /// restart, or, under `oso dev`'s order, which ends none first, those that run still,
    /// which the exit ends.
    pub(in crate::app) fn native_resumes(&self) -> Vec<NativeResume> {
        let mut resumes = self.natives_ended(&self.restart.ended);
        if self.restart.under_way {
            return resumes;
        }
        for running in self.running_native_resumes() {
            if resumes.iter().all(|resume| resume.id != running.id) {
                resumes.push(running);
            }
        }
        resumes
    }

    /// Starts the restart's thread.
    fn start_the_restart(&mut self, start: carry::going::Start) {
        // Nothing of a buffer float is carried (ADR 0193), nor the files it was opened on.
        self.close_viewer();
        if self.editor.buffer_float().is_some() {
            self.editor.close_buffer_float();
            self.request_redraw();
        }
        // The new instance reads the sessions, spaces and recent files as it starts, before this
        // one exits. The native sessions it carries run on (ADR 0281); under the old way, they
        // have ended.
        match self.restart.old_way {
            true => self.flush_records(),
            false => self.flush_records_keeping_natives(),
        }
        // A CEF build staged, or the one before for a rollback, swaps in first (ADR 0206, B7b),
        // CEF ending just before it. Otherwise CEF runs on until this instance exits, and the
        // new one loads it only once this one has gone (B2).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        let start = carry::going::Start {
            before: self.browser_swap(),
            ..start
        };
        let waker = self.waker.clone();
        match carry::going::spawn(start, move |asked| waker.send(UserEvent::Restart(asked))) {
            Ok(()) => {
                self.restart.under_way = true;
                self.editor.message("Restarting…");
            }
            Err(e) => self.restart_stays(format!("cannot start the restart: {e}")),
        }
    }

    /// What a thread of the restart asks.
    pub(super) fn restart_asked(&mut self, event_loop: &Loop<'_>, asked: Asked) {
        match asked {
            Asked::Op { op, passed, reply } => {
                if self.is_leaving(event_loop) {
                    let _ = reply.send(Err("the editor is shutting down".into()));
                    return;
                }
                self.drop_stale_texts();
                if let Some((reply, result)) = self.answer_restart(op, reply, passed) {
                    let _ = reply.send(result);
                }
            }
            Asked::Exit { generation, reply } => {
                // An exit refused at the last moment, for an end-to-end flow.
                #[cfg(feature = "dev")]
                if dev_fails_at("exit") {
                    let _ = reply.send(Err(carry::EXIT_REFUSED.to_owned()));
                    return;
                }
                let _ = reply.send(self.exit_for_restart(event_loop, Some(generation)));
            }
            Asked::Stays(why) => self.restart_stays(why),
            Asked::CannotAttach(hosts) => self.hosts_cannot_attach(&hosts),
            Asked::PreviousStays { generation } => {
                self.left_by_the_one_before(event_loop, generation);
            }
            Asked::BeforeLingers { pid, long } => self.before_lingers(pid, long),
            Asked::BeforeGone { took, record } => self.before_ended_late(took, record.as_ref()),
            Asked::Over => {
                self.restart.lingering = None;
                self.restart.taking_over = false;
                self.start_the_channel_held_off();
            }
        }
        self.request_redraw();
    }

    /// The restart is over and this instance stays: its terminals read again, the channel comes
    /// back if it was on, and why is said.
    fn restart_stays(&mut self, why: String) {
        self.restart.under_way = false;
        // A swap that waited for CEF to end has given up.
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        {
            self.restart.browser_ending = None;
            self.browser_pages_go_on();
        }
        // A new oso that cannot take the sessions over running: the restart waits for them to be
        // idle, ends them, and starts again (section 6). The channel is back meanwhile.
        let old_way = std::mem::take(&mut self.restart.old_way);
        let again = std::mem::take(&mut self.restart.hosts).started_again();
        if why.contains(NATIVES_OLD_WAY) && !old_way && !self.restart.skewed && !again {
            log::info!("oso-restart: {why}; it waits for the native sessions to be idle");
            self.resume_terminals();
            self.forget_export();
            self.restart.skewed = true;
            self.restore_the_channel();
            self.start_the_channel_held_off();
            self.begin_restart();
            return;
        }
        self.restart.skewed = false;
        self.restart.agreed.clear();
        self.agent_restart_dropped();
        self.resume_terminals();
        self.forget_export();
        // Before the channel comes back: an agent sees them resuming, never stopped by this.
        let ended = std::mem::take(&mut self.restart.ended);
        self.resume_natives_ended(ended.into_iter().map(|(key, _)| key).collect());
        self.restore_the_channel();
        self.start_the_channel_held_off();
        self.say_of_the_restart(format!("oso-restart: {why}; everything stays here"));
    }

    /// In a new instance: the one before stays. Its terminals are given up here, and this one
    /// closes unless it was changed since the import.
    fn left_by_the_one_before(&mut self, event_loop: &Loop<'_>, generation: Option<u64>) {
        let passed = Passed {
            parent: true,
            ..Passed::default()
        };
        if let Err(why) = self.import_terminals(None, passed) {
            log::debug!("oso-restart: the carried terminals were not given up: {why}");
        }
        // The native sessions it named resume there (ADR 0165, part 4c).
        self.natives_before_gone(false);
        let allowed = carry::exit_allowed(&self.editor, generation)
            .and_then(|()| self.refuse_unsent_queues());
        if generation.is_some() && allowed.is_ok() {
            self.leave(event_loop, true);
        } else {
            self.editor.message(
                "oso-restart: the oso before stays, and so does this one, as it was changed here",
            );
        }
    }
}

/// Whether a dev build's end-to-end flow asks the restart to stop short at `point`
/// (`OSO_DEV_RESTART_FAIL`): `hello`, the new instance ends before it speaks, `exit`, the
/// instance going refuses to exit once the new one holds everything, or `ending`, the sessions it
/// ends have only 1 s to.
#[cfg(feature = "dev")]
fn dev_fails_at(point: &str) -> bool {
    std::env::var("OSO_DEV_RESTART_FAIL").is_ok_and(|asked| asked == point)
}
