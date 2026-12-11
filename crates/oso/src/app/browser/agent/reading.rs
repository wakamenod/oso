//! What an agent reads of its pages (ADR 0206, "The agent", B6a): a page's text, read by the
//! same fixed script in an isolated world as the person's `t` (B4c), and its accessibility tree,
//! Chromium's own (the author's Q2 (a)), given as the whole tree, the elements one acts on or the
//! outline (`views`, ADR 0276); each answer read and shaped off the UI thread, kept while the
//! page shows the same address, and given in fenced parts of at most the bytes asked.
//!
//! Must not depend on: CEF's own types; the browser crate writes the requests.
//!
//! - The frame's and the world's answers are read on the UI thread, as `world` reads them;
//!   the script's, at most [`MOST_TEXT_ANSWER`] bytes, and the tree's, at most
//!   [`MOST_TREE_ANSWER`], on a thread of their own.
//! - A reading of a page that loads waits for the load to end, at most [`LOAD_WAIT`], and reads
//!   then (ADR 0276); a load that starts once it reads ends it and drops what was kept of it.
//! - The tree of a page the person lent gives no field's value (B6c).
//! - A read inside another call's reply (`browser_open`, an act) adds its fields to the call's;
//!   one that cannot be made says why in `unread`, as the call itself was done, and ends by
//!   [`READ_BY`] from the call's start, within the channel's wait.
//! - A node's ref lasts for the document (`documents`): each read of a tree numbers on from the
//!   refs the reads of the same document gave.

use std::sync::mpsc::Sender;
use std::time::Instant;

use oso_browser::PageId;
use oso_browser::devtools::Request;
use oso_browser::scripts::Call as Script;
use oso_core::buffer::BufferId;
use serde_json::{Value, json};

use crate::channel::protocol::browser::{Ask, View};

use super::super::super::{App, UserEvent};
use super::super::Told;
use super::super::text::{Read as TextRead, agent_text};
use super::super::world::{Answered, Calls, nonce};
use super::views::Refs;
use super::{NO_PAGE, WAIT, fence, tree};
use crate::channel::server::ANSWER_WITHIN;
use crate::channel::{Connection, Reply};

/// The longest a reading waits for its page's load to end before it reads what is there, so
/// that its answer still comes within [`ANSWER_WITHIN`].
const LOAD_WAIT: std::time::Duration = ANSWER_WITHIN.saturating_sub(WAIT);

/// By when after its call came a read inside the call's reply ends: within the channel's wait,
/// which ends a second later.
const READ_BY: std::time::Duration =
    ANSWER_WITHIN.saturating_add(std::time::Duration::from_secs(1));

/// The least time a read inside a call is given, however late it starts.
const LEAST_READ: std::time::Duration = std::time::Duration::from_secs(1);

/// The read a reply that brought a new document carries when its call asked none (ADR 0276, Q7).
pub(super) const OUTLINE: Ask = Ask {
    view: View::Outline,
    limit: 2 << 10,
};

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

impl Kind {
    /// What is read for `view`: its text, or its tree, which gives every other view.
    fn of(view: View) -> Self {
        match view {
            View::Text => Self::Text,
            View::Tree | View::Elements | View::Outline => Self::Tree,
        }
    }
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
    ask: Ask,
    offset: usize,
    /// The fields of the call whose reply it goes in, if it is inside one, and by when it ends.
    inside: Option<(Value, Instant)>,
    /// The number of the document it reads, and its refs so far, once it reads.
    document: u64,
    refs: Refs,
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
    ask: Ask,
    offset: usize,
    inside: Option<(Value, Instant)>,
    document: u64,
    address: String,
    title: String,
    reply: Sender<Reply>,
    body: Result<Body, &'static str>,
}

impl std::fmt::Debug for Done {
    /// Its kind only: the rest is a site's.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Done")
            .field("ask", &self.ask)
            .finish_non_exhaustive()
    }
}

impl App {
    /// `browser_read`: what `connection`'s page `page` says, as `ask` asks, from `offset`.
    pub(super) fn agent_read(
        &mut self,
        connection: Connection,
        page: u64,
        (ask, offset): (Ask, usize),
        reply: Sender<Reply>,
    ) {
        let Some(buffer) = self.agent_page_of(connection, page) else {
            let _ = reply.send(Err(NO_PAGE.into()));
            return;
        };
        self.agent_read_start(buffer, (ask, offset), None, reply);
    }

    /// The read `ask` of the page of `buffer`, inside the reply of a call that came at `since`
    /// and gave `fields`.
    pub(super) fn agent_read_into(
        &mut self,
        buffer: BufferId,
        ask: Ask,
        (fields, since): (Value, Instant),
        reply: Sender<Reply>,
    ) {
        let by = (since + READ_BY).max(Instant::now() + LEAST_READ);
        self.wake_after(by.saturating_duration_since(Instant::now()));
        self.agent_read_start(buffer, (ask, 0), Some((fields, by)), reply);
    }

