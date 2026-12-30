//! Which iPhone or iPad the previews are drawn on (ADR 0360, steps 8b2 and 8b3): the list of those that the
//! newest iOS knows, and the one the person picks.
//!
//! Must not depend on: `simctl` on the UI thread, which a thread asks.
//!
//! - A pick holds for the list that is shown. Another list begins with the plain iPhone again.
//! - The look for the models takes a moment. If the person did something else meanwhile, no prompt opens
//!   under their keys.

use std::sync::Arc;
use std::thread;

use oso_core::complete::Candidate;
use oso_core::minibuffer::PromptId;

use super::super::asks::At;
use super::super::picture::On;
use super::super::{Done, Picked, What};
use super::state_dir;
use crate::app::App;
use crate::app::device::simctl::own_set::Model;
use crate::app::user_event::UserEvent;
use crate::commands::previews::{MODEL_COMMAND, MODELS_LIST};

/// Said beside a model that needs no new simulator.
const MADE: &str = "made";
const NOT_ONE: &str = "Not one of the devices listed";
const MOVED: &str = "No device was picked: in the list, m shows them again";

/// The models, and whether oso has a simulator of each.
type Found = Vec<(Model, bool)>;

#[derive(Default)]
pub(in crate::app::previews) struct Models {
    /// Those that the person picked in this run: a preview's picture names its own by its place here.
    picked: Vec<Model>,
    /// The number of the look that is under way, and where the person was.
    looks: Option<(u64, At)>,
    next: u64,
    /// The prompt that is open, or has just closed, and what it listed.
    offered: Option<(PromptId, Found)>,
}

impl Models {
    pub(in crate::app::previews) fn picked(&self, at: Option<usize>) -> Option<Model> {
        self.picked.get(at?).cloned()
    }

    /// The place of `model` among those that were picked.
    fn pick(&mut self, model: Model) -> usize {
        let at = self.picked.iter().position(|of| *of == model);
        at.unwrap_or_else(|| {
            self.picked.push(model);
            self.picked.len() - 1
        })
    }
}

/// What the look of this number found.
#[derive(Debug)]
pub(in crate::app::previews) struct Listed {
    number: u64,
    found: Result<Found, String>,
}

impl App {
    /// `preview-model`: looks for the models on a thread.
    pub(in crate::app::previews) fn look_for_models(&mut self) {
        let Some(list) = &self.previews.list else {
            return;
        };
        if let Err(why) = self.on_iphone(list) {
            return self.editor.echo(why);
        }
        let Some(at) = self.person_at() else {
            return;
        };
        let models = &mut self.previews.simulator.models;
        let number = models.next;
        models.next += 1;
        let (waker, place) = (self.waker.clone(), Arc::clone(&self.previews.draws.swift));
        let look = move || {
            let found = match state_dir() {
                Some(state) => place.phones.models(&state).map_err(|not| not.to_string()),
                None => Err("oso has no state directory".into()),
            };
            let listed = Listed { number, found };
            let _ = waker.send(UserEvent::Preview(Done(What::Models(listed))));
        };
        match (thread::Builder::new().name("oso-preview-models".into())).spawn(look) {
            Ok(_) => self.previews.simulator.models.looks = Some((number, at)),
            Err(e) => (self.editor).echo(format!("The devices were not looked for: {e}")),
        }
    }

    /// The look ended: opens the prompt over what it found.
    pub(in crate::app::previews) fn models_listed(&mut self, listed: Listed) {
        let looks = &mut self.previews.simulator.models.looks;
        let Some((_, at)) = looks.take_if(|(number, _)| *number == listed.number) else {
            return;
        };
        self.request_redraw();
        let found = match listed.found {
            Ok(found) => found,
            Err(why) => return self.editor.echo(format!("No device to pick: {why}")),
        };
        if self.person_at() != Some(at) {
            return self.editor.echo(MOVED);
        }
        let row = |(model, made): &(Model, bool)| {
            Candidate::new(model.name.as_str(), "", if *made { MADE } else { "" })
        };
        self.editor
            .set_listed(MODELS_LIST, found.iter().map(row).collect());
        if let Some(prompt) = self.open_host_prompt(MODEL_COMMAND) {
            self.previews.simulator.models.offered = Some((prompt, found));
        }
    }

    /// The person picked the model called `name`: the list's previews show as on that iPhone or iPad.
    pub(in crate::app::previews) fn use_model(&mut self, name: &str) {
        // Only of its own prompt, which has closed by now.
        let prompts = self.editor.prompts();
        let closed = |(asked, _): &mut (PromptId, Found)| prompts.iter().all(|p| p.id() != *asked);
        let models = &mut self.previews.simulator.models;
        let Some((_, found)) = models.offered.take_if(closed) else {
            return;
        };
        let Some((model, _)) = found.into_iter().find(|(model, _)| model.name == name) else {
            return self.editor.echo(NOT_ONE);
        };
        let is_ipad = model.is_ipad();
        let at = models.pick(model);
        let Some(list) = &mut self.previews.list else {
            return;
        };
        list.on = On::IPhone;
        list.model = Some(Picked {
            at,
            name: name.to_owned(),
            is_ipad,
        });
        self.draw_as_shown();
    }
}
