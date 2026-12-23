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
//! - The tree of a page of the person's, lent (B6c) or read unlent (ADR 0293), gives no field's
//!   value.
//! - A read inside another call's reply (`browser_open`, an act) adds its fields to the call's;
//!   one that cannot be made says why in `unread`, as the call itself was done, and ends by
//!   [`READ_BY`] from the call's start, within the channel's wait.
//! - The page's frames an agent may read are read after its own document (`framed`).
//! - A node's ref lasts for the document (`documents`): each read of a tree numbers on from the
//!   refs the reads of the same document gave.

use std::sync::mpsc::Sender;
use std::time::Instant;

use oso_browser::PageId;
use oso_browser::devtools::Request;
use oso_browser::scripts::Call as Script;
use oso_core::buffer::BufferId;
use serde_json::{Value, json};

use crate::channel::protocol::browser::{Ask, View, What};

use super::super::super::App;
use super::super::world::{Answered, Calls, nonce};
use super::framed::{Frames, Stage};
use super::shaping::{Body, Done, Kind, Shaping, name_of, part, shape_off_thread, unread};
use super::views::Refs;
use super::{NO_PAGE, WAIT, fence};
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
    what: What::View(View::Outline),
    limit: 2 << 10,
};

/// The most bytes of the list of a page's frames read, on the UI thread.
const MOST_FRAMES_ANSWER: usize = 64 << 10;
/// The most bytes of the list of the browser's frames of other processes, every page's.
const MOST_TARGETS_ANSWER: usize = 256 << 10;
/// The most bytes of the text script's answer read.
const MOST_TEXT_ANSWER: usize = 16 << 20;
/// The most bytes of a tree's answer read: read whole as JSON, it takes many times its size.
const MOST_TREE_ANSWER: usize = 8 << 20;

/// Which of the reading's own answers it awaits: the page's frames, the text script's, or the
/// tree's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// The page's frames, or a frame's, and those of other processes (`framed`).
    Frames,
    Targets,
    /// A session in a frame.
    Attach,
    Script,
    Tree,
}

/// The most bytes of the answer to `step` read.
fn most(step: Step) -> usize {
    match step {
        Step::Frames | Step::Attach => MOST_FRAMES_ANSWER,
        Step::Targets => MOST_TARGETS_ANSWER,
        Step::Script => MOST_TEXT_ANSWER,
        Step::Tree => MOST_TREE_ANSWER,
    }
}

/// The request for the tree of the page's own document.
const TREE: Request<'static> = Request::AxTree { frame: None };

/// A reading on its way.
pub(super) struct Reading {
    /// The calls to the page, and to its world for its text.
    pub(super) calls: Calls<Step>,
    pub(super) buffer: BufferId,
    pub(super) ask: Ask,
    offset: usize,
    /// The fields of the call whose reply it goes in, if it is inside one, and by when it ends.
    pub(super) inside: Option<(Value, Instant)>,
    /// The number of the document it reads, and its refs so far, once it reads.
    document: u64,
    refs: Refs,
    /// The word the text script's answer must carry.
    word: String,
    pub(super) address: String,
    title: String,
    pub(super) reply: Sender<Reply>,
    /// The page is the person's, lent (B6c) or read unlent (ADR 0293): its fields' values are
    /// left out.
    pub(super) lent: bool,
    /// Since when it waits for its page's load to end, while it does.
    waits: Option<Instant>,
    /// The page's own text script's answer and tree, kept while the rest is read.
    text: Option<Vec<u8>>,
    tree: Option<Vec<u8>>,
    /// The page's frames, read after its own document.
    pub(super) frames: Frames,
    /// The agent that reads it, if it holds the page: it is its own, or lent to it.
    pub(super) held: Option<Connection>,
}

