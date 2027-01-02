//! Looking for the hosts of the native sessions oso has stopped, and taking each over, on
//! Unix, where hosts run (ADR 0312, step 4b).
//!
//! Must not depend on: sockets or the host's protocol; the stream's side attaches, on a thread
//! of its own, and the session's earlier turns are read on another, before its stream is let
//! through.

use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use oso_session_host::wire::End;

use super::super::adopt::CARRIED;
use super::super::told::Told;
use super::{Replaying, again, credible, kept_running};
use crate::app::sessions::hosts::say_gone;
use crate::app::{App, UserEvent};
use crate::carry::host_blob;
use crate::carry::native_carried::{NativeCarried, Turn};
use crate::carry::terminals::CarriedBridge;
use crate::sessions::driver::Driver;
use crate::sessions::hosted::Run;
use crate::sessions::stream::host::{self, found};
use crate::sessions::stream::{self, Out, leads};
use crate::sessions::worker::SessionKey;

/// How long, after a restart, a host whose connection to the instance before has not closed
/// yet is asked again: that instance has gone, and its connection's close is on its way.
const RESTART_BUSY: Duration = Duration::from_secs(2);

impl App {
    /// Once the record is read: in a dev build with the switch on, the hosts of the native
    /// sessions stopped are looked for and attached on `oso-native-attach`; in an instance
    /// `oso-restart` started, only once the instance before has gone (`attach_hosts_left`).
    pub(in crate::app) fn attach_hosts(&mut self) {
        // From now until the look ends, after a restart too, whose look waits for the instance
        // before to go: a send to a session whose host is looked for is queued, not held. What
        // was sent before to one whose host is not looked for waits for the person.
        self.note_unnamed();
        let looked = self.to_attach();
        (self.hosting.natives.resuming.attaching).looks_for(looked.into_iter().map(|(key, _)| key));
        self.hold_unawaited();
        self.resume_wanted();
        if !self.restarted_into() {
            self.look_for_hosts(false);
        }
    }

    /// In an instance `oso-restart` started, once the instance before has gone and the record
    /// is read: the hosts it left are looked for and attached as `attach_hosts` does (ADR
    /// 0312, step 5).
    pub(in crate::app) fn attach_hosts_left(&mut self) {
        if self.restarted_into() {
            self.look_for_hosts(true);
        }
    }

    /// In an instance `oso-restart` started that stays beside the one before: that one has its hosts, and none is looked
    /// for here, now or once the record is read.
    pub(in crate::app) fn leave_hosts(&mut self) {
        self.hosting.natives.resuming.attaching.leave();
        self.looked_for_hosts();
    }

    /// The native sessions stopped whose hosts a look looks for, with their ids: none where
    /// no host may be attached.
    fn to_attach(&self) -> Vec<(SessionKey, String)> {
        if !host::may_attach() {
            return Vec::new();
        }
        let resuming = &self.hosting.natives.resuming;
        (self.hosting.table.iter())
            .filter(|session| session.native && session.run == Run::Stopped)
            .filter(|session| self.hosting.natives.has(session.key))
            .filter(|session| !resuming.restarts(session.id.as_str()))
            .map(|session| (session.key, session.id.as_str().to_owned()))
            .collect()
    }

    /// Looks for the hosts of the native sessions stopped, after a restart if `restarted`.
    fn look_for_hosts(&mut self, restarted: bool) {
        let stopped: HashSet<String> = (self.to_attach().into_iter()).map(|(_, id)| id).collect();
        if stopped.is_empty() {
            self.looked_for_hosts();
            return;
        }
        let busy = if restarted {
            RESTART_BUSY
        } else {
            Duration::ZERO
        };
        let (waker, names) = (self.waker.clone(), self.names_taker(busy));
        let started = std::thread::Builder::new()
            .name("oso-native-attach".into())
            .spawn(move || {
                if let Some(delay) = host::attach_delay() {
                    std::thread::sleep(delay);
                }
                let mut found = found::find(&stopped, busy);
                let names = names.take(&mut found);
                let ending = found.unfinished();
                waker.send(UserEvent::HostsFound(Box::new(found), names, restarted));
                say_gone(&waker, ending);
            });
        if let Err(e) = started {
            log::warn!("session hosts: cannot start the thread that attaches them: {e}");
            self.names_taken(Vec::new());
            self.looked_for_hosts();
        }
    }

    /// The look for hosts ended: each session it did not take over is no longer awaited, and
    /// what was sent to it waits for the person. One taken over is awaited until its stream is
    /// let through (`native_adopted`).
    fn looked_for_hosts(&mut self) {
        self.hosting.natives.resuming.attaching.looked();
        self.hold_unawaited();
        self.resume_wanted();
    }

