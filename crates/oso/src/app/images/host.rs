//! Pictures in image-mode on Unix (ADR 0231, steps 4a to 4d): each tiled window that shows an
//! image-mode buffer draws the picture the view helper decodes, as large, turned, flipped and
//! scrolled as image-mode's keys asked, or one line that says why it does not; of an animation,
//! the frame its buffer's animation shows, which its modeline counts, `[2/12]`.
//!
//! Must not depend on: a decoder, or anything that blocks the UI thread. The helper is found and
//! each file opened on a thread of its own, oso-view-open, which hands the file to the viewer,
//! whose thread drives the helper. What a view asks and shows is `view`'s.
//!
//! - A view is a (window, buffer) pair. It probes its file first, then asks for the picture
//!   scaled down to fit the window's text area in device pixels, never up, as Emacs's
//!   `image-auto-resize` set to t does. A window whose size changed asks again once it has kept
//!   its new size for a second; a key that changed the view asks at once.
//! - A load of the buffer, a revert among them, starts its views again: the file may have
//!   changed.
//! - A view not shown in a frame lets go of its pixels; one whose window or buffer is gone is
//!   dropped. An animation no window shows stops.
//! - An animation's next frame is due on a deadline of the event loop; each view of its buffer
//!   then asks for it, and the animation goes on once one has shown it (`animation`). An
//!   animation all of whose seen views stopped, as on a failed frame, stops.
//! - Decoded pixels are kept within one budget (`cache`): a view takes its picture from there
//!   when it holds it, and asks the helper nothing. A played animation whose frames fit is
//!   decoded ahead into it (`prefetch`).
//! - The pictures windows draw in one frame come to at most [`SHOWN_BUDGET`], in window order;
//!   one past it shows [`TOO_MANY`] until room frees.
//! - Each picture a view is given has the version the cache gave its pixels, from one counter:
//!   the same pixels shown again keep it, so the renderer may use a texture it kept, and it
//!   never takes other pixels for one.
//! - Opening a picture's file runs nothing of the file's: the helper reads its bytes in its
//!   sandbox. Off macOS no helper starts, and a view says that pictures are not shown there yet.
//! - A PDF buffer's windows have views of their own (`pdfs`, step 5b), which share the cache,
//!   the budget and the opener; the opener hands their files to a helper in its PDF role.

use std::path::PathBuf;
use std::sync::Arc;
#[cfg(target_os = "macos")]
use std::sync::mpsc::Sender;
use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::editor::{ImageChange, ImageRequest};
use oso_core::frame::PixelGrid;
use oso_core::window::WindowId;
use oso_view::client::{Answer, Ask};

use super::super::App;
use super::super::draw::{ImageDrawn, ImageShows};
use super::animation::{Animations, TOO_BIG};
use super::cache::{Cache, Key, Pixels};
use super::pages::PdfView;
use super::prefetch::{Prefetch, Prefetches, fits};
use super::transform::Room;
use super::view::View;

mod agents;
mod opener;
mod pdfs;
mod places;

#[cfg(target_os = "macos")]
use opener::Open;
use opener::{SharedViewer, lock};

/// The bytes of the pictures windows draw in one frame.
const SHOWN_BUDGET: u64 = 256 << 20;

/// What a window shows whose picture would pass [`SHOWN_BUDGET`].
const TOO_MANY: &str = "Too many pictures are shown at once: this one waits for room.";

/// Why a request never reached the helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(target_os = "macos"),
    expect(dead_code, reason = "no helper starts off macOS")
)]
pub enum NotAsked {
    /// No helper beside oso's executable.
    NoHelper,
    /// The file could not be opened, or is not a regular file.
    Unreadable,
}

/// The pictures' views and the thread that opens their files.
#[derive(Default)]
pub(in crate::app) struct Images {
    /// The opener's queue, once its thread has started.
    #[cfg(target_os = "macos")]
    opener: Option<Sender<Open>>,
    /// The viewer, once the opener found the helper and started it.
    viewer: SharedViewer,
    views: Vec<View>,
    /// The PDFs' views (step 5b), and their registers and saved places (step 5c-2).
    pdfs: Vec<PdfView>,
    kept: places::Kept,
    next_slot: u64,
    /// Each buffer's animation, of those views showed with more than one frame.
    animations: Animations,
    /// The decoded pixels kept.
    cache: Cache,
    /// The animations decoded ahead.
    prefetches: Prefetches,
}

