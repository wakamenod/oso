//! A page's snapshot under a float (ADR 0206, B3c; the author's Q10 (a) and Q3 (a)): oso's
//! floats are drawn in its own layer, under a page's view, so while a float covers part of a
//! page's view, the view is hidden and oso draws a still picture of the page in its place, the
//! float over it.
//!
//! Must not depend on: how a frame is drawn, beyond the windows a float covers; CEF's own
//! types.
//!
//! - **When:** a frame tells which page windows a float covers. For each, oso asks CEF for a
//!   snapshot of the page's view (DevTools' `Page.captureScreenshot`, JPEG), and keeps the
//!   view shown while it waits, at most [`WAIT`]: the float shows once the snapshot does, or,
//!   past the wait, over the page's background, until the snapshot comes.
//! - **Off the UI thread:** the answer, a site's pixels, is read and decoded on a thread of its
//!   own, bounded by the view's size; only the copy of CEF's answer and the upload of the
//!   pixels to the GPU are the UI thread's.
//! - **Back:** once no float covers it, the view shows again. CEF is never told the page is
//!   hidden meanwhile: it goes on drawing, unseen.
//! - **Another window** that shows the page while one has its view shows the snapshot dimmed
//!   (B3d), taken when such a window first shows it, after each load, and with each float's.
//! - **Again** while hidden, when oso changed the page under the float: a find's marks and
//!   scroll ("Find in a page") show in a snapshot taken after each of its answers.
//! - **Kept** only while a window shows the page: a page shown nowhere, or closed, drops it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_browser::PageId;
use oso_browser::devtools::{CaptureFormat, MAX_ANSWER, Request, screenshot_image};
use oso_core::window::WindowId;
use oso_platform::image::Rgba;
use oso_render::PaneImage;

use super::super::draw::{PageDrawn, PageShows};
use super::super::{App, UserEvent, Waker};
use super::Told;

/// How long a float waits for the page's snapshot before it shows over the page's background
/// (the author's choice, Q3 (a)).
const WAIT: Duration = Duration::from_millis(150);

/// How long a snapshot is awaited at all: a page that never answers is asked again at the next
/// frame a float covers it in.
const GIVE_UP: Duration = Duration::from_secs(3);

/// The JPEG quality of a snapshot, which encodes several times faster than PNG (E6).
const QUALITY: u8 = 90;

/// The largest side a snapshot may have, past which it is not decoded.
const LARGEST: u32 = 16_384;

/// A page's snapshot, and whether its view is hidden for it.
#[derive(Default)]
pub(super) struct Shot {
    /// The last snapshot, decoded.
    image: Option<PaneImage>,
    /// The snapshot asked for and not come yet, and when.
    asked: Option<(u32, Instant)>,
    /// A float covers part of the view, as the last frame had it.
    covered: bool,
    /// The view is hidden: oso draws the snapshot, or the background.
    hidden: bool,
    /// Another window shows the page, as the last frame had it.
    elsewhere: bool,
    /// The page changed since the snapshot: a load ended, or another window began to show
    /// it.
    stale: bool,
    /// The page changed under the float, as a find marks and scrolls it: the snapshot is taken
    /// again while the view is hidden.
    again: bool,
}

impl Shot {
    /// Whether the view is hidden for a float over it, its snapshot shown instead.
    pub(super) fn hides(&self) -> bool {
        self.hidden
    }

    /// The view is shown nowhere, or closed: nothing is awaited, it is not hidden for a float,
    /// and the last snapshot, a site's pixels, goes.
    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }

    /// A load of the page ended: a snapshot shown elsewhere is taken again.
    pub(super) fn loaded(&mut self) {
        self.stale = true;
    }

    /// oso changed the page under a float covering it ("Find in a page"): the snapshot is
    /// taken again at the next frame, once none is awaited.
    pub(super) fn retake(&mut self) {
        self.again = true;
    }
}

/// What a decoding thread made of a snapshot's answer.
pub struct Decoded {
    page: PageId,
    id: u32,
    /// The pixels, or none if the answer did not decode within the bounds.
    image: Option<Rgba>,
    /// How many bytes the picture had, and how long reading and decoding took.
    bytes: usize,
    took: Duration,
}

