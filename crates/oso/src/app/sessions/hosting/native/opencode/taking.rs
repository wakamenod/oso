//! Taking a session on opencode over from its host (ADR 0341, step 7.4): what the app keeps of its process, as
//! the oso before said it, and the first message that had not gone.
//!
//! Must not depend on: sockets or the host's protocol.
//!
//! - The reader goes on from the host's log, and the plugin says again what runs once it is back. Until then
//!   nothing is sent: a message waits, as in a start.
//! - **The first message** is in the host's memory until it goes. The log wins: a message it holds went, and
//!   is not offered again. One that did not go waits first in the queue, and the person sends it.

use std::time::Instant;

use oso_platform::process::Carried;

use super::super::buffer::STOPPED_ON_OPENCODE;
use super::super::resumed::ResumeFor;
use super::{Cut, Watch};
use crate::app::App;
use crate::carry::host_blob::{self, First, HostBlob};
use crate::sessions::driver::Driver;
use crate::sessions::native::control::Control;
use crate::sessions::native::interrupt::Interrupt;
use crate::sessions::stream::host::found::Unfinished;
use crate::sessions::worker::SessionKey;

/// Of a first message that had no room in the host.
const NOT_KEPT: &str = "Your first message was not kept: write it again.";

/// Of a session whose opencode did not end in time, so that a second one would work beside it.
const NOT_ENDED: &str = "Not resumed: its opencode has not ended yet. session-resume resumes it.";

/// The note of a stopped session whose host's log shows that opencode never opened its conversation, in the place of
/// the one that says that opencode keeps it.
const NEVER_OPENED: &str = "Stopped. opencode never opened its conversation.";

impl App {
    /// Has native session `key`, whose process is taken over, be on opencode as `blob` says. Before its
    /// plugin is heard here.
    pub(in crate::app::sessions::hosting::native) fn taken_over_on_opencode(
        &mut self,
        key: SessionKey,
        blob: &HostBlob,
    ) {
        let plugins = &mut self.hosting.natives.permissions.plugins;
        plugins.wait_for(key, !blob.own_permissions);
        self.hosting.natives.slash_listed = None;
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.driver = Driver::Opencode;
            native.control = Some(Control::none());
            native.interrupt = Interrupt::cancelling();
            native.opencode = Some(Watch::of_taken_over(
                Instant::now(),
                blob.own_permissions,
                blob.own_turn,
                blob.oso,
            ));
        }
    }

    /// Offers native session `key`'s `first` message, which its host kept, unless it went (`prompted`): it
    /// waits in the queue for the person.
    pub(in crate::app::sessions::hosting::native) fn offer_first(
        &mut self,
        key: SessionKey,
        first: Option<First>,
        prompted: bool,
    ) {
        match first.filter(|_| !prompted) {
            None => {}
            Some(First::Kept(text)) => {
                if let Some(native) = self.hosting.natives.map.get_mut(&key) {
                    native.composing.offer(text);
                }
                self.draw_queue(key);
            }
            Some(First::LeftOut) => self.native_note_row(key, NOT_KEPT),
        }
    }

    /// The opencode of a session was told to end, as it cannot go on with this oso: until it has gone, nothing
    /// resumes the session, the person neither.
    pub(in crate::app) fn host_ending(&mut self, unfinished: &Unfinished) {
        if let Some(key) = self.stopped_native(&unfinished.session) {
            let process = Carried::new(unfinished.pid, unfinished.started);
            (self.hosting.natives.resuming.attaching).ends(key, process);
        }
    }

    /// The opencodes of `ended` have gone, or were waited for long enough.
    pub(in crate::app) fn hosts_unfinished(&mut self, ended: Vec<Unfinished>) {
        for unfinished in ended {
            self.host_unfinished(unfinished);
        }
        self.request_redraw();
    }

    /// Has stopped native session `key` say that its conversation was never opened, unless the record knows one.
    pub(in crate::app::sessions::hosting::native) fn say_never_opened(&mut self, key: SessionKey) {
        if (self.hosting.table.get(key)).is_none_or(|session| session.conversation.is_some()) {
            return;
        }
        (self.hosting.natives.resuming.attaching).never_opened(key);
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            let hidden = native.rows.hide_note(STOPPED_ON_OPENCODE);
            super::super::draw(&mut self.editor, native, hidden);
        }
        self.native_note_row(key, NEVER_OPENED);
    }

    /// Native session `key`, whose host's log names `conversation`, resumes there, if the record names none: the
    /// oso before may have crashed before it was written.
    pub(in crate::app::sessions::hosting::native) fn learn_conversation(
        &mut self,
        key: SessionKey,
        conversation: Option<String>,
    ) {
        let session = self.hosting.table.get_mut(key);
        let Some(session) = session.filter(|session| session.conversation.is_none()) else {
            return;
        };
        if conversation.is_some() {
            session.conversation = conversation;
            self.hosting.unsaved = true;
        }
    }

    /// The session resumes, as one that a restart ended does, unless its opencode still runs; what was sent it
    /// waits for the person.
    fn host_unfinished(&mut self, unfinished: Unfinished) {
        let Unfinished {
            session,
            blob,
            prompted,
            never_opened,
            conversation,
            ..
        } = unfinished;
        let Some(key) = self.stopped_native(&session) else {
            return;
        };
        self.learn_conversation(key, conversation);
        let blob = host_blob::read(&blob);
        let Some(resume) = (blob.resume.filter(|resume| resume.id == session))
            .or_else(|| self.native_resume_of(key))
        else {
            return;
        };
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.cut = Cut {
                turn: blob.turn.is_some() && prompted || blob.own_turn,
                subagents: false,
            };
        }
        if never_opened {
            self.say_never_opened(key);
        }
        self.offer_first(key, blob.first, prompted);
        if (self.hosting.natives.resuming.attaching).still_ends(key) {
            log::warn!("session hosts: an opencode that was told to end still runs");
            self.native_note_row(key, NOT_ENDED);
        } else {
            self.hosting.natives.resuming.asked.push(key);
            self.hosting.natives.resuming.replaced.push(key);
            self.resume_native_carried(key, &resume, ResumeFor::Replaced);
        }
        self.composer_ended(key);
    }
}
