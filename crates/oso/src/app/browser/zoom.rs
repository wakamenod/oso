//! A page's zoom (ADR 0313, "Zoom"): `browser-zoom-in`, `-out` and `-reset` move the selected
//! page along Chromium's steps, and the zoom is kept per site, its exact host, for every page of
//! the person's that shows it.
//!
//! Must not depend on: how a frame is drawn; CEF only sets the level this decides.
//!
//! - A zoom changes every open page of the person's at the same host, and a page that comes to
//!   another host shows that host's zoom, or 100%, which is no entry.
//! - Only an `http` or `https` page has a site to keep; another page zooms alone, until it
//!   loads another address.
//! - An agent's page is always at 100% and keeps nothing; a page lent to an agent is the
//!   person's, and keeps its zoom. A page withheld from agents keeps its zoom too (Q10).
//! - The modeline says the zoom while it is not 100%, and the echo area says it as it changes.
//! - What is kept per host is read and written by [`super::zoom_file`], on threads of its own:
//!   what it read joins what this instance chose, which wins.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{SystemTime, UNIX_EPOCH};

use oso_browser::PageId;
use oso_core::buffer::BufferId;
use oso_core::editor::PageZoom;

use super::super::App;
use super::names::host_of;
pub(super) use super::zoom_file::STEPS;
use super::zoom_file::{self, Job, Zoom};

/// The zoom a page of the person's shows, as oso set it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Zoomed {
    /// The host it was set for, if the page's address has one to keep.
    host: Option<String>,
    /// In percent, while it is not 100.
    percent: Option<u16>,
}

impl Zoomed {
    /// What the modeline says: the zoom in percent, while it is not 100.
    pub(super) fn shown(&self) -> Option<u16> {
        self.percent
    }

    fn percent(&self) -> u16 {
        self.percent.unwrap_or(100)
    }

    /// How many points a CSS pixel of the page takes: 1.25 at 125%.
    pub(super) fn factor(&self) -> f64 {
        f64::from(self.percent()) / 100.0
    }
}

/// The zoom kept per host: what was read, and what changed in this instance since.
#[derive(Default)]
pub(super) struct SiteZooms {
    hosts: HashMap<String, u16>,
    /// The hosts whose zoom this instance chose, which what is read later does not undo.
    mine: HashSet<String>,
    /// What the file kept, until it is taken.
    read: Option<Receiver<BTreeMap<String, Zoom>>>,
    /// The writer's queue.
    jobs: Option<Sender<Job>>,
}

impl SiteZooms {
    /// Starts reading and writing the zoom kept in `directory`, the state directory's
    /// `browser`; with none, nothing is kept.
    pub(super) fn start(directory: Option<PathBuf>) -> Self {
        let Some(directory) = directory else {
            return Self::default();
        };
        let (read, jobs) = zoom_file::start(directory);
        Self {
            read,
            jobs,
            ..Self::default()
        }
    }

    /// Takes what the file kept, once it is read: a host this instance chose keeps its zoom.
    fn take_read(&mut self) {
        let Some(receiver) = &self.read else {
            return;
        };
        let read = match receiver.try_recv() {
            Ok(read) => read,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => BTreeMap::new(),
        };
        self.read = None;
        for (host, zoom) in read {
            if !self.mine.contains(&host) {
                self.hosts.insert(host, zoom.percent);
            }
        }
    }

    /// Asks the writer to write what it holds now, before oso goes or restarts: the answer
    /// comes once it has.
    pub(super) fn flush(&self) -> Option<Receiver<()>> {
        let jobs = self.jobs.as_ref()?;
        let (done, answer) = mpsc::sync_channel(1);
        jobs.send(Job::Flush(done)).ok().map(|()| answer)
    }

    /// The zoom `host` shows, 100 if none is kept.
    fn of(&self, host: Option<&str>) -> u16 {
        host.and_then(|host| self.hosts.get(host).copied())
            .unwrap_or(100)
    }

    /// Keeps `percent` for `host`, 100 forgetting it, and hands it to the writer.
    fn keep(&mut self, host: &str, percent: u16) {
        if percent == 100 {
            self.hosts.remove(host);
        } else {
            self.hosts.insert(host.to_owned(), percent);
        }
        self.mine.insert(host.to_owned());
        if let Some(jobs) = &self.jobs {
            let changed =
                (SystemTime::now().duration_since(UNIX_EPOCH)).map_or(0, |since| since.as_secs());
            let _ = jobs.send(Job::Change(host.to_owned(), Zoom { percent, changed }));
        }
    }
}

/// The host a page at `address` keeps its zoom for: an `http` or `https` page's only.
pub(super) fn zoom_host(address: &str) -> Option<String> {
    let web = address.split_once(':').is_some_and(|(scheme, _)| {
        matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
    });
    web.then(|| host_of(address)).flatten()
}