impl std::fmt::Debug for Decoded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Decoded")
            .field("page", &self.page)
            .field("id", &self.id)
            .field("decoded", &self.image.is_some())
            .finish_non_exhaustive()
    }
}

impl App {
    /// What a frame needs of the pages, into `pages`, which keeps its room from frame to
    /// frame: each window a page's view covers, and whether the view shows there or its
    /// snapshot does.
    pub(in crate::app) fn page_draws(&self, pages: &mut Vec<PageDrawn>) {
        pages.clear();
        let engine = self.browser.engine.borrow();
        // A page that cannot show shows its buffer's text, not its snapshot (ADR 0313).
        let shows = |page: &&super::pages::Page| {
            page.view.is_some() && !page.gone && page.failure.is_none()
        };
        for page in (engine.pages.iter()).filter(shows) {
            let Some(window) = page.window() else {
                continue;
            };
            let shows = if page.shot.hidden {
                PageShows::Shot(page.shot.image.clone())
            } else {
                PageShows::Live
            };
            pages.push(PageDrawn { window, shows });
            let others = (self.editor.windows())
                .filter(|other| other.buffer() == page.buffer && other.id() != window);
            pages.extend(others.map(|other| PageDrawn {
                window: other.id(),
                shows: PageShows::Elsewhere(page.shot.image.clone()),
            }));
        }
    }

    /// After a frame: `covered` are the page windows a float covers part of. A page covered
    /// is asked for a snapshot; one no longer covered shows its view again.
    pub(in crate::app) fn pages_covered(&mut self, covered: &[WindowId]) {
        let now = Instant::now();
        let mut redraw = false;
        {
            let mut engine = self.browser.engine.borrow_mut();
            let engine = &mut *engine;
            let Some(cef) = &engine.cef else {
                return;
            };
            for page in (engine.pages.iter_mut()).filter(|page| page.failure.is_none()) {
                let (Some(id), Some(view), Some(window)) = (page.id, &page.view, page.window())
                else {
                    continue;
                };
                let elsewhere = (self.editor.windows())
                    .any(|other| other.buffer() == page.buffer && other.id() != window);
                let shot = &mut page.shot;
                shot.covered = covered.contains(&window);
                shot.stale |= elsewhere && !shot.elsewhere;
                shot.elsewhere = elsewhere;
                let for_elsewhere = elsewhere && (shot.image.is_none() || shot.stale);
                let fresh = !shot.hidden || shot.again;
                if (shot.covered || for_elsewhere) && fresh && shot.asked.is_none() {
                    shot.again = false;
                    if let Some(asked) = cef.devtools(
                        id,
                        Request::Capture(CaptureFormat::Jpeg(QUALITY)),
                        MAX_ANSWER,
                    ) {
                        shot.asked = Some((asked, now));
                    } else if shot.covered {
                        // No snapshot can come: the float shows over the background.
                        view.set_hidden(true);
                        shot.hidden = true;
                        redraw = true;
                    }
                } else if !shot.covered && !for_elsewhere && (shot.hidden || shot.asked.is_some()) {
                    shot.asked = None;
                    if shot.hidden {
                        view.set_hidden(false);
                        shot.hidden = false;
                        redraw = true;
                    }
                }
            }
        }
        if redraw {
            self.request_redraw();
        }
    }