fn not_asked_line(not_asked: NotAsked) -> &'static str {
    match not_asked {
        NotAsked::NoHelper => "Pictures are not shown: there is no view helper beside oso.",
        NotAsked::Unreadable => "The picture's file could not be opened.",
    }
}

/// The line a view shows where no helper runs.
#[cfg(not(target_os = "macos"))]
const NOT_HERE: &str = if cfg!(target_os = "linux") {
    "Images are not yet shown on Linux."
} else {
    "Images are not yet shown on this system."
};

impl Images {
    fn view_mut(&mut self, slot: u64) -> Option<&mut View> {
        self.views.iter_mut().find(|view| view.slot == slot)
    }

    /// When a view asks again to fit its window's new size, the earliest.
    fn refit_at(&self) -> Option<Instant> {
        let pictures = self.views.iter().filter_map(View::refit_at).min();
        pictures.into_iter().chain(self.pdf_refit_at()).min()
    }
}

impl App {
    /// Carries out what image-mode's keys asked since the last event, each on its window's view
    /// as the last frame laid the window out, and says why one could not be.
    pub(in crate::app) fn sync_images(&mut self) {
        let requests = self.take_view_requests();
        if requests.is_empty() {
            self.sync_pdf_search();
            return self.sync_pdf_occur();
        }
        let grid = self
            .view
            .as_ref()
            .map(|view| view.render_state.pixel_grid());
        use ImageChange::{Animate, Frame, FrameNumber, Speed};
        let now = Instant::now();
        for ImageRequest {
            window,
            buffer,
            change,
        } in requests
        {
            if let Animate | Frame(_) | FrameNumber(_) | Speed(_) = change {
                // Nothing changes before the file's header is read.
                if let Some((info, view)) = self.images.info(buffer) {
                    let key = (buffer, view.revision, info.frames);
                    if let Some(said) = self.images.animations.change(key, change, now) {
                        self.editor.message(said);
                    }
                    let path = self.editor.buffer(buffer).and_then(|buffer| buffer.path());
                    let path = path.map(std::path::Path::to_path_buf);
                    self.images.decode_ahead(buffer, path);
                }
                continue;
            }
            let regions = self
                .editor
                .frame()
                .windows()
                .iter()
                .find(|(id, _)| *id == window);
            let (Some(grid), Some((_, regions))) = (grid, regions) else {
                continue;
            };
            let Some(revision) = self.editor.buffer(buffer).map(|buffer| buffer.revision()) else {
                continue;
            };
            let rect = grid.rect(regions.text);
            let (origin, cell) = (grid.cell(0, 0), grid.cell(1, 1));
            let room = Room {
                area: (whole(rect.width), whole(rect.height)),
                cell: (whole(cell[0] - origin[0]), whole(cell[1] - origin[1])),
            };
            let view = self.images.view_for(window, buffer, revision);
            if let Err(why) = view.change(change, room) {
                self.editor.message(why);
            }
        }
        self.note_frames();
        self.request_redraw();
    }

    /// Says in each animated buffer's modeline which frame shows, where it changed.
    fn note_frames(&mut self) {
        for animation in self.images.animations.iter() {
            let note = animation.note();
            let buffer = self.editor.buffer(animation.buffer);
            if buffer.is_some_and(|buffer| buffer.mode_note() != note) {
                self.editor.set_mode_note(animation.buffer, note);
            }
        }
    }

    /// Before a frame: each tiled window that shows an image-mode buffer, and what it shows,
    /// into `out`, asking for what its views need.
    pub(in crate::app) fn image_draws(&mut self, grid: PixelGrid, out: &mut Vec<ImageDrawn>) {
        out.clear();
        let now = Instant::now();
        let behind = self.editor.preview_behind();
        let mut asks = Vec::new();
        for view in &mut self.images.views {
            view.seen = false;
        }
        self.images.cache.next_frame();
        for (window, regions) in self.editor.frame().windows() {
            let Some(own) = self.editor.windows().find(|shown| shown.id() == *window) else {
                continue;
            };
            let buffer_id = match behind {
                Some((previewed, buffer)) if previewed == *window => buffer,
                _ => own.buffer(),
            };
            let Some(buffer) = self.editor.buffer(buffer_id) else {
                continue;
            };
            let pdf = buffer.is_pdf();
            if !buffer.is_image() && !pdf {
                continue;
            }
            let shows = match (buffer.path(), buffer.loading()) {
                (Some(path), None) => {
                    let rect = grid.rect(regions.text);
                    let area = (whole(rect.width), whole(rect.height));
                    let revision = buffer.revision();
                    let pair = (*window, buffer_id, revision);
                    let (shows, ask) = if pdf {
                        self.images.draw_pdf(pair, path, area, now)
                    } else {
                        let frame = self.images.animations.frame(buffer_id, revision);
                        self.images.draw_view(pair, area, frame, now)
                    };
                    if let Some((slot, ask)) = ask {
                        asks.push((slot, path.to_path_buf(), ask));
                    }
                    shows
                }
                _ => ImageShows::Line(String::new()),
            };
            out.push(ImageDrawn {
                window: *window,
                shows,
            });
        }
        within_budget(out, SHOWN_BUDGET);
        self.images.forget_unseen(&self.editor);
        // A frame taken from the cache shows now, with no answer to come: an animation that
        // awaits it goes on.
        self.frames_shown(now);
        let Images {
            prefetches, cache, ..
        } = &mut self.images;
        asks.extend(prefetches.next_ask(cache));
        for (slot, path, ask) in asks {
            self.ask_image(slot, path, ask);
        }
        self.note_pdfs();
    }