    /// Reads the page of `buffer` as `ask` asks, from `offset`, for `reply`, inside a call's
    /// reply if `inside` gives its fields.
    fn agent_read_start(
        &mut self,
        buffer: BufferId,
        (ask, offset): (Ask, usize),
        inside: Option<(Value, Instant)>,
        reply: Sender<Reply>,
    ) {
        let kind = Kind::of(ask.view);
        let Some((id, address, title, lent)) = self.agent_read_page(buffer) else {
            return unread(
                reply,
                inside,
                "the page has not opened yet: try again once it has",
            );
        };
        let loading = self.agent_page_is_loading(buffer);
        let kept = (self.browser.agent.read.iter())
            .find(|read| read.buffer == buffer && read.kind == kind && read.address == address);
        if offset > 0
            && !loading
            && let Some(read) = kept
        {
            let answer = self.agent_part(buffer, &read.body, (ask, offset), (&address, &title));
            let _ = reply.send(Ok(answer));
            return;
        }
        if (self.browser.agent.reading.iter()).any(|reading| reading.buffer == buffer) {
            return unread(
                reply,
                inside,
                "the page is being read already: try again in a moment",
            );
        }
        self.browser.agent.reading.push(Reading {
            calls: Calls::new(id, None, most),
            buffer,
            ask,
            offset,
            inside,
            document: 0,
            refs: Refs::default(),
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
            self.agent_read_now(buffer);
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

    /// Sends the first request of the reading of the page of `buffer`; a tree's reading takes
    /// the refs its document has.
    fn agent_read_now(&mut self, buffer: BufferId) {
        let Some(at) =
            (self.browser.agent.reading.iter()).position(|reading| reading.buffer == buffer)
        else {
            return;
        };
        if Kind::of(self.browser.agent.reading[at].ask.view) == Kind::Text {
            return self.agent_ask(buffer, None);
        }
        let address = self.browser.agent.reading[at].address.clone();
        let (number, refs) = self.agent_document(buffer, address);
        let reading = &mut self.browser.agent.reading[at];
        (reading.document, reading.refs) = (number, refs);
        self.agent_ask(buffer, Some((Request::AxTree, Step::Tree)));
    }

    /// Readings that waited for their page's load read it now, at the address it shows now:
    /// those of the page of `buffer`, whose load ended, and those that waited [`LOAD_WAIT`] by
    /// `now`.
    pub(super) fn agent_reads_wait_over(&mut self, buffer: Option<BufferId>, now: Instant) {
        let due: Vec<BufferId> = (self.browser.agent.reading.iter_mut())
            .filter(|reading| {
                reading.waits.is_some_and(|since| {
                    Some(reading.buffer) == buffer || now.duration_since(since) >= LOAD_WAIT
                })
            })
            .map(|reading| {
                reading.waits = None;
                reading.buffer
            })
            .collect();
        for buffer in due {
            if let Some((_, address, title, lent)) = self.agent_read_page(buffer)
                && let Some(reading) =
                    (self.browser.agent.reading.iter_mut()).find(|r| r.buffer == buffer)
            {
                (reading.address, reading.title, reading.lent) = (address, title, lent);
            }
            self.agent_read_now(buffer);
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
        unread(reading.reply, reading.inside, "the page could not be read");
    }

    /// A reading thread shaped a page's answer: kept while the page shows the same address,
    /// its refs kept for its document if it has not loaded since, and its first part given.
    pub(in crate::app::browser) fn agent_read_done(&mut self, done: Done) {
        let Done {
            buffer,
            ask,
            offset,
            inside,
            document,
            address,
            title,
            reply,
            body,
        } = done;
        let mut body = match body {
            Ok(body) => body,
            Err(why) => return unread(reply, inside, why),
        };
        let mut answer = self.agent_part(buffer, &body, (ask, offset), (&address, &title));
        if let Some((mut fields, _)) = inside {
            if let (Value::Object(fields), Value::Object(read)) = (&mut fields, answer) {
                fields.extend(read);
            }
            answer = fields;
        }
        let _ = reply.send(Ok(answer));
        if let Body::Tree(tree) = &mut body {
            self.agent_document_read(document, &address, std::mem::take(&mut tree.refs));
        }
        let kind = Kind::of(ask.view);
        let read = &mut self.browser.agent.read;
        read.retain(|read| !(read.buffer == buffer && read.kind == kind));
        read.push(Read {
            buffer,
            kind,
            address,
            body,
        });
    }

    /// The part of `body`, the page `buffer`'s, as `ask` asks from `offset`, at `address` with
    /// `title`.
    fn agent_part(
        &self,
        buffer: BufferId,
        body: &Body,
        (ask, offset): (Ask, usize),
        (address, title): (&str, &str),
    ) -> Value {
        let mut answer = json!({
            "page": buffer.get(),
            "address": fence::line(address),
            "title": fence::line(title),
            "loading": self.agent_page_is_loading(buffer),
            "view": ask.view.name(),
            "offset": offset,
            "untrusted": fence::UNTRUSTED,
        });
        let field = ask.view.name();
        let word = fence::word();
        let (part, next) = match (body, ask.view) {
            (Body::Text(text), _) => {
                let (part, next) = fence::part(text, offset, ask.limit);
                (fence::fenced("page text", &word, part), next)
            }
            (Body::Tree(tree), view) => {
                let (what, rows) = match view {
                    View::Elements => ("page elements", &tree.elements),
                    View::Outline => ("page outline", &tree.outline),
                    View::Tree | View::Text => ("page tree", &tree.rows),
                };
                let (part, next) = rows_from(rows, offset, ask.limit);
                answer["rows"] = json!(rows.len());
                (fence::fenced(what, &word, &part), next)
            }
        };
        answer[field] = json!(part);
        answer["next_offset"] = json!(next);
        answer
    }

    /// Ends the readings whose answer has not come in [`WAIT`], and reads the pages whose load
    /// was waited on [`LOAD_WAIT`].
    pub(super) fn agent_reading_due(&mut self, now: Instant) {
        let (over, going): (Vec<Reading>, Vec<Reading>) =
            std::mem::take(&mut self.browser.agent.reading)
                .into_iter()
                .partition(|reading| reading.inside.as_ref().is_some_and(|(_, by)| *by <= now));
        self.browser.agent.reading = going;
        for reading in over {
            let why = match reading.waits {
                Some(_) => "the page still loads: read it with browser_read once it has",
                None => "the page did not answer in time: read it with browser_read",
            };
            unread(reading.reply, reading.inside, why);
        }
        self.agent_reads_wait_over(None, now);
        let (late, waiting): (Vec<Reading>, Vec<Reading>) =
            std::mem::take(&mut self.browser.agent.reading)
                .into_iter()
                .partition(|reading| reading.calls.deadline(WAIT).is_some_and(|at| at <= now));
        self.browser.agent.reading = waiting;
        for reading in late {
            unread(reading.reply, reading.inside, "the page did not answer");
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
            unread(reading.reply, reading.inside, "the page closed");
        }
        (self.browser.agent.read).retain(|read| live.contains(&read.buffer));
        (self.browser.agent.documents).retain(|document| live.contains(&document.buffer()));
        self.agent_acts_gone(live);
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
            let why = "the page loaded again while it was read: read it again";
            unread(reading.reply, reading.inside, why);
        }
        self.browser.agent.read.retain(|read| read.buffer != buffer);
        self.agent_document_loads(buffer);
        self.agent_acts_load(id, buffer);
    }
}

/// Tells `reply` why a read could not be made: as the read's error, or, inside a call's reply,
/// beside the call's own fields as `unread`.
fn unread(reply: Sender<Reply>, inside: Option<(Value, Instant)>, why: &str) {
    let answer = match inside {
        Some((mut fields, _)) => {
            fields["unread"] = json!(why);
            Ok(fields)
        }
        None => Err(why.into()),
    };
    let _ = reply.send(answer);
}

/// The rows of `rows` from `offset`, one a line, of at most `limit` bytes in all but never none
/// while some are left, and the offset of the next, if there are more.
fn rows_from(rows: &[String], offset: usize, limit: usize) -> (String, Option<usize>) {
    let mut out = String::new();
    for (at, row) in rows.iter().enumerate().skip(offset) {
        if !out.is_empty() && out.len() + row.len() + 1 > limit {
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
        ask,
        offset,
        inside,
        document,
        refs,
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
            let body = match Kind::of(ask.view) {
                Kind::Text => {
                    let read = TextRead {
                        nonce: &word,
                        title: &title,
                        address: &address,
                    };
                    agent_text(&bytes, &read).map(Body::Text)
                }
                Kind::Tree => tree::read(&bytes, lent, refs).map(Body::Tree),
            };
            let done = Done {
                buffer,
                ask,
                offset,
                inside,
                document,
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
        assert_eq!(rows_from(&rows, 0, 8), ("a\nb\nc\n".into(), None));
        assert_eq!(rows_from(&rows, 0, 4), ("a\nb\n".into(), Some(2)));
        assert_eq!(rows_from(&rows, 2, 8), ("c\n".into(), None));
        assert_eq!(rows_from(&rows, 9, 8), (String::new(), None));
        let long = vec!["x".repeat(100); 2];
        let (first, next) = rows_from(&long, 0, 50);
        assert_eq!((first.len(), next), (101, Some(1)));
    }
}
