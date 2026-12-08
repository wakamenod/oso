//! The pages kept over a quit (ADR 0253, "Pages kept over a quit"): the person's pages, each
//! with its address, its title, its sides and when it was used last, in `browser/pages` under
//! the state directory, mode `0600`, one JSON object a line, the most recently used first:
//! `{"address": …, "title": …, "owners": [<side key>, …], "used": <Unix seconds>}`.
//!
//! Must not depend on: CEF or key presses; the pages and the spaces' record only.
//!
//! - Kept: a person's page whose address is `http:` or `https:` as the history keeps one
//!   (printable ASCII, at most 2 KiB, no user or password, no fragment), with its query left out
//!   when a parameter is named as a credential (`file`), owned by a side. Not kept: an
//!   agent's page, a file page, a page withheld from agents (ADR 0198), and so an extension's
//!   page, `data:` and `about:blank`, whose addresses are not the web's.
//! - At most 500 pages and 1 MiB (`file`): past them the pages used least recently are left
//!   out, and `*Messages*` says how many.
//! - A thread of its own (`file`) reads the file once, at the start, and writes it 1 s after
//!   the last change, whole, through `pages.part`, or at once after a space's close, or when
//!   asked to flush before an exit or a restart. Last writer wins: nothing is merged (Q19). A
//!   file it could not read (over 1 MiB, or not this user's) is not replaced until a change,
//!   which `*Messages*` tells.
//! - The UI thread takes the read once the spaces are recalled and no restart's state may come:
//!   each saved page becomes a page buffer with no browser, as a carried page does (B2c), to
//!   load when first shown, owned by its sides still open. A restart's state is taken instead
//!   of the file. Nothing is written before the read is taken.
//! - After each event, a pass compares each page's stamp with the last pass's, allocation-free
//!   while nothing changed, and hands the thread the kept pages when one did.
//! - Never shown to agents: no command of the agent channel reads the file; the page buffers
//!   made from it are withheld from agents as every person's page is.
//! - The hosts' icons (`favicons::hosts`) are kept here too, and `browser/icons` is read and
//!   written by the same thread, in the same passes (ADR 0253, "Icons").

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use oso_core::buffer::BufferId;

use super::super::App;
use super::favicons::hosts::{Handed, HostIcons};
use super::names::{note_title, page_name};
use super::pages::Page;
use crate::sessions::spaces::{AreaSide, SpaceId};

pub(super) mod file;

use file::{Job, MAX_PAGES, Read, Said, Saved, run, saved_address};

/// What the pass after each event compares of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    buffer: BufferId,
    /// The page's count of address and title changes.
    changes: u64,
    /// A hash of its owners' keys, in order.
    owners: u64,
    /// A window shows it.
    shown: bool,
}

/// The saved pages, as the UI thread holds them.
#[derive(Default)]
pub(super) struct SavedPages {
    /// What the thread read, until it is taken or a restart's state is taken instead.
    read: Option<Receiver<Read>>,
    /// The buffers made from the file, which a restart's state taken later replaces.
    made: Vec<BufferId>,
    /// Each page's stamp at the last pass.
    stamps: Vec<Stamp>,
    /// When each page was used last, in seconds since the epoch.
    used: HashMap<BufferId, u64>,
    /// A page changed since the pages were last handed to the thread.
    dirty: bool,
    /// The next hand-over is written at once.
    now: bool,
    /// What was handed over last.
    last: Option<Vec<Saved>>,
    jobs: Option<Sender<Job>>,
    said: Option<Receiver<Said>>,
    /// The hosts' icons, in memory (ADR 0253, "Icons").
    pub(super) icons: HostIcons,
    /// Counts the passes that found a page changed, for the icons' hand-over.
    pub(super) generation: u64,
}

impl SavedPages {
    /// Starts the thread that reads and writes `pages` in `directory`, the state directory's
    /// `browser/`. With none, as in tests, nothing is read or written.
    pub(super) fn start(directory: Option<PathBuf>) -> Self {
        let Some(directory) = directory else {
            return Self::default();
        };
        let (found, read) = mpsc::channel();
        let (jobs, waiting) = mpsc::channel();
        let (tell, said) = mpsc::channel();
        let (icons_found, icons_read) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("oso-browser-pages".into())
            .spawn(move || run(&directory, (&found, &icons_found), &waiting, &tell));
        match spawned {
            Ok(_) => Self {
                read: Some(read),
                jobs: Some(jobs),
                said: Some(said),
                icons: HostIcons::reading(icons_read),
                ..Self::default()
            },
            Err(e) => {
                log::warn!("the browser's pages will not be kept over a quit: {e}");
                Self::default()
            }
        }
    }

