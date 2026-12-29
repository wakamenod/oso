//! What the person is asked by one request, and what it shows in the conversation.
//!
//! Must not depend on: threads, processes, the editor or the UI, as the queue above it.

use super::Ask;
use crate::sessions::native::plan::Approving;
use crate::sessions::native::render::Rendered;
use crate::sessions::native::request::questions::Asking;
use crate::sessions::native::request::reading::{Reading, View};
use crate::sessions::native::request::{Block, Request};

/// What the person is asked: one form for one request. What answers one never answers another, so each
/// place that tells them apart names all three.
#[derive(Debug)]
pub enum Form {
    /// A call, by its block in the conversation and its line.
    Request(Box<Request>),
    /// A call's questions, by the block of all of them, its line, and the float they are answered
    /// in (ADR 0310).
    Questions(Box<Asking>),
    /// A plan, by its block in the conversation and its line (ADR 0353).
    Plan(Box<Approving>),
}

/// What a request shows in the conversation, whatever it asks: to draw it and to say what of it was
/// read, and never to answer by.
#[derive(Debug, Clone, Copy)]
pub struct InBlock<'a> {
    pub block: &'a Block,
    /// Its text under its title.
    pub body: &'a Rendered,
    pub reading: &'a Reading,
}

impl Request {
    fn in_block(&self) -> InBlock<'_> {
        InBlock {
            block: &self.block,
            body: self.block.body(),
            reading: &self.reading,
        }
    }
}

impl Form {
    fn in_block(&self) -> InBlock<'_> {
        match self {
            Self::Request(request) => request.in_block(),
            Self::Questions(asking) => asking.request().in_block(),
            Self::Plan(plan) => InBlock {
                block: plan.block(),
                body: plan.plan().text(),
                reading: plan.plan().reading(),
            },
        }
    }
}

impl Ask {
    /// What it shows in the conversation, once its call was found.
    pub fn in_block(&self) -> Option<InBlock<'_>> {
        self.asked.as_ref().map(Form::in_block)
    }

    /// As [`Reading::look`], at what it shows.
    pub fn look(&mut self, view: &View, presented: bool) -> bool {
        match &mut self.asked {
            Some(Form::Request(request)) => request.reading.look(view, presented),
            Some(Form::Questions(asking)) => asking.request_mut().reading.look(view, presented),
            Some(Form::Plan(plan)) => plan.plan_mut().look(view, presented),
            None => false,
        }
    }

    /// The call it asks to allow, if it asks that: never questions or a plan.
    pub fn to_allow(&self) -> Option<&Request> {
        match self.asked.as_ref()? {
            Form::Request(request) => Some(request),
            Form::Questions(_) | Form::Plan(_) => None,
        }
    }

    /// The plan it asks to approve, if it asks that.
    pub fn plan(&self) -> Option<&Approving> {
        match self.asked.as_ref()? {
            Form::Plan(plan) => Some(plan),
            Form::Request(_) | Form::Questions(_) => None,
        }
    }

    pub fn plan_mut(&mut self) -> Option<&mut Approving> {
        match self.asked.as_mut()? {
            Form::Plan(plan) => Some(plan),
            Form::Request(_) | Form::Questions(_) => None,
        }
    }

    /// Its questions, if it asks some in the conversation.
    pub fn asking(&self) -> Option<&Asking> {
        match self.asked.as_ref()? {
            Form::Questions(asking) => Some(asking),
            Form::Request(_) | Form::Plan(_) => None,
        }
    }

    pub fn asking_mut(&mut self) -> Option<&mut Asking> {
        match self.asked.as_mut()? {
            Form::Questions(asking) => Some(asking),
            Form::Request(_) | Form::Plan(_) => None,
        }
    }
}
