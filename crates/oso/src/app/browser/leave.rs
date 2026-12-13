//! Leaving a page's field (ADR 0313, "Where the keys go"): `ESC` the page left unhandled in a
//! field, or `C-g` there with nothing of oso's to cancel, takes the focus from the element that
//! has it, through `oso_browser::scripts`' leave script in an isolated world of the main frame,
//! so that the page's keys are oso's again. Only for the page that has the keyboard, and one
//! leaving at a time: a second asked meanwhile is dropped, as the first does the same.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types; the browser crate writes the
//! requests, and this reads only that an answer came.

use std::time::{Duration, Instant};

use oso_browser::PageId;
use oso_browser::devtools::Request;
use oso_browser::scripts::Call;
use oso_core::buffer::BufferId;

use super::super::App;
use super::world::{Answered, Calls, MOST_UNAWAITED};

/// The longest an answer is waited for: the script does one thing.
const WAIT: Duration = Duration::from_secs(1);

/// What a call of the script was: there is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Leave,
}

impl App {
    /// `page` left `ESC` unhandled in a field: it leaves the field, if it has the keyboard.
    pub(super) fn page_escaped(&mut self, page: PageId) {
        if self.browser.engine.borrow().focus == Some(page) && self.page_has_keyboard() {
            self.leave_field(page);
        }
    }

    /// `C-g` asked to leave the field of `buffer`'s page, which has the keyboard.
    pub(super) fn leave_field_of(&mut self, buffer: BufferId) {
        let page = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|page| page.buffer == buffer && !page.gone && !page.closing)
                .and_then(|page| page.id)
                .filter(|id| engine.focus == Some(*id))
        };
        if let Some(page) = page
            && self.page_has_keyboard()
        {
            self.leave_field(page);
        }
    }

    /// Asks `page` for its main frame, to call the leave script in a world of oso's.
    fn leave_field(&mut self, page: PageId) {
        if self.browser.leaving.is_some() {
            return;
        }
        let mut calls = Calls::new(page, None, |_| MOST_UNAWAITED);
        let sent = calls.make_world(self.browser.engine.borrow().cef.as_ref());
        if sent {
            self.browser.leaving = Some(calls);
        }
    }

    /// The answer `id` of `page`, if the leaving awaits it; else gives it back.
    pub(super) fn leave_answered(
        &mut self,
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    ) -> Result<(), Result<Vec<u8>, String>> {
        let Some(calls) = &mut self.browser.leaving else {
            return Err(answer);
        };
        let engine = self.browser.engine.borrow();
        let answered = calls.answered(engine.cef.as_ref(), (page, id), answer);
        let going = match &answered {
            Answered::Not(_) => true,
            Answered::Making => true,
            Answered::Made(context) => {
                let request = Request::Evaluate {
                    context: *context,
                    call: Call::LeaveField,
                };
                calls.call(engine.cef.as_ref(), request, Step::Leave)
            }
            Answered::Own(Step::Leave, _) | Answered::Failed => false,
        };
        drop(engine);
        if let Answered::Not(answer) = answered {
            return Err(answer);
        }
        if !going {
            // Where the keys go is looked at again after this event, as after any.
            self.browser.leaving = None;
        }
        Ok(())
    }

    /// A load of `page` started: a leaving of its field ends, as its document goes.
    pub(super) fn leave_page_loads(&mut self, page: PageId) {
        if (self.browser.leaving.as_ref()).is_some_and(|calls| calls.page() == page) {
            self.browser.leaving = None;
        }
    }

    /// Gives up a leaving whose answer is late.
    pub(super) fn leave_due(&mut self) {
        if self.leave_deadline().is_some_and(|at| at <= Instant::now()) {
            self.browser.leaving = None;
        }
    }

    /// When [`App::leave_due`] has something to do.
    pub(super) fn leave_deadline(&self) -> Option<Instant> {
        self.browser.leaving.as_ref()?.deadline(WAIT)
    }
}