/// What was last read of a page, while it shows `address`.
pub(super) struct Read {
    buffer: BufferId,
    kind: Kind,
    /// The agent that read it, if it held the page: another's read gives none of it.
    held: Option<Connection>,
    address: String,
    body: Body,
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
        let Some(buffer) = self.agent_readable_of(connection, page) else {
            let _ = reply.send(Err(NO_PAGE.into()));
            return;
        };
        self.agent_read_unlent(connection, buffer, "browser_read");
        let held = self.agent_page_of(connection, page).map(|_| connection);
        self.agent_read_start((buffer, held), (ask, offset), None, reply);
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
        // Only the agent that holds a page opens it or acts on it.
        let held = self.agent_holder(buffer);
        self.agent_read_start((buffer, held), (ask, 0), Some((fields, by)), reply);
    }

    /// Reads the page of `buffer` as `ask` asks, from `offset`, for `reply`, inside a call's
    /// reply if `inside` gives its fields; `held` if the agent that reads it holds it.
    fn agent_read_start(
        &mut self,
        (buffer, held): (BufferId, Option<Connection>),
        (ask, offset): (Ask, usize),
        inside: Option<(Value, Instant)>,
        reply: Sender<Reply>,
    ) {
        let kind = Kind::of(&ask.what);
        let Some((id, address, title, lent)) = self.agent_read_page(buffer) else {
            return unread(
                reply,
                inside,
                "the page has not opened yet: try again once it has",
            );
        };
        let loading = self.agent_page_is_loading(buffer);
        let kept = (self.browser.agent.read.iter())
            .find(|read| (read.buffer, read.kind, read.held) == (buffer, kind, held))
            .filter(|read| read.address == address);
        // What `find` and `section` give is kept for none: a later part reads again.
        if offset > 0
            && !loading
            && matches!(ask.what, What::View(_))
            && let Some(read) = kept
        {
            let answer = self.agent_part(buffer, &read.body, (&ask, offset), (&address, &title));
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
            text: None,
            tree: None,
            frames: Frames::default(),
            held,
        });
        if loading {
            self.wake_after(LOAD_WAIT);
        } else {
            self.agent_read_now(buffer);
        }
    }

    /// The id, address, title, and whether it is the person's, lent or not, of the page of
    /// `buffer`, once it has opened: the tree of a person's page gives no field's value.
    fn agent_read_page(&self, buffer: BufferId) -> Option<(PageId, String, String, bool)> {
        let engine = self.browser.engine.borrow();
        let page = (engine.pages.iter()).find(|page| page.buffer == buffer)?;
        let (address, title) = page.carried();
        Some((
            page.id?,
            address.to_owned(),
            title.to_owned(),
            page.agent.is_none(),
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
        let kind = Kind::of(&self.browser.agent.reading[at].ask.what);
        if kind != Kind::Text {
            let address = self.browser.agent.reading[at].address.clone();
            let (number, refs) = self.agent_document(buffer, address);
            let reading = &mut self.browser.agent.reading[at];
            (reading.document, reading.refs) = (number, refs);
        }
        let held = self.browser.agent.reading[at].held;
        let hosts = self.agent_frame_hosts(buffer, held.is_some());
        self.agent_frames_ask(buffer, hosts);
    }

    /// The page's frames are listed: its own document is read.
    pub(super) fn agent_document_ask(&mut self, buffer: BufferId) {
        let Some(reading) =
            (self.browser.agent.reading.iter_mut()).find(|reading| reading.buffer == buffer)
        else {
            return;
        };
        reading.frames.stage = Stage::Page;
        match Kind::of(&reading.ask.what) {
            // The text first, in a world, then, for `find`, the tree.
            Kind::Text | Kind::Both => self.agent_ask(buffer, None),
            Kind::Tree => self.agent_ask(buffer, Some((TREE, Step::Tree))),
        }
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
    pub(super) fn agent_ask(&mut self, buffer: BufferId, ask: Option<(Request<'_>, Step)>) {
        let Some(at) =
            (self.browser.agent.reading.iter()).position(|reading| reading.buffer == buffer)
        else {
            return;
        };
        let engine = self.browser.engine.borrow();
        let cef = engine.cef.as_ref();
        let reading = &mut self.browser.agent.reading[at];
        let session = reading.frames.session();
        let sent = match ask {
            None => reading.calls.make_world(cef),
            Some((request, step)) => {
                (reading.calls).call_via(cef, session.as_deref(), request, step)
            }
        };
        drop(engine);
        if sent {
            self.wake_after(WAIT);
        } else {
            self.agent_read_unanswered(buffer);
        }
    }

    /// What the reading of the page of `buffer` asked last got no answer it could read: a frame
    /// is left out, and so is the list of frames; the page's own document ends the reading.
    pub(super) fn agent_read_unanswered(&mut self, buffer: BufferId) {
        let Some(at) =
            (self.browser.agent.reading.iter()).position(|reading| reading.buffer == buffer)
        else {
            return;
        };
        match self.browser.agent.reading[at].frames.stage {
            Stage::Listing => self.agent_document_ask(buffer),
            Stage::Page => self.agent_read_failed(at),
            Stage::Opening | Stage::Frame | Stage::Checking => self.agent_frame_failed(buffer),
        }
    }

    /// All that the reading of the page of `buffer` reads came: shaped on a thread of its own.
    pub(super) fn agent_read_shape(&mut self, buffer: BufferId) {
        let Some(at) =
            (self.browser.agent.reading.iter()).position(|reading| reading.buffer == buffer)
        else {
            return;
        };
        let mut reading = self.browser.agent.reading.remove(at);
        let (text, tree) = (reading.text.take(), reading.tree.take());
        shape_off_thread(&self.waker, reading.into_shaping(), text, tree);
    }

    /// The answer `id` of `page`, if a reading awaits it; else gives it back.
    pub(in crate::app::browser) fn agent_answered(
        &mut self,
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    ) -> Result<(), Result<Vec<u8>, String>> {
        let answer = match self.lend_frames_answered(page, id, answer) {
            Ok(()) => return Ok(()),
            Err(answer) => answer,
        };
        self.agent_session_came(page, id, &answer);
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
            Answered::Own(step, bytes) => {
                let reading = &mut self.browser.agent.reading[at];
                let buffer = reading.buffer;
                let frame = reading.frames.current();
                match (step, frame) {
                    (Step::Frames | Step::Targets | Step::Attach, _) => {
                        self.agent_frames_answered(buffer, step, &bytes);
                        return Ok(());
                    }
                    (Step::Script, Some(frame)) => frame.text = Some(bytes),
                    (Step::Script, None) => reading.text = Some(bytes),
                    (Step::Tree, Some(frame)) => frame.tree = Some(bytes),
                    (Step::Tree, None) => reading.tree = Some(bytes),
                }
                if step == Step::Script && Kind::of(&reading.ask.what) == Kind::Both {
                    let id = (reading.frames.current()).map(|held| held.frame.id.clone());
                    let request = Request::AxTree {
                        frame: id.as_deref(),
                    };
                    self.agent_ask(buffer, Some((request, Step::Tree)));
                } else {
                    self.agent_document_read_on(buffer);
                }
            }
            Answered::Failed => {
                let buffer = self.browser.agent.reading[at].buffer;
                self.agent_read_unanswered(buffer);
            }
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
            held,
            body,
        } = done;
        let mut body = match body {
            Ok(body) => body,
            Err(why) => return unread(reply, inside, why),
        };
        let mut answer = self.agent_part(buffer, &body, (&ask, offset), (&address, &title));
        if let Some((mut fields, _)) = inside {
            if let (Value::Object(fields), Value::Object(read)) = (&mut fields, answer) {
                fields.extend(read);
            }
            answer = fields;
        }
        let _ = reply.send(Ok(answer));
        if let Some(refs) = body.take_refs() {
            self.agent_document_read(document, &address, refs);
        }
        // What `find` and `section` gave is for this call only.
        if matches!(body, Body::Found(..)) {
            return;
        }
        let kind = Kind::of(&ask.what);
        let read = &mut self.browser.agent.read;
        read.retain(|read| (read.buffer, read.kind, read.held) != (buffer, kind, held));
        read.push(Read {
            buffer,
            kind,
            held,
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
        (ask, offset): (&Ask, usize),
        (address, title): (&str, &str),
    ) -> Value {
        let (part, rows, next) = part(body, ask, offset);
        let mut answer = json!({
            "page": buffer.get(),
            "address": fence::line(address),
            "title": fence::line(title),
            "loading": self.agent_page_is_loading(buffer),
            "view": name_of(ask),
            "offset": offset,
            "untrusted": fence::UNTRUSTED,
            "next_offset": next,
        });
        answer[name_of(ask)] = json!(part);
        if let Some(rows) = rows {
            answer["rows"] = json!(rows);
        }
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
        // A frame that does not answer is left out, and what was read is given.
        let mut frames = Vec::new();
        for reading in &mut self.browser.agent.reading {
            if reading.frames.past_page() && reading.calls.give_up(now, WAIT).is_some() {
                frames.push(reading.buffer);
            }
        }
        for buffer in frames {
            self.agent_read_unanswered(buffer);
        }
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

impl Reading {
    /// What its thread is handed.
    fn into_shaping(self) -> Shaping {
        Shaping {
            buffer: self.buffer,
            ask: self.ask,
            offset: self.offset,
            inside: self.inside,
            document: self.document,
            refs: self.refs,
            word: self.word,
            address: self.address,
            title: self.title,
            reply: self.reply,
            lent: self.lent,
            held: self.held,
            frames: self.frames.taken(),
        }
    }
}
