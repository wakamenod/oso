//! oso's own simulator for previews, on the UI thread (ADR 0360, step 7): the questions before it is made
//! and deleted, and when it is shut down. After a crash of oso that is at the next start.
//!
//! Must not depend on: `simctl` or the file system on the UI thread, which `own` and `phone` touch on a
//! thread.
//!
//! - It is made only as the model the person agreed to. If another iOS is the newest by then, they are asked
//!   again.
//! - If the person did something else since the drawing began, no question opens under their keys: `g` asks.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use oso_core::minibuffer::PromptId;

use self::own::{Not, Own};
use super::asks::At;
use super::picture::On;
use super::{Done, What};
use crate::app::App;
use crate::app::device::simctl::own_set::Model;
use crate::app::device::simctl::{Handle, Simctl};
use crate::app::user_event::UserEvent;
use crate::commands::previews::{DELETE_SIMULATOR_COMMAND, MAKE_SIMULATOR_COMMAND};

pub(super) mod models;
pub(super) mod own;

/// How long it stays on after the last drawing in it.
const STAYS: Duration = Duration::from_secs(10 * 60);

const QUESTION: &str = "Delete every simulator that oso made for previews, and all that is on them? \
                        A later iPhone preview makes a new one";
const NONE: &str = "oso has made no simulator for previews";

#[derive(Default)]
pub(super) struct Simulator {
    /// The question that is open, or has just closed.
    asked: Option<PromptId>,
    pub(super) models: models::Models,
    deleting: bool,
    /// The question before it is made, and what the person agreed to.
    makes: Option<(PromptId, Model)>,
    agreed: Option<Model>,
    /// Where the person was as the last drawing in it began.
    at: Option<At>,
    /// When it was used last, until it is shut down.
    used: Option<Instant>,
}

impl Simulator {
    pub(super) fn agreed(&self) -> Option<Model> {
        self.agreed.clone()
    }
}

/// What came of deleting it: whether there was one, or why it is still there.
#[derive(Debug)]
pub(super) struct Deleted(Result<bool, String>);

impl App {
    /// A drawing on the iPhone needs one as `model`, which is not there yet.
    pub(super) fn ask_to_make_simulator(&mut self, model: Model) {
        let at = self.person_at();
        if at.is_none() || at != self.previews.simulator.at {
            let said = "Not drawn yet: in the list, g asks for a simulator";
            return self.editor.echo(said);
        }
        match self
            .editor
            .ask(own::question(&model), MAKE_SIMULATOR_COMMAND)
        {
            Ok(prompt) => self.previews.simulator.makes = Some((prompt, model)),
            Err(e) => self.editor.echo(e.to_string()),
        }
    }

    /// That question's `y`: draws again, which makes it.
    pub(super) fn make_simulator(&mut self) {
        let prompts = self.editor.prompts();
        let closed = |(asked, _): &mut (PromptId, Model)| prompts.iter().all(|p| p.id() != *asked);
        if let Some((_, model)) = self.previews.simulator.makes.take_if(closed) {
            self.previews.simulator.agreed = Some(model);
            self.previews.draws.wanted = Some(Instant::now());
        }
    }

    /// A drawing `on` it began or ended.
    pub(super) fn simulator_used(&mut self, on: On) {
        if on == On::IPhone {
            if self.previews.draws.running.is_some() {
                self.previews.simulator.at = self.person_at();
            }
            self.previews.simulator.used = Some(Instant::now());
        }
    }

    /// When it is shut down: [`STAYS`] after the last drawing in it, or as soon as no window shows a preview.
    pub(super) fn simulator_ends(&self) -> Option<Instant> {
        let draws = &self.previews.draws;
        let used = (self.previews.simulator.used).filter(|_| draws.running.is_none())?;
        Some(draws.hidden.map_or(used + STAYS, |_| used))
    }

    /// Shuts it down, on a thread, if that is due.
    pub(super) fn simulator_due(&mut self, now: Instant) {
        if self.simulator_ends().is_none_or(|at| at > now) {
            return;
        }
        self.previews.simulator.used = None;
        let place = Arc::clone(&self.previews.draws.swift);
        let shut = move || {
            if let Err(e) = place.phones.shut_down() {
                log::warn!("the simulator for previews may still be on: {e:?}");
            }
        };
        if let Err(e) = (thread::Builder::new().name("oso-preview-simulator".into())).spawn(shut) {
            log::warn!("the simulator for previews stays on: {e}");
        }
    }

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
        let running = self.previews.draws.running.as_ref();
        if running.is_some_and(|running| running.drawn_as.on == On::IPhone) {
            self.stop_drawing();
        }
        // A later one is asked about again.
        self.previews.simulator.agreed = None;
        let (waker, place) = (self.waker.clone(), Arc::clone(&self.previews.draws.swift));
        let delete = move || {
            let deleted = state_dir().map_or(Ok(false), |state| place.phones.delete(&state));
            let deleted = Deleted(deleted.map_err(|not| not.to_string()));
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
            Ok(true) => "Deleted oso's simulators for previews".into(),
            Ok(false) => NONE.into(),
            Err(why) => format!("Not all of oso's simulators are deleted: {why}"),
        });
        self.request_redraw();
    }
}

/// oso's state directory, never a test's: it must not touch the person's.
fn state_dir() -> Option<PathBuf> {
    (!cfg!(test)).then(oso_platform::privacy::state_dir)?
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
