//! What an agent reads of its pages (ADR 0206, "The agent", B6a): a page's text, read by the
//! same fixed script in an isolated world as the person's `t` (B4c), and its accessibility tree,
//! Chromium's own (the author's Q2 (a)); each answer read and shaped off the UI thread, kept
//! while the page shows the same address, and given in fenced parts.
//!
//! Must not depend on: CEF's own types; the browser crate writes the requests.
//!
//! - The frame's and the world's answers are read on the UI thread, at most [`MOST_SMALL`]
//!   bytes; the script's, at most [`MOST_TEXT_ANSWER`], and the tree's, at most
//!   [`MOST_TREE_ANSWER`], on a thread of their own.
//! - A load of the page ends a reading and drops what was kept of it.
//! - The tree of a page the person lent gives no field's value (B6c).

use std::sync::mpsc::Sender;
use std::time::Instant;

use oso_browser::PageId;
use oso_browser::devtools::Request;
use oso_browser::scripts::Call as Script;
use oso_core::buffer::BufferId;
use serde_json::{Value, json};

use super::super::super::{App, UserEvent};
use super::super::Told;
use super::super::text::{Read as TextRead, agent_text};
use super::super::world::{main_frame, nonce};
use super::{MOST_PART, NO_PAGE, WAIT, fence, tree};
use crate::channel::{Connection, Reply};

/// The most bytes of the frame's or the world's answer read, on the UI thread.
const MOST_SMALL: usize = 64 << 10;
/// The most bytes of the text script's answer read.
const MOST_TEXT_ANSWER: usize = 16 << 20;
/// The most bytes of a tree's answer read: read whole as JSON, it takes many times its size.
const MOST_TREE_ANSWER: usize = 8 << 20;

/// What is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Kind {
    Text,
    Tree,
}

/// Which answer a reading awaits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Frame,
    World,
    Script,
    Tree,
}

/// A reading on its way.
pub(super) struct Reading {
    page: PageId,
    buffer: BufferId,
    kind: Kind,
    offset: usize,
    /// The word the text script's answer must carry.
    word: String,
    address: String,
    title: String,
    awaited: Option<(u32, Step, Instant)>,
    reply: Sender<Reply>,
    /// The page is one the person lent: its fields' values are left out (B6c).
    lent: bool,
}

/// What was last read of a page, while it shows `address`.
pub(super) struct Read {
    buffer: BufferId,
    kind: Kind,
    address: String,
    body: Body,
}

/// A page's text, or its tree.
#[derive(Debug)]
enum Body {
    Text(String),
    Tree(tree::Tree),
}

/// What a reading thread made of a page's answer, with the reading's reply.
pub struct Done {
    buffer: BufferId,
    kind: Kind,
    offset: usize,
    address: String,
    title: String,
    reply: Sender<Reply>,
    body: Result<Body, &'static str>,
}

