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
//!   off the UI thread, cleaned and fenced (`fence`), and given in parts of at most the bytes
//!   its call asked, 8 KiB unless it said, at most 64 KiB (ADR 0276).
//! - Every act is a row in `*Browser log*`, with the page and the address without its query or
//!   fragment, which may hold a token.
//! - The person may lend a page of their own to an agent (`lending`, B6c), which it then reads
//!   and acts on as its own, but opens nothing in and never closes.
//! - Every connection may read, and take the picture of, the person's pages on the sites
//!   `[browser] agent_read_sites` lists, once the person said `y` to it (`readable`, ADR 0293),
//!   but not act on them.

mod acting;
mod documents;
mod fence;
mod filling;
mod finding;
mod framed;
mod frames;
mod lend_frames;
mod lending;
mod logging;
mod opening;
mod picture;
mod readable;
mod reading;
pub(in crate::app::browser) mod remembered;
mod sessions;
mod settling;
mod shaping;
mod show;
mod start;
mod tree;
mod views;

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use oso_browser::PageId;
use oso_core::buffer::BufferId;
use serde_json::{Value, json};

use super::super::App;
use super::{Phase, points};
use crate::channel::protocol::browser::{Ask, Call};
use crate::channel::{Connection, Reply};

pub(super) use lending::Loan;
pub(super) use shaping::Done;

/// The most agent's pages open at once (the author's Q7 (a)).
pub(super) const MOST_PAGES: usize = 4;

/// The size an agent's page is made at, in pixels, when no window's text gives one.
pub(super) const SIZE: [u32; 4] = [0, 0, 1280, 800];

/// The most refusals kept for each page, the newest last.
const MOST_REFUSED: usize = 8;

/// The agent's part of the browser.
#[derive(Default)]
pub(super) struct AgentWork {
    /// `browser_open`s whose reply waits for the page to load.
    opening: Vec<opening::Opening>,
    /// Text and trees being read.
    reading: Vec<reading::Reading>,
    /// The text and the tree last read of each page, while it shows the same address.
    read: Vec<reading::Read>,
    /// The document each page shows, by the address it was read at, and the refs its reads
    /// gave; and the number of the last (ADR 0276, step 2).
    documents: Vec<documents::Document>,
    documents_made: u64,
    /// What each page was refused since it last loaded, the newest last, each with its number
    /// in the order noted, and the next number.
    refused: Vec<(BufferId, u64, String)>,
    noted: u64,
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
    /// The sessions its reads and acts have in frames of other processes.
    sessions: Vec<sessions::Session>,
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
    /// `[browser] agent_read_sites`, as asked for, said `y` to and applied (ADR 0293).
    read_sites: readable::ReadSites,
}

impl AgentWork {
    /// The agent's part, with the hosts the person let agents open, or show them, read from
    /// `directory`.
    pub(super) fn new(directory: Option<std::path::PathBuf>) -> Self {
        Self {
            remembered: remembered::Remembered::start(directory.clone(), &remembered::AGENT_SITES),
            shown: remembered::Remembered::start(directory.clone(), &remembered::SHOW_SITES),
            read_sites: readable::ReadSites::new(directory),
            ..Self::default()
        }
    }
}

impl App {
    /// Whether an agent's `browser_open` waits for the person to say whether the browser
    /// starts: the question whether their own extensions load comes after it (ADR 0311).
    pub(super) fn agent_start_waits(&self) -> bool {
        self.browser.agent.start.is_some()
    }

    /// A browser method of `connection`'s.
    pub(in crate::app) fn browser_for_agent(
        &mut self,
        connection: Connection,
        call: Call,
        reply: Sender<Reply>,
    ) {
        let answer = match call {
            Call::Open {
                address,
                page,
                read,
            } => {
                return self.agent_open_page(connection, (address, page, read), reply);
            }
            Call::Show { address } => return self.agent_show(connection, address, reply),
            Call::Pages => Ok(self.agent_pages_listed(connection)),
            Call::Read { page, ask, offset } => {
                return self.agent_read(connection, page, (ask, offset), reply);
            }
            Call::Close { page } => self.agent_close_page(connection, page),
            Call::Click {
                page,
                reference,
                read,
            } => {
                let act = (acting::Act::Click(0), Some(reference), read);
                return self.agent_act(connection, page, act, reply);
            }
            Call::Type {
                page,
                reference,
                text,
                enter,
                read,
            } => {
                let act = acting::Act::Type {
                    node: 0,
                    text,
                    enter,
                };
                return self.agent_act(connection, page, (act, Some(reference), read), reply);
            }
            Call::Fill {
                page,
                fields,
                click,
                enter,
                read,
            } => {
                let fill = filling::Fill::new(fields, click, enter);
                let act = (acting::Act::Fill(Box::new(fill)), None, read);
                return self.agent_act(connection, page, act, reply);
            }
            Call::Scroll {
                page,
                reference,
                down,
                read,
            } => {
                let act = (acting::Act::ScrollPage { down }, reference, read);
                return self.agent_act(connection, page, act, reply);
            }
            Call::Screenshot { page } => {
                return self.agent_act(connection, page, (acting::Act::Shot, None, None), reply);
            }
        };
        let _ = reply.send(answer);
    }