/// The step after `percent` going `by`, or `None` past the last one that way. A percent
/// between steps goes to the next one that way.
pub(super) fn stepped(percent: u16, by: PageZoom) -> Option<u16> {
    match by {
        PageZoom::In => STEPS.iter().copied().find(|&step| step > percent),
        PageZoom::Out => STEPS.iter().rev().copied().find(|&step| step < percent),
        PageZoom::Reset => Some(100),
    }
}

/// Chromium's zoom level for `percent`: 0.0 at 100%, each level a factor of 1.2.
pub(super) fn level(percent: u16) -> f64 {
    (f64::from(percent) / 100.0).ln() / 1.2_f64.ln()
}

/// One open page, as [`zoom_pages`] reads it, by its id.
pub(super) struct Open<'a, I> {
    pub(super) id: I,
    pub(super) agent: bool,
    pub(super) zoomed: &'a Zoomed,
}

/// The pages to set when `percent` is chosen for `host`: each open page of the person's whose
/// zoom is for that host and differs.
pub(super) fn zoom_pages<'a, I>(
    pages: impl IntoIterator<Item = Open<'a, I>>,
    host: &str,
    percent: u16,
) -> Vec<(I, u16)> {
    pages
        .into_iter()
        .filter(|page| !page.agent && page.zoomed.host.as_deref() == Some(host))
        .filter(|page| page.zoomed.percent() != percent)
        .map(|page| (page.id, percent))
        .collect()
}

/// What a page of the person's that came to `host` shows, if oso must set it: the host's
/// zoom, whenever its host changed. Set even when oso thinks the page shows it already, as
/// Chromium keeps a level per host of its own, which may not be oso's.
pub(super) fn moved_to(zoomed: &Zoomed, host: Option<&str>, zooms: &SiteZooms) -> Option<u16> {
    if zoomed.host.as_deref() == host && host.is_some() {
        return None;
    }
    Some(zooms.of(host))
}

impl App {
    /// `browser-zoom-in` and its kin on `buffer`'s page.
    pub(super) fn zoom_page(&mut self, buffer: BufferId, by: PageZoom) {
        let found = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|page| page.buffer == buffer && !page.gone && !page.closing)
                .map(|page| {
                    (
                        page.id,
                        page.agent.is_some(),
                        page.zoom.percent(),
                        zoom_host(page.address()),
                    )
                })
        };
        let Some((Some(id), agent, now, host)) = found else {
            self.editor.echo("The page is not open");
            return;
        };
        if agent {
            self.editor.echo("An agent's page is always at 100%");
            return;
        }
        self.browser.zooms.take_read();
        let Some(percent) = stepped(now, by) else {
            let end = if by == PageZoom::In { "most" } else { "least" };
            self.editor.echo(format!("Zoom {now}%, the {end}"));
            return;
        };
        let sets = match host.as_deref() {
            Some(host) => {
                self.browser.zooms.keep(host, percent);
                let engine = self.browser.engine.borrow();
                zoom_pages(
                    (engine.pages.iter())
                        .filter(|page| !page.gone && !page.closing)
                        .filter_map(|page| {
                            Some(Open {
                                id: page.id?,
                                agent: page.agent.is_some(),
                                zoomed: &page.zoom,
                            })
                        }),
                    host,
                    percent,
                )
            }
            None => vec![(id, percent)],
        };
        self.set_zooms(&sets);
        self.editor.echo_done(format!("Zoom {percent}%"));
    }

    /// `id`'s main frame shows `address`: a page of the person's shows its host's zoom.
    pub(super) fn zoom_page_moved(&mut self, id: PageId, address: &str) {
        self.browser.zooms.take_read();
        let host = zoom_host(address);
        let percent = {
            let mut engine = self.browser.engine.borrow_mut();
            let Some(page) = (engine.pages.iter_mut()).find(|page| page.id == Some(id)) else {
                return;
            };
            if page.agent.is_some() {
                return;
            }
            let percent = moved_to(&page.zoom, host.as_deref(), &self.browser.zooms);
            page.zoom.host = host;
            percent
        };
        if let Some(percent) = percent {
            self.set_zooms(&[(id, percent)]);
        }
    }

    /// Asks the zoom's writer to write now, before oso goes or restarts: the answer comes once
    /// it has.
    pub(in crate::app) fn browser_zoom_flush(&self) -> Option<Receiver<()>> {
        self.browser.zooms.flush()
    }

    /// Sets each page of `sets` to its percent, and notes it for its modeline.
    fn set_zooms(&mut self, sets: &[(PageId, u16)]) {
        {
            let mut engine = self.browser.engine.borrow_mut();
            let engine = &mut *engine;
            for &(id, percent) in sets {
                let Some(page) = (engine.pages.iter_mut()).find(|page| page.id == Some(id)) else {
                    continue;
                };
                page.zoom.percent = (percent != 100).then_some(percent);
                if let Some(cef) = &engine.cef {
                    set_level(cef, id, level(percent));
                }
            }
        }
        self.request_redraw();
    }
}

/// Sets `page`'s zoom level in CEF.
fn set_level(cef: &oso_browser::Cef, page: PageId, level: f64) {
    cef.set_zoom(page, level);
}

#[cfg(test)]
mod tests;
