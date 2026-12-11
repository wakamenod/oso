//! What an agent reads of its pages (ADR 0206, "The agent", B6a): a page's text, read by the
//! same fixed script in an isolated world as the person's `t` (B4c), and its accessibility tree,
//! Chromium's own (the author's Q2 (a)); each answer read and shaped off the UI thread, kept
//! while the page shows the same address, and given in fenced parts.
//!
//! Must not depend on: CEF's own types; the browser crate writes the requests.
//!
//! - The frame's and the world's answers are read on the UI thread, as `world` reads them;
//!   the script's, at most [`MOST_TEXT_ANSWER`] bytes, and the tree's, at most
//!   [`MOST_TREE_ANSWER`], on a thread of their own.
//! - A reading of a page that loads waits for the load to end, at most [`LOAD_WAIT`], and reads
//!   then (ADR 0276); a load that starts once it reads ends it and drops what was kept of it.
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
use super::super::world::{Answered, Calls, nonce};
use super::{MOST_PART, NO_PAGE, WAIT, fence, tree};
use crate::channel::server::ANSWER_WITHIN;
use crate::channel::{Connection, Reply};

/// The longest a reading waits for its page's load to end before it reads what is there, so
/// that its answer still comes within [`ANSWER_WITHIN`].
const LOAD_WAIT: std::time::Duration = ANSWER_WITHIN.saturating_sub(WAIT);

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

/// Which of the reading's own answers it awaits: the text script's, or the tree's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Script,
    Tree,
}

/// The most bytes of the answer to `step` read.
fn most(step: Step) -> usize {
    match step {
        Step::Script => MOST_TEXT_ANSWER,
        Step::Tree => MOST_TREE_ANSWER,
    }
}

/// A reading on its way.
pub(super) struct Reading {
    /// The calls to the page, and to its world for its text.
    calls: Calls<Step>,
    buffer: BufferId,
    kind: Kind,
    offset: usize,
    /// The word the text script's answer must carry.
    word: String,
    address: String,
    title: String,
    reply: Sender<Reply>,
    /// The page is one the person lent: its fields' values are left out (B6c).
    lent: bool,
    /// Since when it waits for its page's load to end, while it does.
    waits: Option<Instant>,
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
        let Some((id, address, title, lent)) = self.agent_read_page(buffer) else {
            let _ = reply.send(Err(
                "the page has not opened yet: try again once it has".into()
            ));
            return;
        };
        let loading = self.agent_page_is_loading(buffer);
        let kept = (self.browser.agent.read.iter())
            .find(|read| read.buffer == buffer && read.kind == kind && read.address == address);
        if offset > 0
            && !loading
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
            calls: Calls::new(id, None, most),
            buffer,
            kind,
            offset,
            word: nonce(),
            address,
            title,
            reply,
            lent,
            waits: loading.then(Instant::now),
        });
        if loading {
            self.wake_after(LOAD_WAIT);
        } else {
            self.agent_read_now(buffer, kind);
        }
    }

    /// The id, address, title and loan of the page of `buffer`, once it has opened.
    fn agent_read_page(&self, buffer: BufferId) -> Option<(PageId, String, String, bool)> {
        let engine = self.browser.engine.borrow();
        let page = (engine.pages.iter()).find(|page| page.buffer == buffer)?;
        let (address, title) = page.carried();
        Some((
            page.id?,
            address.to_owned(),
            title.to_owned(),
            page.loan.is_some(),
        ))
    }

    /// Sends the first request of the reading of `kind` of the page of `buffer`.
    fn agent_read_now(&mut self, buffer: BufferId, kind: Kind) {
        match kind {
            Kind::Text => self.agent_ask(buffer, None),
            Kind::Tree => self.agent_ask(buffer, Some((Request::AxTree, Step::Tree))),
        }
    }

    /// Readings that waited for their page's load read it now, at the address it shows now:
    /// those of the page of `buffer`, whose load ended, and those that waited [`LOAD_WAIT`] by
    /// `now`.
    pub(super) fn agent_reads_wait_over(&mut self, buffer: Option<BufferId>, now: Instant) {
        let due: Vec<(BufferId, Kind)> = (self.browser.agent.reading.iter_mut())
            .filter(|reading| {
                reading.waits.is_some_and(|since| {
                    Some(reading.buffer) == buffer || now.duration_since(since) >= LOAD_WAIT
                })
            })
            .map(|reading| {
                reading.waits = None;
                (reading.buffer, reading.kind)
            })
            .collect();
        for (buffer, kind) in due {
            if let Some((_, address, title, lent)) = self.agent_read_page(buffer)
                && let Some(reading) =
                    (self.browser.agent.reading.iter_mut()).find(|r| r.buffer == buffer)
            {
                (reading.address, reading.title, reading.lent) = (address, title, lent);
            }
            self.agent_read_now(buffer, kind);
        }
    }

    /// Sends what the reading of the page `buffer` asks next: `request`, awaiting its answer as
    /// `step`, or with none, the main frame, to make the world.
    fn agent_ask(&mut self, buffer: BufferId, ask: Option<(Request<'_>, Step)>) {
        let Some(at) =
            (self.browser.agent.reading.iter()).position(|reading| reading.buffer == buffer)
        else {
            return;
        };
        let engine = self.browser.engine.borrow();
        let cef = engine.cef.as_ref();
        let calls = &mut self.browser.agent.reading[at].calls;
        let sent = match ask {
            None => calls.make_world(cef),
            Some((request, step)) => calls.call(cef, request, step),
        };
        drop(engine);
        if sent {
            self.wake_after(WAIT);
        } else {
            self.agent_read_failed(at);
        }
    }

    /// The answer `id` of `page`, if a reading awaits it; else gives it back.
    pub(in crate::app::browser) fn agent_answered(
        &mut self,
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    ) -> Result<(), Result<Vec<u8>, String>> {
        let found =
            (self.browser.agent.reading.iter()).position(|reading| reading.calls.awaits(page, id));
        let Some(at) = found else {
            return self.agent_act_answered(page, id, answer);
        };
        let engine = self.browser.engine.borrow();
        let calls = &mut self.browser.agent.reading[at].calls;
        let answered = calls.answered(engine.cef.as_ref(), (page, id), answer);
        drop(engine);
        match answered {
            Answered::Not(answer) => return Err(answer),
            Answered::Making => self.wake_after(WAIT),
            Answered::Made(context) => {
                let reading = &self.browser.agent.reading[at];
                let (buffer, word) = (reading.buffer, reading.word.clone());
                let call = Script::PageText { nonce: &word };
                let request = Request::Evaluate { context, call };
                self.agent_ask(buffer, Some((request, Step::Script)));
            }
            Answered::Own(_, bytes) => {
                let reading = self.browser.agent.reading.remove(at);
                read_off_thread(&self.waker, reading, bytes);
            }
            Answered::Failed => self.agent_read_failed(at),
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

    /// Ends the readings whose answer has not come in [`WAIT`], and reads the pages whose load
    /// was waited on [`LOAD_WAIT`].
    pub(super) fn agent_reading_due(&mut self, now: Instant) {
        self.agent_reads_wait_over(None, now);
        let (late, waiting): (Vec<Reading>, Vec<Reading>) =
            std::mem::take(&mut self.browser.agent.reading)
                .into_iter()
                .partition(|reading| reading.calls.deadline(WAIT).is_some_and(|at| at <= now));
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
                .partition(|reading| reading.calls.page() == id && reading.waits.is_none());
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