    /// Sends one view's request to the opener, or stops the view where none can be sent.
    fn ask_image(&mut self, slot: u64, path: PathBuf, ask: Ask) {
        let pdf = self.images.is_pdf_slot(slot);
        #[cfg(target_os = "macos")]
        let line = (!self.images.send(
            Open {
                slot,
                path,
                ask,
                pdf,
            },
            &self.waker,
        ))
        .then_some("Pictures are not shown: no thread could open the file.");
        #[cfg(not(target_os = "macos"))]
        let line = {
            let _ = (path, ask);
            Some(if pdf { pdfs::PDF_NOT_HERE } else { NOT_HERE })
        };
        if let Some(line) = line {
            self.images.stop(slot, line);
        }
    }

    /// Takes in the viewer's answers, and draws a frame for them.
    pub(in crate::app) fn viewed(&mut self) {
        let viewers = lock(&self.images.viewer).clone();
        let answers = viewers.iter().flatten().flat_map(|viewer| viewer.take());
        for (slot, answer) in answers.collect::<Vec<_>>() {
            self.images.answered(slot, answer);
        }
        self.frames_shown(Instant::now());
        self.note_pdfs();
        self.request_redraw();
    }

    /// Lets each animation go on whose awaited frame a window shows, and says in each animated
    /// buffer's modeline which frame shows.
    fn frames_shown(&mut self, now: Instant) {
        for still in self.images.animate_shown(now) {
            self.editor.set_mode_note(still, String::new());
        }
        self.note_frames();
    }

    /// When an animation's next frame is due, the earliest.
    pub(in crate::app) fn image_frame_deadline(&self) -> Option<Instant> {
        self.images.animations.due()
    }

    /// Shows each animation's frame that is due, asking a frame for it.
    pub(in crate::app) fn image_frame_due(&mut self) {
        let now = Instant::now();
        if self.image_frame_deadline().is_none_or(|due| due > now) {
            return;
        }
        let (_, stopped) = self.images.animations.tick(now);
        if stopped {
            self.editor.message(TOO_BIG);
        }
        // A window may show the frame already, as the first one played does.
        self.frames_shown(now);
        self.request_redraw();
    }

    /// A request that never reached the helper.
    pub(in crate::app) fn not_viewed(&mut self, slot: u64, not_asked: NotAsked) {
        let line = if self.images.is_pdf_slot(slot) {
            pdfs::pdf_not_asked_line(not_asked)
        } else {
            not_asked_line(not_asked)
        };
        self.images.stop(slot, line);
        self.request_redraw();
    }

    /// When a window whose size changed asks for its picture again.
    pub(in crate::app) fn image_refit_deadline(&self) -> Option<Instant> {
        self.images.refit_at()
    }

    /// Draws a frame once a window's new size has settled, for its picture to be asked again.
    pub(in crate::app) fn image_refit_due(&mut self) {
        if self
            .image_refit_deadline()
            .is_some_and(|deadline| deadline <= Instant::now())
        {
            self.request_redraw();
        }
    }
}

impl Images {
    /// Makes an animation for each buffer a view read more than one frame of, and lets each
    /// animation that awaits a frame go on if a view of its buffer shows that frame. Returns the
    /// buffers whose animation it forgot, as their file has one frame now.
    fn animate_shown(&mut self, now: Instant) -> Vec<BufferId> {
        let mut stills = Vec::new();
        for view in &self.views {
            match view.info {
                Some(info) if info.frames > 1 => {
                    self.animations.get(view.buffer, view.revision, info.frames);
                }
                Some(_) if self.animations.forget(view.buffer) => stills.push(view.buffer),
                _ => {}
            }
        }
        let views = &self.views;
        self.animations.showed(now, |buffer, frame| {
            views
                .iter()
                .filter(|view| view.buffer == buffer && view.picture.is_some())
                .find_map(|view| view.frame.filter(|(shown, _)| *shown == frame))
                .map(|(_, delay_ms)| delay_ms)
        });
        stills
    }

