//! The agent's pages (ADR 0206, "The agent", B6a): pages an agent opens through the channel,
//! each a page buffer of its own, marked `agent` in its modeline, in a request context of its
//! own that holds none of the person's cookies, history or extensions; and what the agent reads
//! of them, their text and their accessibility tree.
//!
//! Must not depend on: how a frame is drawn; CEF's own types, which oso's browser crate keeps.
//!
//! - An agent opens only what `[browser] agent_sites` lists (`oso_browser::agent_site`), or a
//!   host the person let agents open when one asked (`start`, `remembered`), at most
//!   [`MOST_PAGES`] pages at once; CEF checks every frame's load again. Its pages are never
//!   carried over a restart, never in the history, and close when its connection goes.
//! - An agent's page shows in no window unless the person shows it: it opens in a hidden view,
//!   and goes on drawing there, never discarded (the author's Q1 (a)).
//! - Its connection sees only its own pages, by their buffers' ids.
//! - What a page gives, its title, its address, its text and its tree, is a site's text: read
//!   off the UI thread, cleaned and fenced (`fence`), and given in parts of at most
//!   [`MOST_PART`] bytes.
//! - Every act is a row in `*Browser log*`, with the page and the address without its query or
//!   fragment, which may hold a token.
//! - The person may lend a page of their own to an agent (`lending`, B6c), which it then reads
//!   and acts on as its own, but opens nothing in and never closes.

mod acting;
mod fence;
mod lending;
mod logging;
mod reading;
mod remembered;
mod show;
mod start;
mod tree;

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use oso_browser::PageId;
use oso_core::buffer::BufferId;
use serde_json::{Value, json};

use super::super::App;
use super::{Phase, points};
use crate::channel::protocol::browser::Call;
use crate::channel::server::ANSWER_WITHIN;
use crate::channel::{Connection, Reply};

pub(super) use lending::Loan;
pub(super) use reading::Done;
pub(in crate::app) use remembered::is_remembered_file;

/// The most agent's pages open at once (the author's Q7 (a)).
pub(super) const MOST_PAGES: usize = 4;

/// The most bytes of text, or of a tree's rows, one reply gives.
const MOST_PART: usize = 64 << 10;

/// The size an agent's page is made at, in pixels, when no window's text gives one.
const SIZE: [u32; 4] = [0, 0, 1280, 800];

/// The most refusals kept for each page, the newest last.
const MOST_REFUSED: usize = 8;

/// The agent's part of the browser.
#[derive(Default)]
pub(super) struct AgentWork {
    /// `browser_open`s whose reply waits for the page to load.
    opening: Vec<Opening>,
    /// Text and trees being read.
    reading: Vec<reading::Reading>,
    /// The text and the tree last read of each page, while it shows the same address.
    read: Vec<reading::Read>,
    /// What each page was refused since it last loaded, the newest last.
    refused: Vec<(BufferId, String)>,
    /// The sites CEF was last told the agent's pages may load.
    sites: Option<Vec<String>>,
    /// Each connection's owner number of its context, and the last given.
    owners: Vec<(Connection, u64)>,
    next_owner: u64,
    /// The `browser_open` that waits for the person to start the browser.
    start: Option<start::Question>,
    /// Acts on their way, and each page's world they are done in (B6b).
    acting: Vec<acting::Acting>,
    worlds: Vec<(BufferId, i64)>,
    /// The loan the person is asked about, and the lent pages under guard until when (B6c).
    lending: Option<lending::Lending>,
    guarded: Vec<(PageId, Instant)>,
    /// The hosts the person let agents open, those CEF was last told, and those the person
    /// refused each connection.
    remembered: remembered::Remembered,
    hosts: Option<Vec<String>>,
    refused_hosts: Vec<(Connection, String)>,
    /// The hosts the person let agents show them, and when any connection last showed one
    /// unasked.
    shown: remembered::Remembered,
    shown_unasked: Option<Instant>,
}

impl AgentWork {
    /// The agent's part, with the hosts the person let agents open, or show them, read from
    /// `directory`.
    pub(super) fn new(directory: Option<std::path::PathBuf>) -> Self {
        Self {
            remembered: remembered::Remembered::start(directory.clone(), &remembered::AGENT_SITES),
            shown: remembered::Remembered::start(directory, &remembered::SHOW_SITES),
            ..Self::default()
        }
    }

    /// Both lists' files and parts, which the agent channel never saves by any name (ADR 0206).
    pub(super) fn remembered_files(&self) -> Vec<std::path::PathBuf> {
        [self.remembered.files(), self.shown.files()].concat()
    }
}

/// A `browser_open` that waits for its page to load.
struct Opening {
    buffer: BufferId,
    reply: Sender<Reply>,
    since: Instant,
    /// Its load has started.
    started: bool,
}

