//! A plan that waits for the person's approval (ADR 0353, step 6): its block's title, its text as drawn,
//! and what of it was read. A form of its own: no call's path takes it, as an approval says more than an
//! allow does.
//!
//! Must not depend on: the app, the editor or the clock; the caller says the width, whether colours show,
//! what its window shows and the times.

use super::{Asked, Look, Plan};
use crate::sessions::driver::event::ask;
use crate::sessions::native::request::body::others;
use crate::sessions::native::request::{Block, Other};

/// A plan that waits.
#[derive(Clone, Debug)]
pub struct Approving {
    block: Block,
    plan: Plan,
    /// The person asked for it as written, with `RET`.
    written: bool,
}

impl Approving {
    /// `plan`, drawn for a text `width` cells wide, nothing of it read. Not for the UI thread, as its
    /// other fields may be long.
    pub fn new(plan: &ask::Plan, width: usize) -> Self {
        let asked = Asked {
            plan: plan.text.clone(),
            cut: plan.cut,
            others: (!plan.others.is_empty()).then(|| others(&plan.others)),
        };
        let look = Look {
            width,
            written: false,
        };
        Self {
            block: Block::plan(plan.text.lines().count(), Some(Other::Written)),
            plan: Plan::new(asked, look),
            written: false,
        }
    }

    /// Draws it for a text `width` cells wide, as written where the person asked for that or no `colours`
    /// show. Whether its text changed.
    pub fn draw(&mut self, width: usize, colours: bool) -> bool {
        self.block.set_other(match (colours, self.written) {
            (false, _) => None,
            (true, false) => Some(Other::Written),
            (true, true) => Some(Other::Drawn),
        });
        self.plan.draw(Look {
            width,
            written: self.written || !colours,
        })
    }

    /// `RET`: it is drawn as written next, or as a reply again.
    pub fn turn(&mut self) {
        self.written = !self.written;
    }

    /// How many lines the plan has, as its title says.
    pub fn lines(&self) -> usize {
        self.plan.source().lines().count()
    }

    /// Its block, but for its text, which is the plan's.
    pub fn block(&self) -> &Block {
        &self.block
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    pub fn plan_mut(&mut self) -> &mut Plan {
        &mut self.plan
    }
}
