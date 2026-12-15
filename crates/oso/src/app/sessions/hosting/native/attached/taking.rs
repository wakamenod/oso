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
use super::super::note::NativeState;
use super::{Replaying, kept_running};
use crate::app::App;
use crate::carry::host_blob;
use crate::carry::native_carried::{NativeCarried, Turn};
use crate::carry::terminals::CarriedBridge;
use crate::sessions::hosted::Run;
use crate::sessions::stream::host::{self, found};
use crate::sessions::stream::{self, Out};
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
        let looked = self.to_attach();
        (self.hosting.natives.resuming.attaching).looks_for(looked.into_iter().map(|(key, _)| key));
        self.hold_unawaited();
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
        let waker = self.waker.clone();
        let started = std::thread::Builder::new()
            .name("oso-native-attach".into())
            .spawn(move || {
                if let Some(delay) = host::attach_delay() {
                    std::thread::sleep(delay);
                }
                let busy = if restarted {
                    RESTART_BUSY
                } else {
                    Duration::ZERO
                };
                let found = found::find(&stopped, busy);
                waker.send(crate::app::UserEvent::HostsFound(
                    Box::new(found),
                    restarted,
                ));
            });
        if let Err(e) = started {
            log::warn!("session hosts: cannot start the thread that attaches them: {e}");
            self.looked_for_hosts();
        }
    }

    /// The look for hosts ended: each session it did not take over is no longer awaited, and
    /// what was sent to it waits for the person. One taken over is awaited until its stream is
    /// let through (`native_adopted`).
    fn looked_for_hosts(&mut self) {
        self.hosting.natives.resuming.attaching.looked();
        self.hold_unawaited();
    }

    /// What was sent to each session with no process that is no longer awaited, its queue not
    /// paused yet, waits for the person, as for a session that ended (ADR 0165, step 2). Not
    /// one starting, as the person resumed it, nor one a restart resumes.
    fn hold_unawaited(&mut self) {
        let natives = &self.hosting.natives;
        let held: Vec<SessionKey> = (natives.map.iter())
            .filter(|(key, native)| {
                native.stream.is_none()
                    && native.state != NativeState::Starting
                    && native.composing.queued() > 0
                    && native.composing.queue().paused().is_none()
                    && !natives.resuming.attaching.awaits(**key)
                    && !(self.hosting.table.get(**key))
                        .is_some_and(|session| natives.resuming.restarts(session.id.as_str()))
            })
            .map(|(key, _)| *key)
            .collect();
        for key in held {
            self.composer_ended(key);
        }
    }

    /// The hosts attached, after a restart if `restarted`: each session taken over, or told
    /// how its `claude` ended; and those left (step 6b).
    pub(in crate::app) fn hosts_found(&mut self, found: found::Hosts, restarted: bool) {
        let mut names = Vec::new();
        for looked in found.looked {
            match looked {
                found::Looked::Found(found) => {
                    names.extend(self.take_over_host(*found, restarted));
                }
                found::Looked::Ended { session, end } => self.host_ended(&session, end),
            }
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
            1 => (self.editor).message("Reattached 1 session that kept running while oso was not."),
            n => (self.editor).message(format!(
                "Reattached {n} sessions that kept running while oso was not."
            )),
        }
        self.request_redraw();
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
            background: 0,
            rest: None,
        };
        let note = match restarted {
            true => CARRIED.to_owned(),
            false => kept_running(found.orphaned),
        };
        let Some(past) = self.taking_over(key, &entry, &note, [None, None], Vec::new()) else {
            found.stream.kill();
            return None;
        };
        let attaching = &mut self.hosting.natives.resuming.attaching;
        attaching.attached.insert(key);
        attaching.replaying.insert(key, Replaying::default());
        self.follow_oso(blob.oso);
        self.let_through(key, past, found.stream, found.gate);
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
    /// lets through what its `stream` read, held by `gate`, and hands the stream over.
    fn let_through(
        &mut self,
        key: SessionKey,
        past: Option<crate::sessions::native::past::PastAsk>,
        stream: stream::Stream,
        gate: found::Gate,
    ) {
        let directory = (self.hosting.table.get(key)).map(|session| session.directory.clone());
        let (waker, adopted) = (self.waker.clone(), self.waker.clone());
        let mut deliver: stream::Deliver = Box::new(move |out| {
            waker.send(crate::app::UserEvent::NativeSession(key, out));
        });
        let started = std::thread::Builder::new()
            .name("oso-native-attach-past".into())
            .spawn(move || {
                if let (Some(ask), Some(directory)) = (&past, &directory) {
                    let past = crate::sessions::past::read(ask, directory);
                    deliver(Out::Past(Box::new(past)));
                }
                gate.open(deliver);
                adopted.send(crate::app::UserEvent::NativeAdopted(
                    key,
                    Box::new(Ok(stream)),
                ));
            });
        if started.is_err() {
            self.native_adopted(key, Err("its thread did not start".into()));
        }
    }

    /// Session `id`'s `claude` ended while no oso was attached, as `end` says.
    pub(in crate::app) fn host_ended(&mut self, id: &str, end: End) {
        let Some(key) = self.stopped_native(id) else {
            return;
        };
        let note = match end {
            End::Code(code) => format!("claude ended while oso was not, with exit code {code}."),
            End::Signal(signal) => format!("claude ended while oso was not, by signal {signal}."),
            End::Unknown => "claude ended while oso was not.".to_owned(),
        };
        self.native_note_row(key, &note);
    }
}
