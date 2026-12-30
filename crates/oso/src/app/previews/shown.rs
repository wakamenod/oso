//! The chosen preview's picture below the list (ADR 0360, step 5): fitted to the window as an
//! inline image is, and faded while it is old.
//!
//! Must not depend on: a decoder, processes or the file system: `images` has the picture's file
//! read by the view helper, in its sandbox.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use oso_core::buffer::Mode;
use oso_core::display_map::Block;

use super::List;
use super::picture::{Drawing, Drawn, Folder, Id, Kind, On, Picture, Shows};
use crate::app::App;
use crate::app::draw::{Room, ThumbDrawn, block_key, room_of};
use crate::app::inline_images::InlineSize;

/// How far an old picture is faded: it shows at 40% of its strength (the author, 2026-12-25).
const OLD_FADED: f32 = 0.6;
/// The column a picture starts at, the rows' own.
const COLUMN: usize = 1;
/// What is said where there is only the view alone, or the light one.
const NO_WHOLE: &str = "There is no picture of the whole screen";
const NO_DARK: &str = "There is no dark picture";
/// And in a Compose list, where the code says what `android` draws.
const OWN_SIZE: &str = "`android` draws a Compose preview at its own size";
const ANNOTATE: &str = "For a dark Compose preview, put @PreviewLightDark above the function";
const FONT_SCALE: &str =
    "For a Compose preview with large text, put @PreviewFontScale above the function";
const NO_SIZE: &str =
    "On the Mac a text ignores its size setting: i shows the iPhone's look, then t";
const NO_IPHONE: &str = "A Compose preview is not drawn on an iPhone or iPad";
const NO_LANDSCAPE: &str = "Only an iPad is shown in landscape: m picks one";
const IPHONE_ONLY: &str =
    "The app does not build for the Mac: its previews show on the iPhone alone";
/// The least of the window's height a picture may take; past the window, it scrolls.
const LEAST: f32 = 0.4;

/// What to say where the kind `wanted` is not there and `given` takes its place.
fn lacks(wanted: Kind, given: Kind) -> Option<&'static str> {
    match (wanted.dark && !given.dark, wanted.whole && !given.whole) {
        (true, _) => Some(NO_DARK),
        (false, true) => Some(NO_WHOLE),
        (false, false) => None,
    }
}

impl List {
    /// The line that the picture stands below.
    fn under(&self) -> usize {
        (self.written.as_ref()).map_or(self.rows.len(), super::lines::Page::last)
    }
}

impl App {
    /// The drawing of the preview `key` gave `drawn`, in `folder`.
    pub(super) fn preview_drawn(&mut self, key: Id, drawn: Drawn, folder: Option<Arc<Folder>>) {
        let Some(list) = &mut self.previews.list else {
            return;
        };
        let (read, gone) = list.drawings.drew(key, drawn, folder);
        self.read_picture(read, gone);
    }

    /// The drawing of the preview `key` goes on, and gave the picture at `path`, to be checked.
    pub(super) fn preview_checks(&mut self, key: Id, path: PathBuf, folder: Arc<Folder>) {
        let list = self.previews.list.as_mut();
        if let Some((read, gone)) = list.and_then(|list| list.drawings.checks(key, path, folder)) {
            self.read_picture(Some(read), gone);
        }
    }

    fn read_picture(&mut self, read: Option<Picture>, gone: Vec<Picture>) {
        self.forget_pictures(gone);
        if let Some(picture) = read {
            self.want_inline(picture.owner, vec![picture.path]);
        }
    }

    pub(super) fn forget_pictures(&mut self, gone: Vec<Picture>) {
        for picture in gone {
            self.images.forget_inline(picture.owner);
        }
    }

