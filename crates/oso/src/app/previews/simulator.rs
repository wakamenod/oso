//! oso's own simulator for previews, on the UI thread (ADR 0360, step 7): the question before it is
//! deleted, and what came of it. After a crash of oso it is shut down at the next start.
//!
//! Must not depend on: `simctl` or the file system on the UI thread, which `own` touches on a thread.

use std::path::PathBuf;
use std::thread;

use oso_core::minibuffer::PromptId;

use self::own::{Not, Own};
use super::{Done, What};
use crate::app::App;
use crate::app::device::simctl::{Handle, Simctl};
use crate::app::user_event::UserEvent;
use crate::commands::previews::DELETE_SIMULATOR_COMMAND;

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the first iPhone picture makes the simulator (ADR 0360, step 7b)"
    )
)]
mod own;

const QUESTION: &str = "Delete the simulator that oso made for previews, and all that is on it? A \
                        later iPhone preview makes a new one";
const NONE: &str = "oso has made no simulator for previews";

#[derive(Default)]
pub(super) struct Simulator {
    /// The question that is open, or has just closed.
    asked: Option<PromptId>,
    deleting: bool,
}

/// What came of deleting it: whether there was one, or why it is still there.
#[derive(Debug)]
pub(super) struct Deleted(Result<bool, String>);

impl App {
    /// `preview-delete-simulator`.
    pub(super) fn ask_to_delete_simulator(&mut self) {
        if self.previews.simulator.deleting {
            return self.editor.echo("It is being deleted already");
        }
        match self.editor.ask(QUESTION, DELETE_SIMULATOR_COMMAND) {
            Ok(prompt) => self.previews.simulator.asked = Some(prompt),
            Err(e) => self.editor.echo(e.to_string()),
        }
        self.request_redraw();
    }

    /// The question's `y`.
    pub(super) fn delete_simulator(&mut self) {
        // Only of its own question, which has closed by now.
        let prompts = self.editor.prompts();
        let closed = |asked: &mut PromptId| !prompts.iter().any(|prompt| prompt.id() == *asked);
        if self.previews.simulator.asked.take_if(closed).is_none() {
            return self.editor.echo("Nothing asked to delete a simulator");
        }
        let waker = self.waker.clone();
        let delete = move || {
            let deleted = Deleted(delete(state_dir()));
            let _ = waker.send(UserEvent::Preview(Done(What::Deleted(deleted))));
        };
        match (thread::Builder::new().name("oso-preview-simulator".into())).spawn(delete) {
            Ok(_) => {
                self.previews.simulator.deleting = true;
                self.editor.echo("Deleting the simulator…");
            }
            Err(e) => (self.editor).echo(format!("The simulator was not deleted: {e}")),
        }
    }

    pub(super) fn simulator_deleted(&mut self, Deleted(deleted): Deleted) {
        self.previews.simulator.deleting = false;
        self.editor.echo(match deleted {
            Ok(true) => "Deleted the simulator for previews".into(),
            Ok(false) => NONE.into(),
            Err(why) => format!("The simulator was not deleted: {why}"),
        });
        self.request_redraw();
    }
}

/// oso's state directory, never a test's: it must not touch the person's.
fn state_dir() -> Option<PathBuf> {
    (!cfg!(test)).then(oso_platform::privacy::state_dir)?
}

/// Deletes it, if there is one, and says whether there was.
fn delete(state: Option<PathBuf>) -> Result<bool, String> {
    let Some(state) = state else {
        return Ok(false);
    };
    let deleted = Simctl::find().map_err(Not::Failed).and_then(|simctl| {
        match Own::existing(&state, simctl)? {
            Some(own) => own.delete(&Handle::default()),
            None => Ok(false),
        }
    });
    deleted.map_err(|not| not.to_string())
}

/// Shuts it down if an oso that is gone left it on. One that another oso uses stays on.
pub(super) fn shut_down_left() {
    let Some(state) = state_dir() else {
        return;
    };
    let shut = || match Own::existing(&state, Simctl::find().map_err(Not::Failed)?)? {
        Some(own) => own.shut_down(&Handle::default()),
        None => Ok(()),
    };
    match shut() {
        Ok(()) | Err(Not::InUse) => {}
        Err(not) => log::warn!("the simulator for previews may still be on: {not}"),
    }
}