    /// `browser_open`: `address` in a new page of `connection`'s, or in its page `page`.
    fn agent_open_page(
        &mut self,
        connection: Connection,
        (address, page, read): (String, Option<u64>, Option<Ask>),
        reply: Sender<Reply>,
    ) {
        if let Some(page) = page.filter(|page| self.agent_lent_of(connection, *page))
            && let Some(shown) =
                (self.agent_page_of(connection, page)).map(|buffer| self.agent_page_address(buffer))
            && let Some((base, fragment)) = frames::fragment_of(&shown, &address)
        {
            // The same document: nothing is loaded (ADR 0206, B6c, as amended).
            let act = (acting::Act::Fragment { base, fragment }, None, read);
            return self.agent_act(connection, page, act, reply);
        }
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
                wants: start::Wants::Open { page, host, read },
            });
        }
        self.agent_open_now(connection, (address, page, read), reply);
    }

    /// `browser_pages`: `connection`'s pages, and the sites it may open.
    fn agent_pages_listed(&self, connection: Connection) -> Value {
        let engine = self.browser.engine.borrow();
        let read_sites = self.browser.agent.read_sites.applied();
        let pages: Vec<Value> = (engine.pages.iter())
            .filter(|page| lending::holds(page, connection) || readable::readable(page, read_sites))
            .map(|page| self.agent_page_fields(page))
            .collect();
        json!({
            "pages": pages,
            "most": MOST_PAGES,
            "sites": self.configuration.agent_sites(),
            "hosts": self.browser.agent.remembered.hosts(),
            "read_sites": read_sites,
            "untrusted": fence::UNTRUSTED,
        })
    }

    /// What an agent is told of `page`: its id, its address and title, cleaned, whether it
    /// loads, what it was refused since it last loaded, and whether it is the person's, lent,
    /// or theirs unlent, which agents only read (ADR 0293).
    fn agent_page_fields(&self, page: &super::pages::Page) -> Value {
        let (address, title) = page.carried();
        let refused = self.agent_refused_since(page.buffer, 0);
        json!({
            "page": page.buffer.get(),
            "address": fence::line(address),
            "title": fence::line(title),
            "loading": page.loading.is_some() || page.id.is_none(),
            "refused": refused,
            "lent": page.loan.is_some(),
            "read_only": page.agent.is_none() && page.loan.is_none(),
        })
    }

    /// `browser_close`: kills the buffer of `connection`'s page `page`, which closes it.
    fn agent_close_page(&mut self, connection: Connection, page: u64) -> Reply {
        let buffer = (self.agent_page_of(connection, page))
            .ok_or_else(|| self.agent_unheld(connection, page))?;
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

    /// The buffer of the page `page` that `connection` may read and take the picture of: its
    /// own, one lent to it, or the person's on a site `[browser] agent_read_sites` lists (ADR
    /// 0293).
    fn agent_readable_of(&self, connection: Connection, page: u64) -> Option<BufferId> {
        let engine = self.browser.engine.borrow();
        let read_sites = self.browser.agent.read_sites.applied();
        (engine.pages.iter())
            .find(|open| {
                open.buffer.get() == page
                    && (lending::holds(open, connection) || readable::readable(open, read_sites))
            })
            .map(|open| open.buffer)
    }

    /// Why `connection` may not act on the page `page`: it may only read it, or it has none.
    fn agent_unheld(&self, connection: Connection, page: u64) -> &'static str {
        if self.agent_readable_of(connection, page).is_some() {
            READ_ONLY
        } else {
            NO_PAGE
        }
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

    /// The agents' pages, the pages lent to them and those they may read, while open.
    fn agent_live_pages(&self) -> Vec<BufferId> {
        let engine = self.browser.engine.borrow();
        let read_sites = self.browser.agent.read_sites.applied();
        (engine.pages.iter())
            .filter(|page| {
                (page.agent.is_some()
                    || page.loan.is_some()
                    || readable::readable(page, read_sites))
                    && !page.gone
            })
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
        self.read_sites_due();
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
        work.refused.retain(|(buffer, _, _)| live.contains(buffer));
        self.agent_opens_gone(live);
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
        self.agent_opening_due(now);
        self.agent_reading_due(now);
        self.agent_acting_due(now);
        self.lend_frames_due(now);
        self.agent_sessions_due();
    }

    /// The fields of the agent's page of `buffer`, as an open's answer gives them.
    pub(super) fn agent_fields_of(&self, buffer: BufferId) -> Reply {
        let engine = self.browser.engine.borrow();
        let page = (engine.pages.iter()).find(|page| page.buffer == buffer && !page.gone);
        let mut fields = page
            .map(|page| self.agent_page_fields(page))
            .ok_or(NO_PAGE)?;
        fields["untrusted"] = json!(fence::UNTRUSTED);
        Ok(fields)
    }

    /// The buffer of the agent's page `id`, if it is one; not one lent to an agent.
    pub(super) fn agent_buffer(&self, id: PageId) -> Option<BufferId> {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .find(|page| page.id == Some(id) && page.agent.is_some())
            .map(|page| page.buffer)
    }
}

/// What a refusal says of a page that is not the agent's.
const NO_PAGE: &str = "no page of yours has that id: see browser_pages";

/// What an act on a page of the person's that agents only read is told (ADR 0293).
const READ_ONLY: &str = "the person's page: agents may read it and take its picture, as their [browser] agent_read_sites lets, but not act on it, open anything in it or close it; ask the person to lend it (a on the page)";

/// What a `browser_open` in a lent page is told.
const LENT_OPEN: &str = "the person lent you this page: it opens no address of yours but its own with another #fragment; open a page of your own with browser_open and no page";

/// How long an answer of a page is waited for.
const WAIT: Duration = Duration::from_secs(3);
