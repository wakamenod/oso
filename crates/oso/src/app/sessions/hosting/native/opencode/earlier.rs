//! The earlier turns of a session on opencode that was taken over from its host (ADR 0341, step 7.4): read by a
//! second, short-lived opencode, and put in above what the one at work says.
//!
//! Must not depend on: opencode's lines or how a process is started; `start::opencode::earlier` reads.
//!
//! - Rows are kept free as the session is taken over, before its log is read again, so no live row moves.
//! - **One reading at a time** in all of oso, each once its session's log was read again. Its trust is judged as a
//!   resume's is, and taken back while it runs once the project is trusted no longer.
//! - What was read shows only where the seam says that it is before the log. Otherwise, or if nothing was read, a row
//!   above the live ones says why, and `native-session-read-earlier` reads again. The live rows stay as they are.
//! - What comes back for a session that is not the one it was read for, as one resumed since, is dropped.

use std::collections::VecDeque;
use std::ops::Range;

use oso_platform::process::Carried;

use crate::app::{App, UserEvent};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::opencode::reader::loading::Loaded;
use crate::sessions::driver::opencode::seam::Seam;
use crate::sessions::hosted::Run;
use crate::sessions::native::past::Past;
use crate::sessions::start::opencode::earlier::{Answer, Ask, Missing, read};
use crate::sessions::start::trust::{Judged, Kept, Stands, TrustRecord};
use crate::sessions::worker::SessionKey;
use crate::terminal::hosted::find_shell;

use super::super::past::above;

const AGAIN: &str = "Earlier messages could not be read. Press g to try again.";
const UPDATED: &str =
    "Earlier messages are not shown: opencode was updated after this session started.";
const NO_PROGRAM: &str =
    "Earlier messages are not shown: oso cannot tell which opencode this session runs.";
const NOT_TRUSTED: &str = "Earlier messages are not shown: the project is not trusted now.";
const NO_SEAM: &str =
    "Earlier messages are not shown: oso cannot tell where they end and the messages here begin.";

/// What the app keeps of a taken-over session's earlier turns until they are in.
#[derive(Debug)]
pub(in crate::app::sessions::hosting::native) struct Above {
    /// The rows kept free for them.
    free: Range<usize>,
    seam: Seam,
    /// The version its opencode said, empty until its log says so.
    version: String,
    /// What the row above the live ones says, if nothing was read.
    failed: Option<&'static str>,
    /// They wait to be read, or are being read.
    asked: bool,
}

/// The readings of all sessions: one at a time.
#[derive(Debug, Default)]
pub(in crate::app::sessions::hosting::native) struct Readings {
    under_way: Option<UnderWay>,
    waiting: VecDeque<SessionKey>,
    /// The number of the last one started.
    last: u64,
}

#[derive(Debug)]
struct UnderWay {
    key: SessionKey,
    number: u64,
    kept: Option<Kept>,
}

impl App {
    /// Keeps rows free in native session `key`, which is being taken over, for its earlier turns, before anything
    /// is drawn of what it says: none if its rows hold some of its conversation.
    pub(in crate::app::sessions::hosting::native) fn keep_rows_above(
        &mut self,
        key: SessionKey,
    ) -> Option<Range<usize>> {
        let native = self.hosting.natives.map.get_mut(&key)?;
        (!native.rows.holds_conversation()).then(|| above::keep_free(native))
    }

    /// Native session `key` was taken over, `free` kept for its earlier turns.
    pub(in crate::app::sessions::hosting::native) fn earlier_to_read(
        &mut self,
        key: SessionKey,
        free: Option<Range<usize>>,
    ) {
        let native = self.hosting.natives.map.get_mut(&key);
        if let (Some(watch), Some(free)) = (native.and_then(|n| n.opencode.as_mut()), free) {
            watch.above = Some(Above {
                free,
                seam: Seam::default(),
                version: String::new(),
                failed: None,
                asked: false,
            });
        }
    }

    fn above(&mut self, key: SessionKey) -> Option<&mut Above> {
        let native = self.hosting.natives.map.get_mut(&key)?;
        native.opencode.as_mut()?.above.as_mut()
    }

    /// Notes what `events` of native session `key`, of its log or live, say that its earlier turns are told by.
    pub(super) fn earlier_heard(&mut self, key: SessionKey, events: &[Event]) {
        let Some(above) = self.above(key) else {
            return;
        };
        for event in events {
            if let Event::Ready { ready, .. } = event {
                above.version.clone_from(&ready.version);
            }
            above.seam.take(event);
        }
    }

    /// Native session `key`'s log was handed on whole. Has its earlier turns read, once those before it are, if some wait to be.
    pub(super) fn read_earlier(&mut self, key: SessionKey) {
        match self.above(key) {
            Some(above) if !above.asked => above.asked = true,
            _ => return,
        }
        let readings = &mut self.hosting.natives.resuming.attaching.readings;
        readings.waiting.push_back(key);
        self.next_reading();
    }