impl std::fmt::Debug for Done {
    /// Its kind only: the rest is a site's.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Done")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl App {
    /// `browser_text` or `browser_tree`: what `connection`'s page `page` says, from `offset`.
    pub(super) fn agent_read(
        &mut self,
        connection: Connection,
        page: u64,
        kind: Kind,
        offset: usize,
        reply: Sender<Reply>,
    ) {
        let Some(buffer) = self.agent_page_of(connection, page) else {
            let _ = reply.send(Err(NO_PAGE.into()));
            return;
        };
        let found = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|page| page.buffer == buffer)
                .and_then(|page| {
                    let (address, title) = page.carried();
                    let lent = page.loan.is_some();
                    Some((page.id?, address.to_owned(), title.to_owned(), lent))
                })
        };
        let Some((id, address, title, lent)) = found else {
            let _ = reply.send(Err(
                "the page has not opened yet: try again once it has".into()
            ));
            return;
        };
        let kept = (self.browser.agent.read.iter())
            .find(|read| read.buffer == buffer && read.kind == kind && read.address == address);
        if offset > 0
            && let Some(read) = kept
        {
            let answer = self.agent_part(buffer, &read.body, offset, (&address, &title));
            let _ = reply.send(Ok(answer));
            return;
        }
        if (self.browser.agent.reading.iter()).any(|reading| reading.buffer == buffer) {
            let _ = reply.send(Err(
                "the page is being read already: try again in a moment".into()
            ));
            return;
        }
        self.browser.agent.reading.push(Reading {
            page: id,
            buffer,
            kind,
            offset,
            word: nonce(),
            address,
            title,
            awaited: None,
            reply,
            lent,
        });
        let (request, step) = match kind {
            Kind::Text => (Request::FrameTree, Step::Frame),
            Kind::Tree => (Request::AxTree, Step::Tree),
        };
        self.agent_ask(buffer, request, step);
    }

    /// Sends `request` to the page `buffer`'s reading reads, awaiting its answer as `step`.
    fn agent_ask(&mut self, buffer: BufferId, request: Request<'_>, step: Step) {
        let Some(at) =
            (self.browser.agent.reading.iter()).position(|reading| reading.buffer == buffer)
        else {
            return;
        };
        let page = self.browser.agent.reading[at].page;
        let sent = {
            let engine = self.browser.engine.borrow();
            (engine.cef.as_ref()).and_then(|cef| cef.devtools(page, request))
        };
        match sent {
            Some(id) => {
                self.browser.agent.reading[at].awaited = Some((id, step, Instant::now()));
                self.wake_after(WAIT);
            }
            None => {
                let reading = self.browser.agent.reading.remove(at);
                let _ = reading.reply.send(Err("the page could not be read".into()));
            }
        }
    }

    /// The answer `id` of `page`, if a reading awaits it; else gives it back.
    pub(in crate::app::browser) fn agent_answered(
        &mut self,
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    ) -> Result<(), Result<Vec<u8>, String>> {
        let found = self.browser.agent.reading.iter().position(|reading| {
            reading.page == page && reading.awaited.is_some_and(|(asked, _, _)| asked == id)
        });
        let Some(at) = found else {
            return self.agent_act_answered(page, id, answer);
        };
        let step = self.browser.agent.reading[at]
            .awaited
            .take()
            .map_or(Step::Frame, |(_, step, _)| step);
        let most = match step {
            Step::Frame | Step::World => MOST_SMALL,
            Step::Script => MOST_TEXT_ANSWER,
            Step::Tree => MOST_TREE_ANSWER,
        };
        let Some(bytes) = answer.ok().filter(|bytes| bytes.len() <= most) else {
            let reading = self.browser.agent.reading.remove(at);
            let _ = reading.reply.send(Err("the page could not be read".into()));
            return Ok(());
        };
        if matches!(step, Step::Script | Step::Tree) {
            let reading = self.browser.agent.reading.remove(at);
            read_off_thread(&self.waker, reading, bytes);
            return Ok(());
        }
        let buffer = self.browser.agent.reading[at].buffer;
        let answer = serde_json::from_slice::<Value>(&bytes).ok();
        match (step, answer) {
            (Step::Frame, Some(answer)) => match main_frame(&answer) {
                Some(frame) => {
                    self.agent_ask(buffer, Request::CreateWorld { frame: &frame }, Step::World)
                }
                None => self.agent_read_failed(at),
            },
            (Step::World, Some(answer)) => {
                match answer.get("executionContextId").and_then(Value::as_i64) {
                    Some(context) => {
                        let word = self.browser.agent.reading[at].word.clone();
                        let call = Script::PageText { nonce: &word };
                        self.agent_ask(buffer, Request::Evaluate { context, call }, Step::Script);
                    }
                    None => self.agent_read_failed(at),
                }
            }
            _ => self.agent_read_failed(at),
        }
        Ok(())
    }

    /// The reading at `at` could not go on.
    fn agent_read_failed(&mut self, at: usize) {
        let reading = self.browser.agent.reading.remove(at);
        let _ = reading.reply.send(Err("the page could not be read".into()));
    }

    /// A reading thread shaped a page's answer: kept while the page shows the same address,
    /// and its first part given.
    pub(in crate::app::browser) fn agent_read_done(&mut self, done: Done) {
        let Done {
            buffer,
            kind,
            offset,
            address,
            title,
            reply,
            body,
        } = done;
        let body = match body {
            Ok(body) => body,
            Err(why) => {
                let _ = reply.send(Err(why.into()));
                return;
            }
        };
        let answer = self.agent_part(buffer, &body, offset, (&address, &title));
        let _ = reply.send(Ok(answer));
        let read = &mut self.browser.agent.read;
        read.retain(|read| !(read.buffer == buffer && read.kind == kind));
        read.push(Read {
            buffer,
            kind,
            address,
            body,
        });
    }

    /// The part of `body`, the page `buffer`'s, from `offset`, at `address` with `title`.
    fn agent_part(
        &self,
        buffer: BufferId,
        body: &Body,
        offset: usize,
        (address, title): (&str, &str),
    ) -> Value {
        let loading = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter()).any(|page| page.buffer == buffer && page.loading.is_some())
        };
        let mut answer = json!({
            "page": buffer.get(),
            "address": fence::line(address),
            "title": fence::line(title),
            "loading": loading,
            "offset": offset,
            "untrusted": fence::UNTRUSTED,
        });
        match body {
            Body::Text(text) => {
                let (part, next) = fence::part(text, offset, MOST_PART);
                answer["text"] = json!(fence::fenced("page text", &fence::word(), part));
                answer["next_offset"] = json!(next);
            }
            Body::Tree(tree) => {
                let (rows, next) = rows_from(&tree.rows, offset);
                answer["tree"] = json!(fence::fenced("page tree", &fence::word(), &rows));
                answer["rows"] = json!(tree.rows.len());
                answer["next_offset"] = json!(next);
            }
        }
        answer
    }

    /// Ends the readings whose answer has not come in [`WAIT`].
    pub(super) fn agent_reading_due(&mut self, now: Instant) {
        let (late, waiting): (Vec<Reading>, Vec<Reading>) =
            std::mem::take(&mut self.browser.agent.reading)
                .into_iter()
                .partition(|reading| {
                    reading
                        .awaited
                        .is_some_and(|(_, _, since)| now.duration_since(since) >= WAIT)
                });
        self.browser.agent.reading = waiting;
        for reading in late {
            let _ = reading.reply.send(Err("the page did not answer".into()));
        }
    }

    /// Ends the readings of agent's pages not in `live`, and drops what was kept of them.
    pub(super) fn agent_reads_gone(&mut self, live: &[BufferId]) {
        let (going, ended): (Vec<Reading>, Vec<Reading>) =
            std::mem::take(&mut self.browser.agent.reading)
                .into_iter()
                .partition(|reading| live.contains(&reading.buffer));
        self.browser.agent.reading = going;
        for reading in ended {
            let _ = reading.reply.send(Err("the page closed".into()));
        }
        (self.browser.agent.read).retain(|read| live.contains(&read.buffer));
        self.agent_acts_gone(live);
    }

    /// The backend id of the DOM node `reference` names in the last tree read of the page of
    /// `buffer`, while it shows `address` (B6b).
    pub(super) fn agent_tree_node(
        &self,
        buffer: BufferId,
        address: &str,
        reference: usize,
    ) -> Result<i64, &'static str> {
        let tree = (self.browser.agent.read.iter())
            .find(|read| {
                read.buffer == buffer && read.kind == Kind::Tree && read.address == address
            })
            .and_then(|read| match &read.body {
                Body::Tree(tree) => Some(tree),
                Body::Text(_) => None,
            })
            .ok_or("read the page's tree first, or again: it loaded since")?;
        (reference.checked_sub(1))
            .and_then(|at| tree.nodes.get(at))
            .copied()
            .ok_or("no node of the page's last tree has that ref")
    }

    /// A load of the agent's page `id`, of `buffer`, started: its readings end, and what was
    /// kept of it goes.
    pub(super) fn agent_page_loads(&mut self, id: PageId, buffer: BufferId) {
        let (ended, going): (Vec<Reading>, Vec<Reading>) =
            std::mem::take(&mut self.browser.agent.reading)
                .into_iter()
                .partition(|reading| reading.page == id);
        self.browser.agent.reading = going;
        for reading in ended {
            let _ = reading.reply.send(Err(
                "the page loaded again while it was read: read it again".into(),
            ));
        }
        self.browser.agent.read.retain(|read| read.buffer != buffer);
        self.agent_acts_load(id, buffer);
    }
}

