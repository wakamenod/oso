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
//!   scroll ("Find in a page") show in a snapshot taken after each of its answers, and the
//!   page's other colours, as the theme turns dark or light (ADR 0329), in one taken after.
//! - **Kept** only while a window shows the page: a page shown nowhere, or closed, drops it.
//! - **Warm** (ADR 0313, L4): a page shown, its view not hidden, is snapshot once it has been
//!   still for [`IDLE`] after a change oso can see: a load's end, the person's key, click or
//!   wheel on it, a scroll or edit by oso's command, an agent's act, a theme that turns dark or light, or a new size. A float that covers a page whose snapshot is warm, nothing
//!   changed since it was asked, hides the view at once over it, with no wait and no
//!   background; a fresh one is still asked, for what the page changed on its own, and
//!   replaces it when it comes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_browser::devtools::{CaptureFormat, MAX_ANSWER, Request, screenshot_image};
use oso_browser::{Cef, PageId};
use oso_core::buffer::BufferId;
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

/// How long a page is still, after a change, before its snapshot is warmed (ADR 0313).
const IDLE: Duration = Duration::from_secs(1);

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
    /// Whether the theme was dark, as the last frame had it: what the page was told (ADR 0329).
    dark: Option<bool>,
    /// When oso last saw the page change: a load ended, the person's input reached it, its
    /// view took another size, a find marked or scrolled it, or the theme turned dark or light.
    touched: Option<Instant>,
    /// The view's size, as the last frame had it.
    size: Option<[u32; 2]>,
    /// When the last snapshot was asked for, and the view's size then.
    last_asked: Option<(Instant, [u32; 2])>,
    /// When the snapshot in `image` was asked for, and the view's size then.
    taken: Option<(Instant, [u32; 2])>,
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

    /// A load of the page ended: a snapshot shown elsewhere is taken again, and a warm one
    /// once the page is still.
    pub(super) fn loaded(&mut self) {
        self.stale = true;
        self.touch();
    }

    /// The person's input reached the page, or oso changed it: the warm snapshot is old.
    pub(super) fn touch(&mut self) {
        self.touched = Some(Instant::now());
    }

    /// Whether the snapshot shows the page as it is, as far as oso can see: asked for after
    /// the last change, `wheeled` too, at the view's `size`.
    fn is_warm(&self, size: [u32; 2], wheeled: Option<Instant>) -> bool {
        self.image.is_some()
            && self.taken.is_some_and(|(at, taken)| {
                taken == size && after(at, self.touched) && after(at, wheeled)
            })
    }

    /// When a warm snapshot is to be asked for, if one is: [`IDLE`] after the last change no
    /// snapshot was asked after, while the view shows and none is awaited.
    fn warms_at(&self, wheeled: Option<Instant>) -> Option<Instant> {
        let changed = self.touched.max(wheeled)?;
        let asked = self.last_asked.is_some_and(|(at, _)| at > changed);
        (!asked && !self.hidden && !self.covered && self.asked.is_none()).then_some(changed + IDLE)
    }

    /// The frame shows the view at `size`: another size is a change.
    fn sized(&mut self, size: [u32; 2]) {
        if self.size != Some(size) {
            self.size = Some(size);
            self.touch();
        }
    }

    /// The frame was drawn in a `dark` theme, or a light one. True if the last one was not: the
    /// page takes its other colours once this event is handled, so its snapshot is taken again
    /// from the next frame on, a covered page's and one shown elsewhere too (ADR 0329).
    fn themed(&mut self, dark: bool) -> bool {
        let turned = self.dark.replace(dark).is_some_and(|was| was != dark);
        if turned {
            self.changed();
            self.stale = true;
        }
        turned
    }

    /// Asks CEF for a snapshot of the page `id`, at the view's `size`; false if none can come.
    fn ask(&mut self, cef: &Cef, id: PageId, size: [u32; 2]) -> bool {
        let Some(asked) = cef.devtools(
            id,
            Request::Capture(CaptureFormat::Jpeg(QUALITY)),
            MAX_ANSWER,
        ) else {
            return false;
        };
        let now = Instant::now();
        self.asked = Some((asked, now));
        self.last_asked = Some((now, size));
        true
    }

    /// oso changed the page ("Find in a page"): under a float covering it, the snapshot is
    /// taken again at the next frame, once none is awaited; and a warm snapshot is old, also
    /// while the page shows live, its find on the echo row (ADR 0315, Q7).
    pub(super) fn changed(&mut self) {
        self.touch();
        self.again |= self.covered;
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
    /// is asked for a snapshot, and its view hidden at once over a warm one; one no longer
    /// covered shows its view again.
    pub(in crate::app) fn pages_covered(&mut self, covered: &[WindowId]) {
        let wheeled = self.page_wheeled();
        let dark = self.view.as_ref().is_some_and(|view| view.dark);
        let mut redraw = false;
        {
            let mut engine = self.browser.engine.borrow_mut();
            let engine = &mut *engine;
            let Some(cef) = &engine.cef else {
                return;
            };
            for page in (engine.pages.iter_mut()).filter(|page| page.failure.is_none()) {
                let (Some(id), Some(view), Some([_, _, width, height])) =
                    (page.id, &page.view, page.frame())
                else {
                    continue;
                };
                let Some(window) = page.window() else {
                    continue;
                };
                let size = [width, height];
                let elsewhere = (self.editor.windows())
                    .any(|other| other.buffer() == page.buffer && other.id() != window);
                let shot = &mut page.shot;
                shot.sized(size);
                let was_covered = shot.covered;
                shot.covered = covered.contains(&window);
                // A float over a warm snapshot needs no wait (ADR 0313, L4).
                if shot.covered && !was_covered && !shot.hidden && shot.is_warm(size, wheeled) {
                    log::debug!("a float shows over the browser's page {id:?}'s warm snapshot");
                    view.set_hidden(true);
                    shot.hidden = true;
                    // A fresh one still comes, for what the page changed on its own.
                    shot.again = true;
                    redraw = true;
                }
                shot.stale |= elsewhere && !shot.elsewhere;
                shot.elsewhere = elsewhere;
                let for_elsewhere = elsewhere && (shot.image.is_none() || shot.stale);
                let fresh = !shot.hidden || shot.again;
                if (shot.covered || for_elsewhere) && fresh && shot.asked.is_none() {
                    shot.again = false;
                    if !shot.ask(cef, id, size) && shot.covered && !shot.hidden {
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
                // After this frame's own asks, which show the page in the colours before.
                redraw |= shot.themed(dark);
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
            let asked_at = page.shot.asked.take().map(|(_, at)| at);
            let waited = asked_at.map(|at| at.elapsed());
            log::info!(
                "the browser's page {:?} gave a snapshot of {} bytes {waited:?} after it was asked, read and decoded in {:?}",
                decoded.page,
                decoded.bytes,
                decoded.took,
            );
            if let Some(rgba) = decoded.image {
                page.shot.stale = false;
                page.shot.taken = (page.shot.last_asked).filter(|(at, _)| Some(*at) == asked_at);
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
    /// the page's background, a snapshot awaited past [`GIVE_UP`] is no longer, and a page
    /// still for [`IDLE`] is asked for a warm one.
    pub(in crate::app) fn page_shots_due(&mut self) {
        self.warm_page_shots();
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
        let wheeled = self.page_wheeled();
        let engine = self.browser.engine.borrow();
        let awaited = (engine.pages.iter()).filter_map(|page| {
            let (_, at) = page.shot.asked?;
            let waits = page.shot.covered && !page.shot.hidden;
            Some(at + if waits { WAIT } else { GIVE_UP })
        });
        let warms = (engine.pages.iter())
            .filter(|page| warms(page))
            .filter_map(|page| page.shot.warms_at(wheeled));
        awaited.chain(warms).min()
    }

    /// Asks each page still for [`IDLE`] since it last changed for a warm snapshot.
    fn warm_page_shots(&mut self) {
        let wheeled = self.page_wheeled();
        let now = Instant::now();
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        let (Some(cef), true) = (&engine.cef, engine.ready) else {
            return;
        };
        for page in (engine.pages.iter_mut()).filter(|page| warms(page)) {
            let (Some(id), Some([_, _, width, height])) = (page.id, page.frame()) else {
                continue;
            };
            if page.shot.warms_at(wheeled).is_some_and(|at| at <= now) {
                log::debug!("the browser's page {id:?} is still: its snapshot is warmed");
                page.shot.ask(cef, id, [width, height]);
            }
        }
    }

    /// The person's key, click or wheel came while the selected window shows a page: its warm
    /// snapshot is old, and is taken again once the page is still.
    pub(super) fn touch_selected_page(&self) {
        let (window, buffer) = self.editor.current();
        if !buffer.is_page() {
            return;
        }
        let Ok(mut engine) = self.browser.engine.try_borrow_mut() else {
            return;
        };
        let shown = (engine.pages.iter_mut())
            .find(|page| page.buffer == window.buffer() && page.covers(window.id()));
        if let Some(page) = shown {
            page.shot.touch();
        }
    }

    /// oso's own command scrolls `buffer`'s page or edits in it, or an agent acts on it: its
    /// warm snapshot is old.
    pub(super) fn touch_page(&self, buffer: BufferId) {
        let Ok(mut engine) = self.browser.engine.try_borrow_mut() else {
            return;
        };
        for page in (engine.pages.iter_mut()).filter(|page| page.buffer == buffer) {
            page.shot.touch();
        }
    }

    /// When the wheel last scrolled over a page's view, which tells oso nothing.
    fn page_wheeled(&self) -> Option<Instant> {
        (self.view.as_ref()).and_then(|view| view.window.child_wheeled())
    }
}

/// Whether `page`'s snapshot is kept warm: its view shows, in a window, while it is not
/// loading, which ends with a change anyway, and has not failed, which hides it.
fn warms(page: &super::pages::Page) -> bool {
    page.view.is_some()
        && page.window().is_some()
        && !page.gone
        && page.loading.is_none()
        && page.failure.is_none()
}

/// After `changed`, if anything changed: whether `at` came after it.
fn after(at: Instant, changed: Option<Instant>) -> bool {
    changed.is_none_or(|changed| at > changed)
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use oso_render::PaneImage;

    use super::{IDLE, Shot};

    const SIZE: [u32; 2] = [800, 600];

    /// A shot whose snapshot was asked for at `asked`, at [`SIZE`], and came.
    fn taken_at(asked: Instant) -> Shot {
        Shot {
            image: Some(PaneImage {
                id: 1,
                version: 1,
                keep: false,
                width: 1,
                height: 1,
                pixels: Arc::from(vec![0; 4]),
            }),
            last_asked: Some((asked, SIZE)),
            taken: Some((asked, SIZE)),
            size: Some(SIZE),
            ..Shot::default()
        }
    }

    #[test]
    fn a_snapshot_is_warm_until_the_page_changes_or_takes_another_size() {
        let now = Instant::now();
        let mut shot = taken_at(now);
        shot.touched = now.checked_sub(Duration::from_secs(2));
        assert!(shot.is_warm(SIZE, None));
        // The wheel over a page, a key or click on it, or a load's end, after it was asked.
        assert!(!shot.is_warm(SIZE, Some(now + Duration::from_millis(1))));
        assert!(!shot.is_warm([801, 600], None));
        shot.touched = Some(now + Duration::from_millis(1));
        assert!(!shot.is_warm(SIZE, None));
        assert!(!Shot::default().is_warm(SIZE, None));
    }

    #[test]
    fn a_theme_that_turns_dark_or_light_makes_a_snapshot_old_and_another_of_its_kind_does_not() {
        let now = Instant::now();
        let mut shot = taken_at(now);
        // The first frame's theme is the one the page opened in.
        assert!(!shot.themed(true));
        assert!(!shot.themed(true));
        assert!(shot.is_warm(SIZE, None));
        assert!(!shot.stale && !shot.again);
        assert!(shot.themed(false));
        assert!(!shot.is_warm(SIZE, None));
        assert!(
            shot.stale,
            "another window's picture of the page is old too"
        );
        assert!(!shot.again, "nothing covers the view");
        // Under a float, as `load-theme`'s list, it is taken again while the view is hidden.
        shot.covered = true;
        shot.hidden = true;
        assert!(shot.themed(true));
        assert!(shot.again);
    }

    #[test]
    fn a_page_still_for_a_second_after_a_change_is_asked_once_for_a_warm_snapshot() {
        let now = Instant::now();
        let mut shot = Shot::default();
        // Nothing changed that oso saw: nothing to warm.
        assert_eq!(shot.warms_at(None), None);
        shot.touched = Some(now);
        assert_eq!(shot.warms_at(None), Some(now + IDLE));
        // Asked after the change: not again, until the next change.
        shot.last_asked = Some((now + IDLE, SIZE));
        assert_eq!(shot.warms_at(None), None);
        let wheeled = now + IDLE + Duration::from_millis(5);
        assert_eq!(shot.warms_at(Some(wheeled)), Some(wheeled + IDLE));
        // Not while a float covers the view, or a snapshot is awaited.
        shot.covered = true;
        assert_eq!(shot.warms_at(Some(wheeled)), None);
        shot.covered = false;
        shot.asked = Some((1, now));
        assert_eq!(shot.warms_at(Some(wheeled)), None);
    }

    /// A find that marks or scrolls the page makes a warm snapshot old, and takes the snapshot
    /// again only under a float, not while its prompt is on the echo row (ADR 0315, Q7).
    #[test]
    fn a_find_s_change_is_a_change_and_takes_the_snapshot_again_only_under_a_float() {
        let now = Instant::now();
        let mut shot = taken_at(now);
        shot.touched = now.checked_sub(Duration::from_secs(2));
        shot.changed();
        assert!(!shot.is_warm(SIZE, None));
        assert!(!shot.again, "the page shows live");
        shot.covered = true;
        shot.changed();
        assert!(shot.again);
    }

    #[test]
    fn another_size_is_a_change() {
        let mut shot = Shot::default();
        shot.sized(SIZE);
        let first = shot.touched;
        assert!(first.is_some());
        shot.sized(SIZE);
        assert_eq!(shot.touched, first);
        shot.sized([400, 600]);
        assert!(shot.touched >= first);
    }
}
