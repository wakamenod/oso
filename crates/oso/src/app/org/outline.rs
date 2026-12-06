//! A large Org buffer's outline, read off the UI thread for Org's visibility commands
//! (ADR 0228, step 10): a command over a buffer above `ORG_OUTLINE_LIMIT` asks the editor for
//! it, `oso-org-outline` reads it from the text as it was, and the editor runs the command if
//! the text is still that, or asks once more.
//!
//! Must not depend on: files or how a frame is drawn; a request carries the text it reads.

use std::sync::mpsc::{self, Sender};
use std::thread;

use oso_core::editor::{OrgDone, OrgOutlineRequest};
use oso_core::org::Outline;

use super::super::{App, UserEvent, Waker};

/// What the thread read for a request.
pub(crate) struct Read {
    pub(super) request: OrgOutlineRequest,
    pub(super) outline: Outline,
}

impl std::fmt::Debug for Read {
    /// Leaves out the outline.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Read")
            .field("request", &self.request)
            .finish_non_exhaustive()
    }
}

/// Starts the thread, which sends what it read for each request through `waker`.
fn start(waker: Waker) -> Option<Sender<OrgOutlineRequest>> {
    let (requests, waiting) = mpsc::channel::<OrgOutlineRequest>();
    let spawned = thread::Builder::new()
        .name("oso-org-outline".into())
        .spawn(move || {
            for request in waiting {
                let outline = Outline::new(&request.text);
                let read = Box::new(Read { request, outline });
                if !waker.send(UserEvent::OrgOutline(read)) {
                    return;
                }
            }
        });
    match spawned {
        Ok(_) => Some(requests),
        Err(e) => {
            log::warn!("the Org outline's thread did not start: {e}");
            None
        }
    }
}

impl App {
    /// Sends the thread the outlines the commands asked for since the last event, starting it
    /// first if it is not running.
    pub(in crate::app) fn sync_org_outlines(&mut self) {
        for request in self.editor.take_org_outline_requests() {
            if self.org_outlines.is_none() {
                self.org_outlines = start(self.waker.clone());
            }
            let sent =
                (self.org_outlines.as_ref()).is_some_and(|sender| sender.send(request).is_ok());
            if !sent {
                self.org_outlines = None;
                self.editor
                    .message("The Org outline's thread is not running: nothing was folded");
            }
        }
    }

    /// The thread read an outline: the command it was for runs, or asks again.
    pub(in crate::app) fn org_outline_read(&mut self, read: Read) {
        let Read { request, outline } = read;
        match self.editor.org_outline_read(request, &outline) {
            Ok(OrgDone::Done) => {}
            Ok(OrgDone::Indent) => {
                if let Err(e) = crate::commands::indent::tab(&mut self.editor) {
                    self.editor.message(e.message().to_owned());
                }
            }
            Err(said) => self.editor.message(said),
        }
        self.sync_org_outlines();
        self.request_redraw();
    }
}