    /// `window`'s view of `buffer`, made, or started again if the buffer loaded since.
    fn view_for(&mut self, window: WindowId, buffer: BufferId, revision: u64) -> &mut View {
        let at = self.view_at(window, buffer, revision);
        &mut self.views[at]
    }

    /// Where `window`'s view of `buffer` is, made, or started again if the buffer loaded since.
    fn view_at(&mut self, window: WindowId, buffer: BufferId, revision: u64) -> usize {
        let at = self
            .views
            .iter()
            .position(|view| view.window == window && view.buffer == buffer);
        let slot = self.next_slot;
        match at {
            Some(at) if self.views[at].revision == revision => at,
            Some(at) => {
                self.next_slot += 1;
                self.views[at] = View::new(window, buffer, slot, revision);
                at
            }
            None => {
                self.next_slot += 1;
                self.views.push(View::new(window, buffer, slot, revision));
                self.views.len() - 1
            }
        }
    }

    /// The view of `pair`, a window and a buffer at its revision, in the frame being made,
    /// whose text area is `area` and whose buffer's animation shows `frame`: what it shows, its
    /// picture taken from the cache if the cache holds the one it would ask for, and else what
    /// to ask, with its slot.
    fn draw_view(
        &mut self,
        (window, buffer, revision): (WindowId, BufferId, u64),
        area: (u32, u32),
        frame: u32,
        now: Instant,
    ) -> (ImageShows, Option<(u64, Ask)>) {
        let at = self.view_at(window, buffer, revision);
        let Self { views, cache, .. } = self;
        let view = &mut views[at];
        view.seen = true;
        let mut ask = view.next_ask(area, frame, now);
        if let Some(Ask::Decode {
            max_width,
            max_height,
            frame,
        }) = ask
        {
            let key = Key {
                buffer,
                revision,
                asked: (max_width, max_height),
                frame,
            };
            if let Some((pixels, version)) = cache.get(key) {
                let answer = Answer::Pixels {
                    width: pixels.width,
                    height: pixels.height,
                    frame,
                    delay_ms: pixels.delay_ms,
                    rgba: pixels.rgba,
                };
                view.answered(answer, version);
                ask = None;
            }
        }
        if let (Some((asked, frame)), Some(_)) = (view.shown_key, &view.picture) {
            cache.drawn(Key {
                buffer,
                revision,
                asked,
                frame,
            });
        }
        (view.shows(), ask.map(|ask| (view.slot, ask)))
    }

    /// Takes in the answer to the request of `slot`: a view's, whose pixels the cache keeps,
    /// or an animation's decoded ahead.
    fn answered(&mut self, slot: u64, answer: Answer) {
        if self.prefetches.owns(slot) {
            self.prefetches.answered(answer, &mut self.cache);
            return;
        }
        if self.is_pdf_slot(slot) {
            self.pdf_answered(slot, answer);
            return;
        }
        let Some(view) = self.views.iter_mut().find(|view| view.slot == slot) else {
            return;
        };
        let version = if let (
            Answer::Pixels {
                width,
                height,
                frame,
                delay_ms,
                rgba,
            },
            Some(asked),
        ) = (&answer, view.asked)
        {
            let key = Key {
                buffer: view.buffer,
                revision: view.revision,
                asked,
                frame: *frame,
            };
            let pixels = Pixels {
                width: *width,
                height: *height,
                rgba: Arc::clone(rgba),
                delay_ms: *delay_ms,
            };
            self.cache.put(key, pixels)
        } else {
            self.cache.new_version()
        };
        view.answered(answer, version);
    }

    /// Decodes ahead the frames of `buffer`'s animation, whose file is at `path`, if it plays
    /// and they fit, at the size a seen window shows it.
    fn decode_ahead(&mut self, buffer: BufferId, path: Option<PathBuf>) {
        let Some(animation) = self.animations.of(buffer).filter(|each| each.playing()) else {
            return;
        };
        let frames = animation.frames;
        let shown = self.views.iter().find_map(|view| {
            let picture = view
                .picture
                .as_ref()
                .filter(|_| view.buffer == buffer && view.seen)?;
            Some((view.revision, view.asked?, (picture.width, picture.height)))
        });
        let (Some((revision, asked, size)), Some(path)) = (shown, path) else {
            return;
        };
        if fits(frames, size) {
            let slot = self.next_slot;
            self.next_slot += 1;
            let prefetch = Prefetch::new(slot, (buffer, revision), path, asked, frames);
            self.prefetches.start(prefetch);
        }
    }