impl App {
    /// A browser method of `connection`'s.
    pub(in crate::app) fn browser_for_agent(
        &mut self,
        connection: Connection,
        call: Call,
        reply: Sender<Reply>,
    ) {
        let answer = match call {
            Call::Open { address, page } => {
                return self.agent_open_page(connection, address, page, reply);
            }
            Call::Show { address } => return self.agent_show(connection, address, reply),
            Call::Pages => Ok(self.agent_pages_listed(connection)),
            Call::Text { page, offset } => {
                return self.agent_read(connection, page, reading::Kind::Text, offset, reply);
            }
            Call::Tree { page, offset } => {
                return self.agent_read(connection, page, reading::Kind::Tree, offset, reply);
            }
            Call::Close { page } => self.agent_close_page(connection, page),
            Call::Click { page, reference } => {
                let act = (acting::Act::Click(0), Some(reference));
                return self.agent_act(connection, page, act, reply);
            }
            Call::Type {
                page,
                reference,
                text,
                enter,
            } => {
                let act = acting::Act::Type {
                    node: 0,
                    text,
                    enter,
                };
                return self.agent_act(connection, page, (act, Some(reference)), reply);
            }
            Call::Scroll {
                page,
                reference,
                down,
            } => {
                let act = (acting::Act::ScrollPage { down }, reference);
                return self.agent_act(connection, page, act, reply);
            }
            Call::Screenshot { page } => {
                return self.agent_act(connection, page, (acting::Act::Shot, None), reply);
            }
        };
        let _ = reply.send(answer);
    }

    /// `browser_open`: `address` in a new page of `connection`'s, or in its page `page`.
    fn agent_open_page(
        &mut self,
        connection: Connection,
        address: String,
        page: Option<u64>,
        reply: Sender<Reply>,
    ) {
        let host = match self.agent_address_judged(connection, &address, page) {
            Ok(host) => host,
            Err(why) => {
                // Only its host, as ASCII: the rest is the agent's own text.
                let host = super::names::host_of(&address).unwrap_or_else(|| "an address".into());
                self.editor.browser_log(&format!(
                    "{}  browser_open refused  {host}",
                    self.agent_log_time()
                ));
                let _ = reply.send(Err(why));
                return;
            }
        };
        // An agent never starts CEF on its own, which starts processes, loads the person's
        // extensions and writes their profile, nor opens a site off the list: the person is
        // asked first (the author's choices).
        if host.is_some() || matches!(self.browser.engine.borrow().phase, Phase::Off) {
            return self.ask_to_start_for_agent(start::Asked {
                connection,
                address,
                reply,
                wants: start::Wants::Open { page, host },
            });
        }
        self.agent_open_now(connection, address, page, reply);
    }

