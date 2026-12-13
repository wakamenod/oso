//! `browser_open` once it may open (ADR 0206, "The agent", B6a): the address loaded in a new
//! agent's page or in one of its own, and the reply once the load ends, with a read of the page
//! the call asked for, else its outline (ADR 0276, step 2).
//!
//! Must not depend on: CEF's own types; the browser crate loads the address.
//!
//! - The reply waits for the load to end, at most [`ANSWER_WITHIN`]; a page that still loads
//!   then is answered without a read, as the read would wait for the load too.
//! - A later `browser_open` of the same page answers the earlier one, refused.

use std::sync::mpsc::Sender;
use std::time::Instant;

use oso_browser::PageId;
use oso_core::buffer::BufferId;

use super::super::super::App;
use super::reading::OUTLINE;
use super::{LENT_OPEN, MOST_PAGES};
use crate::channel::protocol::browser::Ask;
use crate::channel::server::ANSWER_WITHIN;
use crate::channel::{Connection, Reply};

/// A `browser_open` that waits for its page to load.
pub(super) struct Opening {
    buffer: BufferId,
    reply: Sender<Reply>,
    since: Instant,
    /// Its load has started.
    started: bool,
    /// The read its reply carries, if it asked for one.
    read: Option<Ask>,
}

impl App {
    /// `browser_open` of `address`, checked, once the browser has started or the person let it,
    /// with the read `read` asks for.
    pub(super) fn agent_open_now(
        &mut self,
        connection: Connection,
        (address, page, read): (String, Option<u64>, Option<Ask>),
        reply: Sender<Reply>,
    ) {
        let buffer = match page {
            Some(page) if self.agent_lent_of(connection, page) => {
                let _ = reply.send(Err(LENT_OPEN.into()));
                return;
            }
            Some(page) => match self.agent_page_of(connection, page) {
                Some(buffer) => {
                    self.agent_load(buffer, &address);
                    buffer
                }
                None => {
                    let _ = reply.send(Err(self.agent_unheld(connection, page).into()));
                    return;
                }
            },
            None if self.agent_page_count() >= MOST_PAGES => {
                let _ = reply.send(Err(format!(
                    "agents have {MOST_PAGES} pages open, the most at once: close one with browser_close"
                )));
                return;
            }
            None => {
                let buffer = self.open_page_buffer(address.clone(), false);
                if let Some(page) = self.browser.engine.borrow_mut().pages.last_mut() {
                    page.agent = Some(connection);
                    // No side's: its session's space lists it (ADR 0253).
                    page.owners.clear();
                }
                buffer
            }
        };
        self.browser
            .agent
            .refused
            .retain(|(page, _, _)| *page != buffer);
        self.agent_logged(buffer, "browser_open", &address);
        // An earlier open of the same page is answered by this one's load.
        if let Some(at) = (self.browser.agent.opening.iter()).position(|open| open.buffer == buffer)
        {
            let earlier = self.browser.agent.opening.remove(at);
            let _ = earlier
                .reply
                .send(Err("another browser_open of this page came".into()));
        }
        self.browser.agent.opening.push(Opening {
            buffer,
            reply,
            since: Instant::now(),
            started: false,
            read,
        });
        self.wake_after(ANSWER_WITHIN);
        self.sync_pages();
    }

    /// Loads `address` in the agent's page of `buffer`, or aims it there if it has no browser.
    fn agent_load(&mut self, buffer: BufferId, address: &str) {
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        let Some(page) = (engine.pages.iter_mut()).find(|page| page.buffer == buffer) else {
            return;
        };
        match (page.id, &engine.cef) {
            (Some(id), Some(cef)) => cef.load(id, address),
            _ => page.aim(address.to_owned()),
        }
    }

    /// Answers the opens that waited [`ANSWER_WITHIN`] by `now`: their pages still load.
    pub(super) fn agent_opening_due(&mut self, now: Instant) {
        let late: Vec<BufferId> = (self.browser.agent.opening.iter())
            .filter(|open| now.duration_since(open.since) >= ANSWER_WITHIN)
            .map(|open| open.buffer)
            .collect();
        for buffer in late {
            let loading = self.agent_page_is_loading(buffer);
            let fields = self.agent_fields_of(buffer);
            let Some(open) = self.agent_open_taken(buffer) else {
                continue;
            };
            match fields {
                // A load CEF told no start of, as one asked while another ran, has ended.
                Ok(fields) if !loading => {
                    let ask = open.read.unwrap_or(OUTLINE);
                    self.agent_read_into(buffer, ask, (fields, open.since), open.reply);
                }
                Ok(mut fields) => {
                    fields["unread"] =
                        "the page still loads: read it with browser_read once it has".into();
                    let _ = open.reply.send(Ok(fields));
                }
                Err(why) => {
                    let _ = open.reply.send(Err(why));
                }
            }
        }
    }

    /// Answers the open that waits for `buffer`'s page, if one does.
    pub(super) fn agent_open_answered(&mut self, buffer: BufferId, answer: Reply) {
        if let Some(open) = self.agent_open_taken(buffer) {
            let _ = open.reply.send(answer);
        }
    }

    /// Ends the opens of agent's pages not in `live`.
    pub(super) fn agent_opens_gone(&mut self, live: &[BufferId]) {
        let (kept, gone): (Vec<Opening>, Vec<Opening>) =
            std::mem::take(&mut self.browser.agent.opening)
                .into_iter()
                .partition(|open| live.contains(&open.buffer));
        self.browser.agent.opening = kept;
        for open in gone {
            let _ = open.reply.send(Err("the page closed".into()));
        }
    }

    /// The open that waits for `buffer`'s page, taken from those waiting, if one does.
    fn agent_open_taken(&mut self, buffer: BufferId) -> Option<Opening> {
        let opening = &mut self.browser.agent.opening;
        let at = opening.iter().position(|open| open.buffer == buffer)?;
        Some(opening.remove(at))
    }

    /// CEF said `id` started or stopped loading: an open of an agent's page is answered once its
    /// load ends, with its read, and a reading of it ends when another starts.
    pub(in crate::app::browser) fn agent_page_loading(&mut self, id: PageId, loading: bool) {
        let buffer = (self.agent_buffer(id))
            .or_else(|| self.lent_buffer(id))
            .or_else(|| self.readable_buffer(id));
        let Some(buffer) = buffer else {
            return;
        };
        if loading {
            self.agent_page_loads(id, buffer);
            for open in &mut self.browser.agent.opening {
                if open.buffer == buffer {
                    open.started = true;
                }
            }
            return;
        }
        self.agent_acts_loaded(buffer);
        self.agent_reads_wait_over(Some(buffer), Instant::now());
        let started =
            (self.browser.agent.opening.iter()).any(|open| open.buffer == buffer && open.started);
        if !started {
            return;
        }
        let fields = self.agent_fields_of(buffer);
        self.agent_logged(buffer, "loaded", "");
        let Some(open) = self.agent_open_taken(buffer) else {
            return;
        };
        match fields {
            // A new document: its outline unless the call asked another read.
            Ok(fields) => {
                let ask = open.read.unwrap_or(OUTLINE);
                self.agent_read_into(buffer, ask, (fields, open.since), open.reply);
            }
            Err(why) => {
                let _ = open.reply.send(Err(why));
            }
        }
    }
}