    /// `native-session-read-earlier` in native session `key`: reads them again if they were not read.
    pub(in crate::app::sessions::hosting::native) fn read_earlier_again(
        &mut self,
        key: SessionKey,
    ) {
        let failed = self.above(key).and_then(|above| above.failed.take());
        let Some(failed) = failed else {
            return (self.editor).message("No earlier messages wait to be read here");
        };
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            let hidden = native.rows.hide_note(failed);
            super::super::draw(&mut self.editor, native, hidden);
        }
        self.read_earlier(key);
        self.request_redraw();
    }

    /// Starts the next reading that waits, once the record of trusted projects was read, as a resume waits for it.
    fn next_reading(&mut self) {
        if matches!(self.trust_record(), TrustRecord::Unread) {
            return;
        }
        while self
            .hosting
            .natives
            .resuming
            .attaching
            .readings
            .under_way
            .is_none()
        {
            let readings = &mut self.hosting.natives.resuming.attaching.readings;
            let Some(key) = readings.waiting.pop_front() else {
                return;
            };
            if let Err(why) = self.start_reading(key) {
                self.earlier_failed(key, said(why));
            }
        }
    }

    /// Reads native session `key`'s earlier turns on a thread of their own.
    fn start_reading(&mut self, key: SessionKey) -> Result<(), Missing> {
        let session = self.hosting.table.get(key).ok_or(Missing::Failed)?;
        let (Run::Running { child: Some(pid) }, Some(started), Some(conversation)) =
            (&session.run, session.started, session.conversation.clone())
        else {
            return Err(Missing::NoProgram);
        };
        let process = Carried::new(*pid, started);
        let (directory, project) = (session.directory.clone(), session.root.clone());
        let (name, state) = (session.name.clone(), crate::app::reviews::state());
        // One there would run under the space's rules, which are for Claude Code's line.
        if self.is_space_directory(&directory) {
            return Err(Missing::NotTrusted);
        }
        let judged = self
            .native_resume_trust(&name, &directory, project.as_deref(), true)
            .map_err(|_| Missing::NotTrusted)?;
        let kept = judged.kept();
        let version = match self.above(key) {
            Some(above) if !above.version.is_empty() => {
                above.seam.load_starts();
                above.version.clone()
            }
            _ => return Err(Missing::NoProgram),
        };
        let settings = self.terminal_settings();
        let env = self.configuration.session_env().to_vec();
        let state = state.ok_or(Missing::Failed)?;
        let readings = &mut self.hosting.natives.resuming.attaching.readings;
        readings.last += 1;
        let number = readings.last;
        let waker = self.waker.clone();
        let ask = move || -> Answer {
            let trusted = stands(judged)?;
            let shell = find_shell(&settings)
                .map_err(|_| Missing::Failed)?
                .executable;
            let ask = Ask {
                process,
                version,
                conversation,
                directory,
                project,
                shell,
                env: (settings.env, env),
                state,
            };
            read(&ask, || trusted.now())
        };
        std::thread::Builder::new()
            .name("oso-opencode-earlier".into())
            .spawn(move || waker.send(UserEvent::EarlierRead(key, number, Box::new(ask()))))
            .map_err(|_| Missing::Failed)?;
        let readings = &mut self.hosting.natives.resuming.attaching.readings;
        readings.under_way = Some(UnderWay { key, number, kept });
        Ok(())
    }

    /// After each event: starts a reading that waited for the record of trusted projects; and the trust of a reading under way is taken back once its project is trusted no longer, or
    /// its session is gone.
    pub(in crate::app::sessions::hosting::native) fn sync_reading(&mut self) {
        let readings = &self.hosting.natives.resuming.attaching.readings;
        let Some(under_way) = &readings.under_way else {
            if !readings.waiting.is_empty() {
                self.next_reading();
            }
            return;
        };
        let Some(kept) = &under_way.kept else {
            return;
        };
        if !self.hosting.natives.map.contains_key(&under_way.key) || !self.trust_stands(kept) {
            kept.revoke();
        }
    }

    /// Reading `number`, of native session `key`, ended.
    pub(in crate::app) fn earlier_read(&mut self, key: SessionKey, number: u64, read: Answer) {
        let readings = &mut self.hosting.natives.resuming.attaching.readings;
        if (readings.under_way.as_ref()).is_none_or(|under_way| under_way.number != number) {
            return;
        }
        readings.under_way = None;
        // Resumed since, it has rows of its own.
        if self.above(key).is_some_and(|above| above.asked) {
            match read {
                Ok(loaded) => self.earlier_loaded(key, loaded),
                Err(why) => self.earlier_failed(key, said(why)),
            }
        }
        self.next_reading();
        self.request_redraw();
    }

    fn earlier_loaded(&mut self, key: SessionKey, loaded: Loaded) {
        let before = self.above(key).and_then(|above| above.seam.before(loaded));
        let Some(before) = before else {
            return self.earlier_failed(key, NO_SEAM);
        };
        let mut past = Past::loaded(before);
        self.keep_native_pictures(key, super::super::pictures::of_past(&mut past.said));
        let sent = super::super::sent_files::of_past(&past.said);
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let above = (native.opencode.as_mut()).and_then(|watch| watch.above.take());
        if let Some(above) = above {
            above::fill(native, above.free, past);
        }
        self.read_sent_files(key, sent, false);
    }

    /// Says `why` above what native session `key` holds.
    fn earlier_failed(&mut self, key: SessionKey, why: &'static str) {
        log::info!("native session {key}: its earlier turns are not in: {why}");
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let Some(above) = (native.opencode.as_mut()).and_then(|watch| watch.above.as_mut()) else {
            return;
        };
        (above.asked, above.failed) = (false, Some(why));
        let free = above.free.clone();
        above::say(native, free, why);
    }
}

fn stands(judged: Judged) -> Result<Stands, Missing> {
    Stands::of(judged).map_err(|why| {
        log::info!("earlier turns: not read: {why}");
        Missing::NotTrusted
    })
}

/// What the row says of `why` nothing was read.
fn said(why: Missing) -> &'static str {
    match why {
        Missing::NotTrusted => NOT_TRUSTED,
        Missing::NoProgram => NO_PROGRAM,
        Missing::Updated => UPDATED,
        Missing::Refused | Missing::Failed => AGAIN,
    }
}