    /// `browser_open` of `address`, checked, once the browser has started or the person let it.
    fn agent_open_now(
        &mut self,
        connection: Connection,
        address: String,
        page: Option<u64>,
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
                    let _ = reply.send(Err(NO_PAGE.into()));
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
                }
                buffer
            }
        };
        self.browser
            .agent
            .refused
            .retain(|(page, _)| *page != buffer);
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

    /// `browser_pages`: `connection`'s pages, and the sites it may open.
    fn agent_pages_listed(&self, connection: Connection) -> Value {
        let engine = self.browser.engine.borrow();
        let pages: Vec<Value> = (engine.pages.iter())
            .filter(|page| lending::holds(page, connection))
            .map(|page| self.agent_page_fields(page))
            .collect();
        json!({
            "pages": pages,
            "most": MOST_PAGES,
            "sites": self.configuration.agent_sites(),
            "hosts": self.browser.agent.remembered.hosts(),
            "untrusted": fence::UNTRUSTED,
        })
    }

    /// What an agent is told of `page`: its id, its address and title, cleaned, whether it
    /// loads, and what it was refused since it last loaded.
    fn agent_page_fields(&self, page: &super::pages::Page) -> Value {
        let (address, title) = page.carried();
        let refused: Vec<String> = (self.browser.agent.refused.iter())
            .filter(|(buffer, _)| *buffer == page.buffer)
            .map(|(_, what)| what.clone())
            .collect();
        json!({
            "page": page.buffer.get(),
            "address": fence::line(address),
            "title": fence::line(title),
            "loading": page.loading.is_some() || page.id.is_none(),
            "refused": refused,
            "lent": page.loan.is_some(),
        })
    }

    /// `browser_close`: kills the buffer of `connection`'s page `page`, which closes it.
    fn agent_close_page(&mut self, connection: Connection, page: u64) -> Reply {
        let buffer = self.agent_page_of(connection, page).ok_or(NO_PAGE)?;
        // A page the person lent stays theirs: only its loan ends (the author's Q4 (a)).
        if self.agent_lent_of(connection, page) {
            self.end_loan(buffer, "the agent gave it back");
            return Ok(json!({ "closed": false, "loan_ended": true }));
        }
        self.agent_logged(buffer, "browser_close", "");
        self.editor.kill_buffer(buffer);
        self.sync_pages();
        Ok(json!({ "closed": true }))
    }

    /// The buffer of `connection`'s page `page`, if it has one by that id.
    fn agent_page_of(&self, connection: Connection, page: u64) -> Option<BufferId> {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .find(|open| open.buffer.get() == page && lending::holds(open, connection))
            .map(|open| open.buffer)
    }

    /// Whether `connection`'s page `page` is one the person lent it.
    fn agent_lent_of(&self, connection: Connection, page: u64) -> bool {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter()).any(|open| {
            open.buffer.get() == page && open.loan.is_some() && lending::holds(open, connection)
        })
    }

    /// The agents' pages and the pages lent to them, while open.
    fn agent_live_pages(&self) -> Vec<BufferId> {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .filter(|page| (page.agent.is_some() || page.loan.is_some()) && !page.gone)
            .map(|page| page.buffer)
            .collect()
    }

    /// How many agents' pages are open, or opening.
    fn agent_page_count(&self) -> usize {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .filter(|page| page.agent.is_some() && !page.gone)
            .count()
    }

    /// `connection` went, or every connection with `None`: its pages close, and what waited on
    /// them is dropped.
    pub(in crate::app) fn agent_pages_gone(&mut self, connection: Option<Connection>) {
        self.start_question_gone(connection);
        self.loans_gone(connection);
        let buffers: Vec<BufferId> = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .filter(|page| {
                    page.agent
                        .is_some_and(|owner| connection.is_none_or(|gone| gone == owner))
                })
                .map(|page| page.buffer)
                .collect()
        };
        for buffer in buffers {
            self.agent_logged(buffer, "closed as its agent left", "");
            self.editor.kill_buffer(buffer);
        }
        self.sync_pages();
    }

    /// After each event: opens the browsers of agents' pages that wait, in hidden views; ends
    /// the waits that are past their time; and lets go of the agent's context once no agent's
    /// page is left, so that the next starts in a new one.
    pub(super) fn open_agent_browsers(&mut self) {
        self.ask_to_start_browser();
        self.sync_agent_sites();
        self.open_agent_views();
        self.loans_due();
        self.agent_due();
        let live = self.agent_live_pages();
        // A connection whose pages are all gone, even closing ones, lets go of its context.
        let holding: Vec<Connection> = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .filter_map(|page| page.agent)
                .collect()
        };
        let gone: Vec<(Connection, u64)> = (self.browser.agent.owners.iter())
            .filter(|(connection, _)| !holding.contains(connection))
            .copied()
            .collect();
        if !gone.is_empty() {
            let engine = self.browser.engine.borrow();
            for (_, owner) in &gone {
                if let Some(cef) = &engine.cef {
                    cef.forget_agent_context(*owner);
                }
            }
        }
        (self.browser.agent.owners).retain(|owned| !gone.contains(owned));
        self.forget_gone_agent_pages(&live);
    }

    /// The owner number of `connection`'s context, given the first time (B6a): each connection
    /// has a context of its own, sharing nothing with another's.
    fn agent_owner(&mut self, connection: Connection) -> u64 {
        if let Some((_, owner)) =
            (self.browser.agent.owners.iter()).find(|(held, _)| *held == connection)
        {
            return *owner;
        }
        self.browser.agent.next_owner += 1;
        let owner = self.browser.agent.next_owner;
        self.browser.agent.owners.push((connection, owner));
        owner
    }

    /// Lets go of what waited on, or was read of, agent's pages that are not in `live`.
    fn forget_gone_agent_pages(&mut self, live: &[BufferId]) {
        let work = &mut self.browser.agent;
        work.refused.retain(|(buffer, _)| live.contains(buffer));
        let (kept, gone): (Vec<Opening>, Vec<Opening>) = std::mem::take(&mut work.opening)
            .into_iter()
            .partition(|open| live.contains(&open.buffer));
        work.opening = kept;
        for open in gone {
            let _ = open.reply.send(Err("the page closed".into()));
        }
        self.agent_reads_gone(live);
    }

    /// Opens the browser of each agent's page that has none, once CEF runs and is ready.
    fn open_agent_views(&mut self) {
        let Some(view) = &self.view else {
            return;
        };
        let frame = self
            .page_frame(self.editor.window().id())
            .filter(|[_, _, width, height]| *width > 0 && *height > 0)
            .unwrap_or(SIZE);
        let scale = view.window.scale_factor();
        let waiting: Vec<Connection> = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .filter(|page| page.id.is_none() && !page.gone && !page.closing)
                .filter_map(|page| page.agent)
                .collect()
        };
        let owners: Vec<(Connection, u64)> = (waiting.into_iter())
            .map(|connection| (connection, self.agent_owner(connection)))
            .collect();
        let Some(view) = &self.view else {
            return;
        };
        let mut failed = Vec::new();
        {
            let mut engine = self.browser.engine.borrow_mut();
            let engine = &mut *engine;
            let (Some(cef), true, Phase::Running) = (&engine.cef, engine.ready, &engine.phase)
            else {
                return;
            };
            for page in &mut engine.pages {
                if page.id.is_some() || page.gone || page.closing {
                    continue;
                }
                let Some(owner) = (owners.iter())
                    .find(|(connection, _)| Some(*connection) == page.agent)
                    .map(|(_, owner)| *owner)
                else {
                    continue;
                };
                // Its agent's context is made for its first page that waits, and none opens
                // until CEF says it is ready (`Event::AgentReady`).
                if !cef.agent_ready(owner) {
                    continue;
                }
                let child = view.window.add_child_view();
                let [x, y, width, height] = frame;
                child.set_frame(x, y, width, height);
                child.set_hidden(true);
                let opened = cef.open_agent(
                    owner,
                    child.view_ptr(),
                    points(width, scale),
                    points(height, scale),
                    page.address(),
                );
                match opened {
                    Some(id) => {
                        child.set_frame(x, y, width, height);
                        page.id = Some(id);
                        page.view = Some(child);
                    }
                    None => failed.push(page.buffer),
                }
            }
            if !failed.is_empty() || engine.pages.iter().any(|page| page.agent.is_some()) {
                engine.nudge();
            }
        }
        for buffer in failed {
            self.agent_open_answered(buffer, Err("the browser made no page".into()));
            self.editor.kill_buffer(buffer);
        }
    }

    /// Ends the waits past their time: an open says its page still loads, a reading that its
    /// page did not answer.
    fn agent_due(&mut self) {
        let now = Instant::now();
        let late: Vec<BufferId> = (self.browser.agent.opening.iter())
            .filter(|open| now.duration_since(open.since) >= ANSWER_WITHIN)
            .map(|open| open.buffer)
            .collect();
        for buffer in late {
            let fields = self.agent_fields_of(buffer);
            self.agent_open_answered(buffer, fields);
        }
        self.agent_reading_due(now);
        self.agent_acting_due(now);
    }

    /// The fields of the agent's page of `buffer`, as an open's answer gives them.
    fn agent_fields_of(&self, buffer: BufferId) -> Reply {
        let engine = self.browser.engine.borrow();
        let page = (engine.pages.iter()).find(|page| page.buffer == buffer && !page.gone);
        let mut fields = page
            .map(|page| self.agent_page_fields(page))
            .ok_or(NO_PAGE)?;
        fields["untrusted"] = json!(fence::UNTRUSTED);
        Ok(fields)
    }

    /// Answers the open that waits for `buffer`'s page, if one does.
    fn agent_open_answered(&mut self, buffer: BufferId, answer: Reply) {
        let opening = &mut self.browser.agent.opening;
        if let Some(at) = opening.iter().position(|open| open.buffer == buffer) {
            let _ = opening.remove(at).reply.send(answer);
        }
    }

    /// The buffer of the agent's page `id`, if it is one; not one lent to an agent.
    fn agent_buffer(&self, id: PageId) -> Option<BufferId> {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .find(|page| page.id == Some(id) && page.agent.is_some())
            .map(|page| page.buffer)
    }

    /// CEF said `id` started or stopped loading: an open of an agent's page is answered once its
    /// load ends, and a reading of it ends when another starts.
    pub(super) fn agent_page_loading(&mut self, id: PageId, loading: bool) {
        let Some(buffer) = self.agent_buffer(id).or_else(|| self.lent_buffer(id)) else {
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
        let started =
            (self.browser.agent.opening.iter()).any(|open| open.buffer == buffer && open.started);
        if started {
            let fields = self.agent_fields_of(buffer);
            self.agent_logged(buffer, "loaded", "");
            self.agent_open_answered(buffer, fields);
        }
    }
}

/// What a refusal says of a page that is not the agent's.
const NO_PAGE: &str = "no page of yours has that id: see browser_pages";

/// What a `browser_open` in a lent page is told.
const LENT_OPEN: &str = "the person lent you this page: it opens no address of yours; open a page of your own with browser_open and no page";

/// How long an answer of a page is waited for.
const WAIT: Duration = Duration::from_secs(3);