    /// Compares each live page of `pages`' stamp with the last pass's: whether one changed.
    /// The pages new, changed or shown again since are used at `now`.
    fn restamp(&mut self, pages: &[Page], now: u64) -> bool {
        let live = || pages.iter().filter(|page| !page.gone).map(stamp);
        let mut count = 0;
        let same = live().all(|stamp| {
            count += 1;
            self.stamps.get(count - 1) == Some(&stamp)
        });
        if same && count == self.stamps.len() {
            return false;
        }
        let before: HashMap<BufferId, Stamp> = (self.stamps.drain(..))
            .map(|stamp| (stamp.buffer, stamp))
            .collect();
        self.stamps = live().collect();
        for stamp in &self.stamps {
            match before.get(&stamp.buffer) {
                None => {
                    self.used.entry(stamp.buffer).or_insert(now);
                }
                Some(was) if was.changes != stamp.changes || (stamp.shown && !was.shown) => {
                    self.used.insert(stamp.buffer, now);
                }
                Some(_) => {}
            }
        }
        let kept: HashSet<BufferId> = self.stamps.iter().map(|stamp| stamp.buffer).collect();
        self.used.retain(|buffer, _| kept.contains(buffer));
        self.made.retain(|buffer| kept.contains(buffer));
        true
    }

    /// The next hand-over is written at once, as a space's close asks.
    pub(super) fn write_now(&mut self) {
        self.dirty = true;
        self.now = true;
    }

    /// Whether there is a thread to write the files.
    pub(super) fn writes(&self) -> bool {
        self.jobs.is_some()
    }

    /// Hands the thread the hosts' icons `browser/icons` is to keep.
    pub(super) fn send_icons(&self, handed: Handed) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Job::Icons(handed));
        }
    }
}

impl App {
    /// After each event: says what the thread said, takes what it read once it may, and hands
    /// it the pages kept if one changed.
    pub(super) fn sync_saved_pages(&mut self) {
        while let Some(said) =
            (self.browser.saved.said.as_ref()).and_then(|said| said.try_recv().ok())
        {
            self.editor.message(match said {
                Said::LeftOut(count) => format!(
                    "browser/pages keeps the {MAX_PAGES} pages used last, at most 1 MiB: \
                     {count} used least recently left out"
                ),
                Said::Replaced => "browser/pages could not be read, so it now holds this \
                                   instance's pages only"
                    .to_owned(),
            });
        }
        if self.take_saved_pages() {
            self.stamp_pages();
            self.hand_saved_pages();
        }
        self.sync_icons();
    }

    /// A space's close asks for its pages to leave the file at once.
    pub(super) fn save_pages_now(&mut self) {
        self.browser.saved.write_now();
        if self.browser.saved.read.is_none() {
            self.hand_saved_pages();
        }
    }

    /// Asks the thread to write what it was handed and what changed since: the answer comes
    /// once it has, before oso goes or restarts.
    pub(in crate::app) fn browser_saved_pages_flush(&mut self) -> Option<Receiver<()>> {
        if self.browser.saved.read.is_none() {
            self.stamp_pages();
            self.hand_saved_pages();
        }
        self.sync_icons();
        let (done, answer) = mpsc::sync_channel(1);
        let jobs = self.browser.saved.jobs.as_ref()?;
        jobs.send(Job::Flush(done)).ok().map(|()| answer)
    }