/// The rows of `rows` from `offset`, one a line, of at most [`MOST_PART`] bytes in all but
/// never none while some are left, and the offset of the next, if there are more.
fn rows_from(rows: &[String], offset: usize) -> (String, Option<usize>) {
    let mut out = String::new();
    for (at, row) in rows.iter().enumerate().skip(offset) {
        if !out.is_empty() && out.len() + row.len() + 1 > MOST_PART {
            return (out, Some(at));
        }
        out.push_str(row);
        out.push('\n');
    }
    (out, None)
}

/// Shapes `bytes`, the answer `reading` awaited, on a thread of its own, which tells the UI
/// thread.
fn read_off_thread(waker: &crate::app::Waker, reading: Reading, bytes: Vec<u8>) {
    let sender = waker.clone();
    let Reading {
        buffer,
        kind,
        offset,
        word,
        address,
        title,
        reply,
        lent,
        ..
    } = reading;
    let spawned = std::thread::Builder::new()
        .name("oso-agent-read".into())
        .spawn(move || {
            let body = match kind {
                Kind::Text => {
                    let read = TextRead {
                        nonce: &word,
                        title: &title,
                        address: &address,
                    };
                    agent_text(&bytes, &read).map(Body::Text)
                }
                Kind::Tree => tree::read(&bytes, lent).map(Body::Tree),
            };
            let done = Done {
                buffer,
                kind,
                offset,
                address,
                title,
                reply,
                body,
            };
            sender.send(UserEvent::Browser(Told::AgentRead(Box::new(done))));
        });
    if let Err(error) = spawned {
        log::warn!("no thread to read an agent's page: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::rows_from;

    #[test]
    fn rows_come_in_parts_of_whole_rows() {
        let rows: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        assert_eq!(rows_from(&rows, 0), ("a\nb\nc\n".into(), None));
        assert_eq!(rows_from(&rows, 2), ("c\n".into(), None));
        assert_eq!(rows_from(&rows, 9), (String::new(), None));
        let long = vec!["x".repeat(super::MOST_PART); 2];
        let (first, next) = rows_from(&long, 0);
        assert_eq!((first.len(), next), (super::MOST_PART + 1, Some(1)));
    }
}