    /// Resumes what the person resumed while its host was looked for (ADR 0341, step 7.4), unless it runs by
    /// now, or resumes once its opencode has gone (`hosts_unfinished`).
    fn resume_wanted(&mut self) {
        for key in self.hosting.natives.resuming.attaching.wanted() {
            let runs = (self.hosting.table.get(key)).is_none_or(|session| session.runs());
            if runs || self.hosting.natives.resuming.attaching.still_ends(key) {
                continue;
            }
            // Its host may have been silent for the look alone.
            if self.asks_host_again(key) {
                continue;
            }
            if let Err(why) = self.resume_hosted(key, false) {
                self.editor.message(why);
            }
        }
    }

    /// The hosts attached, after a restart if `restarted`: each session taken over, or told
    /// how its `claude` ended; and those left (step 6b).
    pub(in crate::app) fn hosts_found(&mut self, found: found::Hosts, restarted: bool) {
        let mut names = Vec::new();
        for looked in found.looked {
            names.extend(self.looked_at(looked, restarted));
        }
        self.hosts_left(found.left, restarted);
        self.looked_for_hosts();
        if restarted {
            // Carried as the others are, which are not said either.
            log::info!(
                "oso-restart: {} sessions attached from their hosts",
                names.len()
            );
            self.request_redraw();
            return;
        }
        for name in &names {
            (self.editor).message(format!(
                "Reattached {name}: it kept running while oso was not."
            ));
        }
        match names.len() {
            0 => {}
            1 => self.say_over_channel(
                "Reattached 1 session that kept running while oso was not.".to_owned(),
            ),
            n => self.say_over_channel(format!(
                "Reattached {n} sessions that kept running while oso was not."
            )),
        }
        self.request_redraw();
    }

    /// What became of a host, after a restart if `restarted`: its session taken over, whose name this gives, or told
    /// how its process ended, or that it ends.
    pub(in crate::app::sessions) fn looked_at(
        &mut self,
        looked: found::Looked,
        restarted: bool,
    ) -> Option<String> {
        match looked {
            found::Looked::Found(found) => return self.take_over_host(*found, restarted),
            found::Looked::Ended {
                session,
                end,
                conversation,
                never_opened,
            } => self.host_ended(&session, end, (conversation, never_opened)),
            found::Looked::Unfinished(unfinished) => self.host_ending(&unfinished),
        }
        None
    }

    /// Says that session `name` was taken over at the person's command.
    pub(in crate::app::sessions) fn say_reattached(&mut self, name: &str) {
        self.say_over_channel(format!(
            "Reattached {name}: it kept running while oso was not."
        ));
    }

    /// The stopped native session named `id`, with its buffer.
    pub(in crate::app) fn stopped_native(&self, id: &str) -> Option<SessionKey> {
        (self.hosting.table.iter())
            .find(|session| session.id.as_str() == id)
            .filter(|session| session.native && session.run == Run::Stopped)
            .map(|session| session.key)
            .filter(|key| self.hosting.natives.has(*key))
    }