    /// A restart's state was taken: the file's pages give way to it. A read not taken yet is
    /// dropped, and the pages made from it that no browser showed go, so that none is made
    /// twice; what the restart carried is written once.
    pub(in crate::app) fn saved_pages_give_way(&mut self) {
        let saved = &mut self.browser.saved;
        saved.read = None;
        saved.dirty = true;
        let made = std::mem::take(&mut saved.made);
        let unshown: Vec<BufferId> = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .filter(|page| made.contains(&page.buffer) && page.id.is_none() && !page.gone)
                .map(|page| page.buffer)
                .filter(|buffer| {
                    self.editor
                        .windows()
                        .all(|window| window.buffer() != *buffer)
                })
                .collect()
        };
        for buffer in unshown {
            self.editor.kill_buffer(buffer);
        }
    }

    /// Takes what the thread read once it has, the spaces are recalled and no restart's state
    /// may come: whether the read is taken, or there is none.
    fn take_saved_pages(&mut self) -> bool {
        let Some(receiver) = &self.browser.saved.read else {
            return true;
        };
        if !self.watch.spaces().recalled() || self.restart_may_come() {
            return false;
        }
        let (read, readable) = match receiver.try_recv() {
            Ok(read) => read,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => (Vec::new(), false),
        };
        self.browser.saved.read = None;
        if !readable {
            log::warn!("browser/pages was not read: it is not replaced until a page changes");
        }
        // Pages opened before the read came, which the file does not hold yet.
        let before = (self.browser.engine.borrow().pages.iter()).any(|page| !page.gone);
        self.make_saved_pages(read);
        self.stamp_pages();
        self.browser.saved.dirty = before;
        true
    }

    /// Makes a page buffer with no browser for each of `read`, the least recently used first,
    /// owned by its sides still open; one left with none is dropped.
    fn make_saved_pages(&mut self, read: Vec<Saved>) {
        let mut dropped = 0;
        for saved in read.into_iter().rev() {
            let spaces = self.watch.spaces();
            let open = |id: &SpaceId| {
                (spaces.find(id))
                    .and_then(|at| spaces.get(at))
                    .is_some_and(crate::sessions::spaces::Space::is_open)
            };
            let owners = kept_owners(&saved.owners, open);
            if owners.is_empty() {
                dropped += 1;
                continue;
            }
            let buffer = (self.editor).add_page_buffer(&page_name(&saved.address, false, None));
            let mut page = Page::new(buffer, saved.address, saved.title);
            page.owners = owners;
            self.browser.engine.borrow_mut().pages.push(page);
            self.browser.saved.used.insert(buffer, saved.used);
            self.browser.saved.made.push(buffer);
        }
        if dropped > 0 {
            log::info!("browser/pages: left out {dropped} pages of closed or unknown spaces");
        }
    }

    /// Compares each page's stamp with the last pass's: on a change, the pages changed since
    /// are used now, and the pages are to be handed over.
    fn stamp_pages(&mut self) {
        let engine = self.browser.engine.borrow();
        if self.browser.saved.restamp(&engine.pages, now_s()) {
            self.browser.saved.dirty = true;
            self.browser.saved.generation += 1;
        }
    }

    /// The addresses of the pages the file keeps, the most recently used first, once its read
    /// is taken: whose hosts' icons `browser/icons` keeps.
    pub(super) fn saved_addresses(&self) -> Option<Vec<String>> {
        if self.browser.saved.read.is_some() {
            return None;
        }
        let engine = self.browser.engine.borrow();
        let live = (engine.pages.iter())
            .filter(|page| !page.gone && self.editor.buffer(page.buffer).is_some());
        let kept = kept_pages(live, &self.browser.saved.used);
        Some(kept.into_iter().map(|saved| saved.address).collect())
    }

    /// Hands the thread the pages kept, the most recently used first, if one changed since
    /// they were last handed over and they are not the same.
    fn hand_saved_pages(&mut self) {
        if !std::mem::take(&mut self.browser.saved.dirty) {
            return;
        }
        let pages = {
            let engine = self.browser.engine.borrow();
            let live = (engine.pages.iter())
                .filter(|page| !page.gone && self.editor.buffer(page.buffer).is_some());
            kept_pages(live, &self.browser.saved.used)
        };
        let saved = &mut self.browser.saved;
        let now = std::mem::take(&mut saved.now);
        if !now && saved.last.as_ref() == Some(&pages) {
            return;
        }
        saved.last = Some(pages.clone());
        if let Some(jobs) = &saved.jobs {
            let _ = jobs.send(if now {
                Job::Now(pages)
            } else {
                Job::Pages(pages)
            });
        }
    }
}

/// The pages of `pages` the file keeps, each used last as `used` says, the most recently
/// used first.
fn kept_pages<'a>(
    pages: impl Iterator<Item = &'a Page>,
    used: &HashMap<BufferId, u64>,
) -> Vec<Saved> {
    let mut kept: Vec<Saved> = pages
        .filter_map(|page| saved_of(page, used.get(&page.buffer).copied().unwrap_or(0)))
        .collect();
    kept.sort_by_key(|page| std::cmp::Reverse(page.used));
    kept
}

/// `page` as the file keeps it, used last at `used`, if it is one kept: a person's page, not a
/// file page nor one withheld from agents, owned by a side, at an address kept.
// The calendar's page (ADR 0253, PR 6) is to be left out here too.
fn saved_of(page: &Page, used: u64) -> Option<Saved> {
    if page.agent.is_some()
        || page.file.is_some()
        || page.withheld
        || page.calendar
        || page.owners.is_empty()
    {
        return None;
    }
    let (address, title) = page.carried();
    Some(Saved {
        address: saved_address(address)?,
        title: note_title(title),
        owners: page
            .owners
            .iter()
            .map(|side| side.key().to_owned())
            .collect(),
        used,
    })
}

/// What the pass compares of `page`.
fn stamp(page: &Page) -> Stamp {
    let mut owners = DefaultHasher::new();
    for owner in &page.owners {
        owner.key().hash(&mut owners);
    }
    Stamp {
        buffer: page.buffer,
        changes: page.changes,
        owners: owners.finish(),
        shown: page.window().is_some(),
    }
}

/// The sides of `keys` a saved page keeps: spaces off's and no space's, and each space
/// `open` says is open, each once.
pub(super) fn kept_owners(keys: &[String], open: impl Fn(&SpaceId) -> bool) -> Vec<AreaSide> {
    let mut sides: Vec<AreaSide> = Vec::new();
    for side in keys.iter().filter_map(|key| AreaSide::parse(key)) {
        let kept = match &side {
            AreaSide::Space(id) => open(id),
            AreaSide::Plain | AreaSide::NoSpace => true,
        };
        if kept && !sides.contains(&side) {
            sides.push(side);
        }
    }
    sides
}

/// Now, in seconds since the epoch.
fn now_s() -> u64 {
    crate::sessions::spaces::stored::now_ms() / 1000
}

#[cfg(test)]
#[path = "saved_pages_tests.rs"]
mod tests;