    /// CEF answered snapshot `id` of `page`: if it is still awaited, the answer is read and
    /// decoded off the UI thread, bounded by twice the view's size.
    pub(in crate::app) fn page_captured(
        &mut self,
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    ) {
        let bounds = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|shown| shown.id == Some(page))
                .filter(|shown| shown.shot.asked.is_some_and(|(asked, _)| asked == id))
                .and_then(|shown| shown.frame())
                .map(|[_, _, width, height]| {
                    let bound = |side: u32| side.saturating_mul(2).clamp(1, LARGEST);
                    (bound(width), bound(height))
                })
        };
        let Some((width, height)) = bounds else {
            return;
        };
        let answer = match answer {
            Ok(answer) => answer,
            Err(why) => {
                log::debug!("the browser's page {page:?} gave no snapshot: {why}");
                Vec::new()
            }
        };
        decode(&self.waker, page, id, answer, (width, height));
    }

    /// A snapshot was read and decoded: it is the page's now, and hides its view if a float
    /// still covers it.
    pub(in crate::app) fn page_shot_decoded(&mut self, decoded: Decoded) {
        let shown = {
            let mut engine = self.browser.engine.borrow_mut();
            let Some(page) = (engine.pages.iter_mut())
                .find(|page| page.id == Some(decoded.page))
                .filter(|page| {
                    page.shot
                        .asked
                        .is_some_and(|(asked, _)| asked == decoded.id)
                })
            else {
                return;
            };
            let waited = page.shot.asked.take().map(|(_, at)| at.elapsed());
            log::info!(
                "the browser's page {:?} gave a snapshot of {} bytes {waited:?} after it was asked, read and decoded in {:?}",
                decoded.page,
                decoded.bytes,
                decoded.took,
            );
            if let Some(rgba) = decoded.image {
                page.shot.stale = false;
                page.shot.image = Some(PaneImage {
                    id: page.buffer.get(),
                    version: u64::from(decoded.id),
                    keep: false,
                    width: rgba.width,
                    height: rgba.height,
                    pixels: Arc::from(rgba.pixels),
                });
            }
            let hides = page.shot.covered && !page.shot.hidden;
            if hides && let Some(view) = &page.view {
                view.set_hidden(true);
                page.shot.hidden = true;
            }
            hides || page.shot.hidden || page.shot.elsewhere
        };
        if shown {
            self.request_redraw();
        }
    }

    /// Before the loop waits: a float that waited [`WAIT`] for its page's snapshot shows over
    /// the page's background, and a snapshot awaited past [`GIVE_UP`] is no longer.
    pub(in crate::app) fn page_shots_due(&mut self) {
        let mut redraw = false;
        {
            let mut engine = self.browser.engine.borrow_mut();
            for page in &mut engine.pages {
                let Some((_, at)) = page.shot.asked else {
                    continue;
                };
                let waited = at.elapsed();
                if waited >= WAIT
                    && page.shot.covered
                    && !page.shot.hidden
                    && let Some(view) = &page.view
                {
                    log::debug!("a float waited {waited:?} for its page's snapshot");
                    view.set_hidden(true);
                    page.shot.hidden = true;
                    redraw = true;
                }
                if waited >= GIVE_UP {
                    page.shot.asked = None;
                }
            }
        }
        if redraw {
            self.request_redraw();
        }
    }

    /// When [`App::page_shots_due`] has something to do next.
    pub(in crate::app) fn page_shots_deadline(&self) -> Option<Instant> {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .filter_map(|page| {
                let (_, at) = page.shot.asked?;
                let waits = page.shot.covered && !page.shot.hidden;
                Some(at + if waits { WAIT } else { GIVE_UP })
            })
            .min()
    }
}

/// Reads and decodes `answer` on a thread of its own, at most `bounds` pixels, and tells the
/// UI thread.
fn decode(waker: &Waker, page: PageId, id: u32, answer: Vec<u8>, (width, height): (u32, u32)) {
    let waker = waker.clone();
    let spawned = std::thread::Builder::new()
        .name("oso-page-shot".into())
        .spawn(move || {
            let started = Instant::now();
            let encoded = screenshot_image(&answer);
            drop(answer);
            let bytes = encoded.as_ref().map_or(0, Vec::len);
            let image =
                encoded.and_then(|encoded| oso_platform::image::decode(&encoded, width, height));
            let decoded = Decoded {
                page,
                id,
                image,
                bytes,
                took: started.elapsed(),
            };
            waker.send(UserEvent::Browser(Told::Shot(Box::new(decoded))));
        });
    if let Err(error) = spawned {
        log::warn!("no thread to decode a page's snapshot: {error}");
    }
}
