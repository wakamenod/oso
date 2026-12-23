//! The hosts of a page's frames, listed before the person is asked to lend it (ADR 0206, B6c, as
//! amended), so that the question names those the agent would act in: the frames that show, by the
//! page's own elements, then Chromium's lists of its frames.
//!
//! Must not depend on: CEF's own types; the browser crate writes the requests.
//!
//! - What the page says of its frames only orders the hosts Chromium lists.
//! - A list that fails, or takes longer than [`super::WAIT`], names no more: the question is
//!   asked with what is known, and only what it names is lent.

use std::time::Instant;

use oso_browser::PageId;
use oso_browser::devtools::Request;
use oso_browser::scripts::Call as Script;
use oso_core::buffer::BufferId;
use serde_json::Value;

use super::super::super::App;
use super::super::world::{Answered, Calls, carries, nonce, value};
use super::WAIT;
use super::frames::{MOST_FRAMES, hosts_of, targets};
use super::lending::{Lending, Stage, lent_site};
use crate::channel::Connection;

/// What the listing awaits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Shown,
    Tree,
    Targets,
}

/// The most bytes of the answer to `step` read, on the UI thread.
fn most(step: Step) -> usize {
    match step {
        Step::Shown | Step::Tree => 64 << 10,
        Step::Targets => 256 << 10,
    }
}

/// A listing of a page's frames on its way, for the lending to `connection`, called `name`.
pub(super) struct Listing {
    connection: Connection,
    name: String,
    calls: Calls<Step>,
    word: String,
    /// The hosts of the frames that show, the largest first.
    shown: Vec<String>,
    tree: Option<Value>,
}

impl App {
    /// Lists the frames of `buffer`'s page, then asks whether to lend it, at `site`, to
    /// `connection`, `name`.
    pub(super) fn ask_to_lend(
        &mut self,
        buffer: BufferId,
        site: String,
        connection: Connection,
        name: String,
    ) {
        let engine = self.browser.engine.borrow();
        let id = (engine.pages.iter())
            .find(|page| page.buffer == buffer)
            .and_then(|page| page.id);
        let calls = id.and_then(|id| {
            let mut calls = Calls::new(id, None, most);
            calls.make_world(engine.cef.as_ref()).then_some(calls)
        });
        drop(engine);
        let Some(calls) = calls else {
            return self.ask_to_lend_with(buffer, site, (connection, name), Vec::new());
        };
        self.browser.agent.lending = Some(Lending {
            buffer,
            site,
            stage: Stage::Listing(Listing {
                connection,
                name,
                calls,
                word: nonce(),
                shown: Vec::new(),
                tree: None,
            }),
        });
        self.wake_after(WAIT);
    }

    /// The answer `id` of `page`, if the lending's listing awaits it; else gives it back.
    pub(super) fn lend_frames_answered(
        &mut self,
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    ) -> Result<(), Result<Vec<u8>, String>> {
        let engine = self.browser.engine.borrow();
        let cef = engine.cef.as_ref();
        let Some(Lending {
            site,
            stage: Stage::Listing(listing),
            ..
        }) = &mut self.browser.agent.lending
        else {
            return Err(answer);
        };
        let mut hosts = Vec::new();
        let sent = match listing.calls.answered(cef, (page, id), answer) {
            Answered::Not(answer) => return Err(answer),
            Answered::Making => true,
            Answered::Made(context) => {
                let call = Script::AgentFrames {
                    nonce: &listing.word,
                };
                let request = Request::Evaluate { context, call };
                listing.calls.call(cef, request, Step::Shown)
            }
            Answered::Own(step, bytes) => {
                let read = serde_json::from_slice::<Value>(&bytes).ok();
                match step {
                    Step::Shown => {
                        listing.shown = read
                            .map(|read| shown(&read, &listing.word))
                            .unwrap_or_default();
                        listing.calls.call(cef, Request::FrameTree, Step::Tree)
                    }
                    Step::Tree => {
                        listing.tree = read;
                        listing
                            .calls
                            .call(cef, Request::FrameTargets, Step::Targets)
                    }
                    Step::Targets => {
                        if let (Some(tree), Some(list)) = (&listing.tree, read) {
                            hosts = hosts_of(tree, &targets(&list), site, &listing.shown);
                        }
                        false
                    }
                }
            }
            Answered::Failed => false,
        };
        drop(engine);
        if !sent {
            self.lend_listed(hosts);
        }
        Ok(())
    }

    /// The lending whose frames were listed asks, naming `hosts`.
    fn lend_listed(&mut self, hosts: Vec<String>) {
        match self.browser.agent.lending.take() {
            Some(Lending {
                buffer,
                site,
                stage: Stage::Listing(listing),
            }) => {
                let to = (listing.connection, listing.name);
                self.ask_to_lend_with(buffer, site, to, hosts);
                self.request_redraw();
            }
            other => self.browser.agent.lending = other,
        }
    }

    /// A listing that is late by `now` names no frame.
    pub(super) fn lend_frames_due(&mut self, now: Instant) {
        let late = match &self.browser.agent.lending {
            Some(Lending {
                stage: Stage::Listing(listing),
                ..
            }) => (listing.calls.deadline(WAIT)).is_none_or(|at| at <= now),
            _ => false,
        };
        if late {
            self.lend_listed(Vec::new());
        }
    }
}

/// The hosts of the frames that show, as the script's `answer` says them, carrying `word`.
fn shown(answer: &Value, word: &str) -> Vec<String> {
    (value(answer).filter(|said| carries(said, word)))
        .and_then(|said| said.get("frames")?.as_array())
        .into_iter()
        .flatten()
        .take(MOST_FRAMES)
        .filter_map(|address| lent_site(address.as_str()?))
        .collect()
}