    /// Takes over the session of `found`, a host attached, after a restart if `restarted`: its
    /// name, or `None` if it is no longer stopped, and the host is ended.
    pub(in crate::app) fn take_over_host(
        &mut self,
        found: found::Found,
        restarted: bool,
    ) -> Option<String> {
        let blob = host_blob::read(&found.blob);
        let key = self.stopped_native(&found.session);
        let resume = key.and_then(|key| {
            (blob.resume.clone())
                .filter(|resume| resume.id == found.session)
                .or_else(|| self.native_resume_of(key))
        });
        let (Some(key), Some(resume)) = (key, resume) else {
            log::info!("session hosts: its session is no longer stopped: the host is ended");
            found.stream.kill();
            return None;
        };
        let ran_ms = (blob.turn)
            .and_then(|turn| SystemTime::now().duration_since(turn).ok())
            .map(|ran| u64::try_from(ran.as_millis()).unwrap_or(u64::MAX));
        let entry = NativeCarried {
            resume,
            process: CarriedBridge {
                pid: found.claude,
                started: found.claude_started,
            },
            bridge: blob.bridge,
            turn: Turn {
                running: blob.turn.is_some(),
                ran_ms,
                compacting: false,
            },
            init: None,
            control: None,
            todo: None,
            next_request: found.asked.map_or(1, |asked| asked.saturating_add(1)),
            asks: Vec::new(),
            sent: Vec::new(),
            steers: Vec::new(),
            background: 0,
            rest: None,
        };
        let note = match restarted {
            true => CARRIED.to_owned(),
            false => kept_running(found.orphaned),
        };
        let told = credible(blob.ended.clone(), found.claude_started, SystemTime::now());
        let attaching = &mut self.hosting.natives.resuming.attaching;
        match again(told.as_ref(), &found.results) {
            Some(again) => _ = attaching.retold.insert(key, again),
            None => _ = attaching.retold.remove(&key),
        }
        let waits = self.wake_waits_for(key);
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.told = Told::taken_over(told, waits);
        }
        let on_opencode = found.stream.driver() == Driver::Opencode;
        // Before the note, which stands where what it says here begins.
        let free = on_opencode.then(|| self.keep_rows_above(key)).flatten();
        let Some(past) = self.taking_over(key, &entry, &note, [None, None]) else {
            found.stream.kill();
            return None;
        };
        if on_opencode {
            self.learn_conversation(key, found.conversation.clone());
            self.taken_over_on_opencode(key, &blob);
            self.earlier_to_read(key, free);
            self.offer_first(key, blob.first, found.prompted);
        }
        let attaching = &mut self.hosting.natives.resuming.attaching;
        attaching.attached.insert(key);
        // Nothing of an opencode's was drawn before, and its messages have no ids to know them by.
        if !on_opencode {
            attaching.replaying.insert(key, Replaying::default());
        }
        self.follow_oso(blob.oso);
        self.let_through(key, past, found);
        self.hosting
            .table
            .get(key)
            .map(|session| session.name.clone())
    }

    /// The bridge of a session the oso `pid` started finds this oso (ADR 0312, section 7).
    fn follow_oso(&mut self, pid: Option<u32>) {
        let Some(pid) = pid.filter(|pid| *pid != std::process::id()) else {
            return;
        };
        if !self.handover.follows.contains(&pid) {
            self.handover.follows.push(pid);
            crate::channel::mcp::write_follows(&self.handover.follows);
        }
    }

    /// Reads session `key`'s earlier turns as `past` says on `oso-native-attach-past`, then
    /// lets through what the stream of `found` read, held by its gate, and hands the stream over. Its messages know by then
    /// what the host says again.
    fn let_through(
        &mut self,
        key: SessionKey,
        past: Option<crate::sessions::native::past::PastAsk>,
        found: found::Found,
    ) {
        // Before anything goes through: a message may go before the first of it comes.
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            let again = found.results.into_iter().chain(found.taken);
            native.composing.letters.said_before(again);
        }
        let (stream, gate) = (found.stream, found.gate);
        let places = (self.hosting.table.get(key))
            .map(|session| (session.directory.clone(), session.root.clone()));
        let (waker, adopted) = (self.waker.clone(), self.waker.clone());
        let mut deliver: stream::Deliver = Box::new(move |out| {
            waker.send(UserEvent::NativeSession(key, out));
        });
        let started = std::thread::Builder::new()
            .name("oso-native-attach-past".into())
            .spawn(move || {
                if let (Some(ask), Some((directory, _))) = (&past, &places) {
                    let past = crate::sessions::past::read(ask, directory);
                    deliver(Out::Past(Box::new(past)));
                }
                if let Some(delay) = host::past_delay() {
                    std::thread::sleep(delay);
                }
                if let Some((directory, root)) = &places {
                    deliver = leads::looking(directory, root.as_deref(), deliver);
                }
                gate.open(deliver);
                adopted.send(UserEvent::NativeAdopted(
                    key,
                    Box::new(Ok((stream, Vec::new()))),
                ));
            });
        if started.is_err() {
            self.native_adopted(key, Err("its thread did not start".into()));
        }
    }

    /// Session `id`'s process ended while no oso was attached, as `end` says. Of one on opencode, its host's log
    /// names its `conversation` or shows that it was `never_opened`.
    fn host_ended(
        &mut self,
        id: &str,
        end: End,
        (conversation, never_opened): (Option<String>, bool),
    ) {
        let Some(key) = self.stopped_native(id) else {
            return;
        };
        let Some(who) = (self.hosting.natives.map.get(&key)).map(|native| native.driver.name())
        else {
            return;
        };
        let note = match end {
            End::Code(code) => format!("{who} ended while oso was not, with exit code {code}."),
            End::Signal(signal) => format!("{who} ended while oso was not, by signal {signal}."),
            End::Unknown => format!("{who} ended while oso was not."),
        };
        self.native_note_row(key, &note);
        self.learn_conversation(key, conversation);
        if never_opened {
            self.say_never_opened(key);
        }
    }
}