    /// Lets go of the pixels of views not shown, and drops those whose window or buffer is
    /// gone.
    fn forget_unseen(&mut self, editor: &oso_core::editor::Editor) {
        self.forget_unseen_pdfs(editor);
        self.views.retain(|view| {
            editor.buffer(view.buffer).is_some()
                && editor.windows().any(|window| window.id() == view.window)
        });
        for view in self.views.iter_mut().filter(|view| !view.seen) {
            if view.picture.take().is_some() {
                view.asked = None;
            }
        }
        let views = &self.views;
        self.animations.keep(
            |buffer| editor.buffer(buffer).is_some(),
            |buffer| {
                let shows = |view: &&View| view.buffer == buffer && view.seen;
                views
                    .iter()
                    .filter(shows)
                    .any(|view| view.stopped.is_none())
            },
        );
        let current = |buffer| {
            editor
                .buffer(buffer)
                .map(oso_core::buffer::Buffer::revision)
        };
        self.cache.keep(current);
        self.prefetches.keep(current);
    }
}

/// Makes each picture in `out` past `budget` bytes, counted in window order, show [`TOO_MANY`].
fn within_budget(out: &mut [ImageDrawn], budget: u64) {
    let mut total: u64 = 0;
    for drawn in out {
        if let ImageShows::Picture(picture, ..) = &drawn.shows {
            let bytes = picture.pixels.len() as u64;
            if total + bytes > budget {
                drawn.shows = ImageShows::Line(TOO_MANY.into());
            } else {
                total += bytes;
            }
        }
    }
}

/// A length in device pixels, rounded, as a whole number of them.
fn whole(length: f32) -> u32 {
    let rounded = length.max(0.0).round();
    if rounded >= 4_294_967_295.0 {
        u32::MAX
    } else {
        // Checked above: whole, not negative and below `u32::MAX`.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked above"
        )]
        let whole = rounded as u32;
        whole
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    #[test]
    fn the_helper_starts_with_no_arguments_and_the_default_bounds() {
        let (args, bounds) = super::opener::launch(false);
        assert!(args.is_empty());
        assert_eq!(bounds, oso_view::client::Bounds::default());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_pdf_helper_starts_with_pdf_and_the_default_bounds() {
        let (args, bounds) = super::opener::launch(true);
        assert_eq!(args, [std::ffi::OsString::from("pdf")]);
        assert_eq!(bounds, oso_view::client::Bounds::default());
    }

    #[test]
    fn pictures_past_the_shown_budget_say_they_wait_for_room() {
        use oso_core::buffer::Buffer;
        use oso_core::editor::Editor;
        use oso_render::{PaneImage, Shown};

        use super::super::super::draw::{ImageDrawn, ImageShows};
        use super::{TOO_MANY, within_budget};

        let window = Editor::with_buffer(Buffer::from_text("a.png", ""))
            .window()
            .id();
        let shown = Shown {
            width: 1,
            height: 1,
            scroll: (0, 0),
            turns: 0,
            flipped: false,
            inset: (0, 0),
        };
        let picture = |id, bytes| ImageDrawn {
            window,
            shows: ImageShows::Picture(
                PaneImage {
                    id,
                    version: 1,
                    keep: false,
                    width: 1,
                    height: 1,
                    pixels: vec![0; bytes].into(),
                },
                shown,
                Vec::new(),
                None,
            ),
        };
        let mut out = vec![
            picture(1, 40),
            ImageDrawn {
                window,
                shows: ImageShows::Line("Decoding the picture…".into()),
            },
            picture(2, 50),
            picture(3, 20),
            picture(4, 1),
        ];
        within_budget(&mut out, 100);
        let lines: Vec<Option<&str>> = out
            .iter()
            .map(|drawn| match &drawn.shows {
                ImageShows::Line(line) => Some(line.as_str()),
                ImageShows::Picture(..) => None,
            })
            .collect();
        assert_eq!(
            lines,
            [
                None,
                Some("Decoding the picture…"),
                None,
                Some(TOO_MANY),
                None
            ],
            "in window order; a smaller one after it still fits"
        );
    }
}
