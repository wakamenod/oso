//! The picture viewer's picture (ADR 0325): what the float that shows one draws, as a tiled window
//! that shows an image-mode buffer does, but centred and at most a picture's pixel to a logical
//! pixel; and its neighbours, decoded ahead (`beside`).
//!
//! Must not depend on: which pictures the viewer turns through, or how; it is told the files.
//!
//! - Turned to a picture whose pixels are still to come, the float goes on showing the one before,
//!   so that it never shows nothing in between. Why one cannot be shown is said at once.

use std::path::PathBuf;
use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FloatFamily, PixelGrid};
use oso_core::window::WindowId;
use oso_render::{PaneImage, Shown};
use oso_view::client::{Answer, Ask};

use super::super::beside::{Beside, box_of};
use super::super::cache::{Key, Pixels};
use super::{Images, whole};
use crate::app::App;
use crate::app::draw::{ImageDrawn, ImageShows, picture_cells};

/// What the viewer's float shows beside its view.
#[derive(Default)]
pub(super) struct Viewed {
    /// The pictures beside the one shown.
    pub(super) beside: Beside,
    /// The room the float gives a picture and the most times its size it shows at, while its
    /// picture is there or is not coming: then those beside it are asked for.
    ready: Option<((u32, u32), f64)>,
    /// What it showed last.
    last: Option<(PaneImage, Shown)>,
}

/// The cells the viewer's float gives its picture, if `window` is the float's and it shows.
pub(super) fn text(editor: &Editor, window: WindowId) -> Option<CellRect> {
    if editor.buffer_float_family() != FloatFamily::Picture || editor.window().id() != window {
        return None;
    }
    Some(picture_cells(editor.buffer_float_layout()?.inner))
}

impl App {
    /// Before a frame: what the viewer's float shows on `grid`, if it shows, into `out`, and what
    /// its view needs into `asks`.
    pub(super) fn float_draw(
        &mut self,
        grid: PixelGrid,
        now: Instant,
        out: &mut Vec<ImageDrawn>,
        asks: &mut Vec<(u64, PathBuf, Ask)>,
    ) {
        self.images.float.ready = None;
        let (window, buffer) = self.editor.current();
        let (window, id) = (window.id(), window.buffer());
        let shown = text(&self.editor, window).filter(|_| buffer.is_image());
        let (Some(text), Some(path)) = (shown, buffer.path()) else {
            // Hidden under a prompt, it comes back as it was; closed, nothing is kept.
            if self.editor.buffer_float_family() != FloatFamily::Picture {
                self.images.float = Viewed::default();
            }
            return;
        };
        let most = (self.view.as_ref()).map_or(1.0, |view| view.window.scale_factor());
        let rect = grid.rect(text);
        let area = (whole(rect.width), whole(rect.height));
        let pair = (window, id, buffer.revision());
        let path = path.to_path_buf();
        let (shows, ask) = self.images.draw_float(pair, &path, (area, most), now);
        asks.extend(ask.map(|(slot, ask)| (slot, path, ask)));
        out.push(ImageDrawn {
            window,
            shows,
            float: true,
        });
    }
}

impl Images {
    /// The viewer shows the first of `paths`, and may turn to the others next: they are read and
    /// decoded ahead, in their order. None, as it closed, and what was read of them is let go of,
    /// with what it showed last, so that another opened before a frame does not start with that.
    pub(in crate::app) fn view_beside(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            self.float = Viewed::default();
            return;
        }
        self.float.beside.want(paths, &mut self.next_slot);
    }

    /// What to ask of the pictures beside the viewer's, once its own is there.
    pub(super) fn beside_ask(&mut self) -> Option<(u64, PathBuf, Ask)> {
        let (area, most) = self.float.ready?;
        self.float.beside.next_ask(area, most)
    }

    /// The view of `pair`, the viewer's window and its buffer at its revision, the file at `path`,
    /// as [`Images::draw_view`] draws one, in `area` and at most `most` times its size, with what
    /// was read of the file ahead.
    fn draw_float(
        &mut self,
        pair: (WindowId, BufferId, u64),
        path: &std::path::Path,
        (area, most): ((u32, u32), f64),
        now: Instant,
    ) -> (ImageShows, Option<(u64, Ask)>) {
        let (window, buffer, revision) = pair;
        let frame = self.animations.frame(buffer, revision);
        let at = self.view_at(window, buffer, revision);
        let view = &mut self.views[at];
        (view.centred, view.transform.most) = (true, most);
        let known = self.float.beside.info(path);
        if let Some(info) = known.filter(|_| view.info.is_none() && !view.waiting) {
            let answer = Answer::Info {
                format: info.format,
                width: info.width,
                height: info.height,
                frames: info.frames,
                orientation: info.orientation,
            };
            view.answered(answer, 0);
        }
        let first = self.views[at]
            .info
            .and_then(|info| box_of(info, area, most));
        if let Some(asked) = first.filter(|_| frame == 0) {
            let key = Key {
                buffer,
                revision,
                asked,
                frame: 0,
            };
            if !self.cache.holds(key)
                && let Some(pixels) = self.float.beside.pixels(path, asked)
            {
                self.cache.put(key, pixels);
            }
        }
        let (shows, ask) = self.draw_view(pair, area, frame, now);
        let view = &self.views[at];
        if let (Some(info), Some((asked, 0)), Some(picture)) =
            (view.info, view.shown_key, &view.picture)
            && Some(asked) == first
        {
            let pixels = Pixels {
                width: picture.width,
                height: picture.height,
                rgba: std::sync::Arc::clone(&picture.pixels),
                delay_ms: view.frame.map_or(0, |(_, delay_ms)| delay_ms),
            };
            self.float.beside.keep(path, info, asked, pixels);
        }
        let waits = view.picture.is_none() && view.stopped.is_none();
        if !waits {
            self.float.ready = Some((area, most));
        }
        let shows = match (shows, &self.float.last) {
            (ImageShows::Line(_), Some((picture, shown))) if waits => {
                ImageShows::Picture(picture.clone(), *shown, Vec::new(), None)
            }
            (shows, _) => shows,
        };
        self.float.last = match &shows {
            ImageShows::Picture(picture, shown, ..) => Some((picture.clone(), *shown)),
            ImageShows::Line(_) => None,
        };
        (shows, ask)
    }
}