    /// Before a frame: puts the chosen preview's new picture in the old one's place once it is
    /// decoded, and sets the block of the one that shows.
    pub(in crate::app) fn fit_preview(&mut self) {
        let (Some(view), Some(list)) = (self.view.as_ref(), self.previews.list.as_ref()) else {
            return;
        };
        let grid = view.render_state.pixel_grid();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a scale factor fits an f32"
        )]
        let scale = view.window.scale_factor() as f32;
        let (buffer, key) = (list.buffer, list.chosen());
        let Some(room) = room_of(&self.editor, grid, scale, buffer) else {
            return;
        };
        let rows = list.under();
        if let Some(key) = &key {
            self.take_coming(key, (room, rows));
            self.turn_shown(key, (room, rows));
        }
        let Some(list) = &mut self.previews.list else {
            return;
        };
        // The new one may have taken a reason's place.
        let rows = list.under();
        let picture = (key.as_ref())
            .and_then(|key| list.drawings.get(key))
            .and_then(super::picture::Drawing::shown);
        let block = picture.and_then(|picture| {
            let size = self.images.inline_size(picture.owner, &picture.seen());
            let InlineSize::Read { serial, size } = size else {
                return None;
            };
            let shown = fit(size, room, rows)?;
            self.images.fit_thumb(serial, shown);
            Some(Block {
                // The row that says what the picture is, or the last of a reason.
                line: rows,
                height: shown.1,
                key: block_key(serial, COLUMN),
            })
        });
        let now = (block, list.writes);
        if list.block != Some(now) {
            list.block = Some(now);
            self.editor
                .set_blocks(buffer, 0..usize::MAX, block.as_slice());
        }
    }

    /// Fits the new picture of `key`, so that it is decoded, and shows it once it is.
    fn take_coming(&mut self, key: &Id, (room, rows): (Room, usize)) {
        let Some(list) = &mut self.previews.list else {
            return;
        };
        let Some(coming) = list.drawings.get(key).and_then(|d| d.coming()).cloned() else {
            return;
        };
        let kind = coming.nearest(list.wants);
        let file = kind.file(&coming.path);
        let fitted = match self.images.inline_size(coming.owner, &file) {
            InlineSize::Unasked => return self.want_inline(coming.owner, vec![file]),
            InlineSize::Waiting => return,
            // The view alone may still be there.
            InlineSize::Failed if kind != Kind::default() => {
                if let Some(coming) = list.drawings.get_mut(key).and_then(Drawing::turned) {
                    coming.missing.push(kind);
                }
                return self.request_redraw();
            }
            InlineSize::Failed => None,
            // One of a single pixel is what a drawing that failed leaves.
            InlineSize::Read { size: (1, 1), .. } => None,
            InlineSize::Read { serial, size } => fit(size, room, rows).map(|fit| (serial, fit)),
        };
        let Some(drawing) = list.drawings.get_mut(key) else {
            return;
        };
        let gone: Vec<Picture> = match fitted {
            None => drawing.unreadable().into_iter().flatten().collect(),
            Some((serial, shown)) => {
                self.images.fit_thumb(serial, shown);
                if !self.images.inline_decoded(coming.owner, &file) {
                    return;
                }
                if let Some(coming) = drawing.turned() {
                    coming.kind = kind;
                }
                drawing.arrived().into_iter().collect()
            }
        };
        self.forget_pictures(gone);
        self.note_previews(false);
    }

    /// Turns the picture of `key` that shows to the kind the person wants, once that is decoded, so
    /// that nothing blinks between them.
    fn turn_shown(&mut self, key: &Id, (room, rows): (Room, usize)) {
        let Some(list) = &mut self.previews.list else {
            return;
        };
        let wanted = list.wants;
        let Some(shown) = (list.drawings.get_mut(key))
            .filter(|drawing| drawing.coming().is_none() && drawing.shown().is_some())
            .and_then(Drawing::turned)
            .filter(|shown| shown.kind != shown.nearest(wanted))
        else {
            return;
        };
        let kind = shown.nearest(wanted);
        let (owner, file) = (shown.owner, kind.file(&shown.path));
        match self.images.inline_size(owner, &file) {
            InlineSize::Unasked => return self.want_inline(owner, vec![file]),
            InlineSize::Waiting => return,
            InlineSize::Failed if kind != Kind::default() => {
                shown.missing.push(kind);
                if let Some(why) = lacks(kind, shown.nearest(wanted)) {
                    self.editor.echo(why);
                }
                return self.request_redraw();
            }
            InlineSize::Failed => {}
            InlineSize::Read { serial, size } => {
                if let Some(shown) = fit(size, room, rows) {
                    self.images.fit_thumb(serial, shown);
                }
                if !self.images.inline_decoded(owner, &file) {
                    return;
                }
            }
        }
        shown.kind = kind;
        self.note_previews(false);
    }

    /// Shows the list's previews dark, or light again; or, if not `dark`, the whole screen that the
    /// small ones stand on, or the views alone again.
    pub(super) fn turn_previews(&mut self, dark: bool) {
        let Some(list) = &mut self.previews.list else {
            return;
        };
        if (self.editor.buffer(list.of)).is_some_and(|file| file.mode() == Mode::Kotlin) {
            return self.editor.echo(if dark { ANNOTATE } else { OWN_SIZE });
        }
        let wants = &mut list.wants;
        let turned = if dark {
            &mut wants.dark
        } else {
            &mut wants.whole
        };
        *turned = !*turned;
        let (is_on, wants) = (*turned, *wants);
        let shown = (list.chosen())
            .and_then(|key| list.drawings.get(&key))
            .and_then(Drawing::shown);
        match shown {
            None if is_on && dark => self.editor.echo("The dark picture shows once it is drawn"),
            None if is_on => self.editor.echo("The whole screen shows once it is drawn"),
            Some(shown) if is_on => {
                if let Some(why) = lacks(wants, shown.nearest(wants)) {
                    self.editor.echo(why);
                }
            }
            _ => {}
        }
        self.request_redraw();
    }

    /// Whether `list`'s app builds for the iPhone and not for the Mac, as far as is known.
    pub(super) fn is_iphone_only(&self, list: &List) -> bool {
        let only = &self.previews.draws.iphone_only;
        (list.target.as_ref()).is_some_and(|target| only.contains(target))
    }

    /// Why the previews of `list` cannot be drawn on an iPhone, if so.
    pub(super) fn on_iphone(&self, list: &List) -> Result<(), &'static str> {
        if (self.editor.buffer(list.of)).is_some_and(|file| file.mode() == Mode::Kotlin) {
            return Err(NO_IPHONE);
        }
        self.drawn_for(list).map(|_| ())
    }

    /// Shows the list's previews as on an iPhone, or as on the Mac again. Each has its own pictures, and the
    /// chosen one is drawn if it has none of the code as it is.
    pub(super) fn turn_iphone(&mut self) {
        let Some(list) = &self.previews.list else {
            return;
        };
        if let Err(why) = self.on_iphone(list) {
            return self.editor.echo(why);
        }
        if self.is_iphone_only(list) {
            return self.editor.echo(IPHONE_ONLY);
        }
        let on = match list.on {
            On::Mac => On::IPhone,
            On::IPhone => On::Mac,
        };
        if let Some(list) = &mut self.previews.list {
            list.on = on;
        }
        self.draw_as_shown();
    }

    /// Shows the list's previews with the largest text size, or with the usual one again: as with the
    /// iPhone's look, each has its own pictures.
    pub(super) fn turn_text_size(&mut self) {
        let Some(list) = &self.previews.list else {
            return;
        };
        if (self.editor.buffer(list.of)).is_some_and(|file| file.mode() == Mode::Kotlin) {
            return self.editor.echo(FONT_SCALE);
        }
        if let Err(why) = self.drawn_for(list) {
            return self.editor.echo(why);
        }
        if list.on == On::Mac {
            return self.editor.echo(NO_SIZE);
        }
        if let Some(list) = &mut self.previews.list {
            list.large = !list.large;
        }
        self.draw_as_shown();
    }

    /// Shows the list's previews in landscape, or in portrait again, if they show on an iPad: as with the text
    /// size, each has its own pictures.
    pub(super) fn turn_landscape(&mut self) {
        let Some(list) = &self.previews.list else {
            return;
        };
        if let Err(why) = self.on_iphone(list) {
            return self.editor.echo(why);
        }
        let is_ipad = list.model.as_ref().is_some_and(|model| model.is_ipad);
        if list.on == On::Mac || !is_ipad {
            return self.editor.echo(NO_LANDSCAPE);
        }
        if let Some(list) = &mut self.previews.list {
            list.wide = !list.wide;
        }
        self.draw_as_shown();
    }

    /// The list is shown another way: ends a drawing for the way before, and draws the chosen preview if it
    /// has no picture this way of the code as it is.
    pub(super) fn draw_as_shown(&mut self) {
        let now = self.previews.list.as_ref().map(List::shown_as);
        let running = self.previews.draws.running.as_ref();
        if running.is_some_and(|running| Some(running.drawn_as) != now) {
            self.stop_drawing();
        }
        self.previews.draws.edited = None;
        self.preview_chosen();
        self.request_redraw();
    }

    /// The thumbnail of the chosen preview's picture that shows next, to be decoded before it does: a
    /// new one, or another kind of the one that shows.
    pub(in crate::app) fn coming_preview(&self) -> Option<u64> {
        let list = self.previews.list.as_ref()?;
        self.columns_of(list.buffer)?;
        let drawing = list.drawings.get(&list.chosen()?)?;
        let next = drawing.coming().or(drawing.shown())?;
        match self.images.inline_size(next.owner, &next.file(list.wants)) {
            InlineSize::Read { serial, .. } => Some(serial),
            _ => None,
        }
    }

    /// Fades the chosen preview's picture among `thumbs` while it is old.
    pub(in crate::app) fn fade_preview(&self, thumbs: &mut HashMap<u64, ThumbDrawn>) {
        let Some(list) = &self.previews.list else {
            return;
        };
        let drawing = (list.chosen()).and_then(|key| list.drawings.get(&key));
        let is_old = |shows| matches!(shows, Shows::Old | Shows::Stale | Shows::Failed(_));
        let Some(drawing) = drawing.filter(|d| is_old(d.shows(self.look(list)))) else {
            return;
        };
        let size = (drawing.shown()).map(|p| self.images.inline_size(p.owner, &p.seen()));
        if let Some(InlineSize::Read { serial, .. }) = size
            && let Some(thumb) = thumbs.get_mut(&serial)
        {
            thumb.faded = OLD_FADED;
        }
    }

    /// When the chosen preview's picture begins to show as old.
    pub(super) fn old_deadline(&self) -> Option<Instant> {
        let list = self.previews.list.as_ref()?;
        self.columns_of(list.buffer)?;
        list.old_at
    }

    /// Shows it as old once its time came.
    pub(super) fn old_due(&mut self) {
        if (self.old_deadline()).is_some_and(|at| at <= Instant::now()) {
            self.note_previews(false);
            self.request_redraw();
        }
    }
}

/// The size a picture of `size` pixels shows at below `rows` rows in `room`, in device pixels: its
/// own, or smaller to fit the width and what the rows leave of the height, which is taken for at
/// least [`LEAST`] of it.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a picture's sides and a window's pixels fit an f32, and the results are whole, \
              positive and at most the picture's"
)]
fn fit((width, height): (u32, u32), room: Room, rows: usize) -> Option<(u32, u32)> {
    let across = room.width - 2.0 * room.cell;
    // The row that says what it is, and a free one below it.
    let down = (room.height - (rows as f32 + 2.0) * room.line).max(LEAST * room.height);
    if width == 0 || height == 0 || across < 1.0 || down < 1.0 {
        return None;
    }
    let (width, height) = (width as f32, height as f32);
    let ratio = (across / width).min(down / height).min(1.0);
    let side = |pixels: f32| (pixels * ratio).floor().max(1.0) as u32;
    Some((side(width), side(height)))
}

#[cfg(test)]
mod tests {
    use super::{Room, fit};

    #[test]
    fn a_picture_fits_below_the_rows_and_is_never_enlarged() {
        let room = Room {
            width: 820.0,
            height: 1000.0,
            cell: 10.0,
            line: 20.0,
            scale: 2.0,
        };
        assert_eq!(fit((1080, 176), room, 3), Some((800, 130)), "to the width");
        assert_eq!(fit((1080, 2340), room, 3), Some((415, 900)), "to the rest");
        assert_eq!(fit((60, 40), room, 3), Some((60, 40)), "a small one");
        let many = fit((1080, 2340), room, 60);
        assert_eq!(many, Some((184, 400)), "with rows past the window");
        assert_eq!(fit((0, 40), room, 3), None);
        let narrow = Room {
            width: 20.0,
            ..room
        };
        assert_eq!(fit((60, 40), narrow, 3), None);
    }
}
