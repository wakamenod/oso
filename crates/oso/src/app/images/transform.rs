//! How a view shows its picture (ADR 0231, step 4b): its size, fitted to the window or a scale
//! of its own, its quarter turns and flip, and its scroll; what image-mode's keys change of them,
//! as Emacs's image-mode does; and the size the helper decodes it at for that.
//!
//! Must not depend on: the view helper, the frame or the editor; it is arithmetic over sizes.
//!
//! - The picture is turned first, then flipped, as Emacs's `image.el` draws it.
//! - Its larger side shows at most [`MOST_SHOWN`] pixels: a size past that is refused.
//! - It is decoded at the size it shows, but never past its own size nor [`MOST_DECODED`]
//!   pixels a side: the GPU scales that up, so a zoom in decodes nothing.

use oso_core::editor::{ImageChange, ImageFit, ImageScroll};

/// The most pixels a side of a picture shows at.
pub(super) const MOST_SHOWN: u32 = 32_768;

/// The most pixels a side of a picture is decoded at; the GPU takes 8192 everywhere.
const MOST_DECODED: u32 = 8_192;

/// How large a picture shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Size {
    /// Fitted to the window's text area, as this says.
    Fit(ImageFit),
    /// This many times its own size.
    Scale(f64),
}

/// How a view shows its picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Transform {
    pub(super) size: Size,
    /// Quarter turns clockwise, 0 to 3.
    pub(super) turns: u8,
    /// Flipped left to right, after the turn.
    pub(super) flipped: bool,
    /// How far it is scrolled, in device pixels: the point of it at the window's top left.
    pub(super) scroll: (u32, u32),
}

impl Default for Transform {
    /// As a picture first shows: fitted down only, upright, not flipped or scrolled.
    fn default() -> Self {
        Self {
            size: Size::Fit(ImageFit::Both),
            turns: 0,
            flipped: false,
            scroll: (0, 0),
        }
    }
}

/// What a window gives a view: its text area, and a cell of its text, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Room {
    pub(super) area: (u32, u32),
    pub(super) cell: (u32, u32),
}

impl Transform {
    /// A picture of `size` as turned.
    const fn turned(&self, (width, height): (u32, u32)) -> (u32, u32) {
        if self.turns % 2 == 1 {
            (height, width)
        } else {
            (width, height)
        }
    }

    /// The scale of its own size a picture of `size` shows at in `area`: as `size` says, but
    /// never so large that a side passes [`MOST_SHOWN`].
    pub(super) fn scale(&self, size: (u32, u32), area: (u32, u32)) -> f64 {
        let (width, height) = self.turned(size);
        let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
        let (most_width, most_height) = (f64::from(area.0), f64::from(area.1));
        let scale = match self.size {
            Size::Scale(scale) => scale,
            Size::Fit(ImageFit::Window) => (most_width / width).min(most_height / height),
            Size::Fit(ImageFit::Width) => most_width / width,
            Size::Fit(ImageFit::Height) => most_height / height,
            Size::Fit(ImageFit::Both) => (most_width / width).min(most_height / height).min(1.0),
        };
        scale.min(f64::from(MOST_SHOWN) / width.max(height))
    }

    /// The size a picture of `size` shows at in `area`, turned, at least a pixel a side. None
    /// for an area with no room.
    pub(super) fn shown(&self, size: (u32, u32), area: (u32, u32)) -> Option<(u32, u32)> {
        if area.0 == 0 || area.1 == 0 {
            return None;
        }
        let scale = self.scale(size, area);
        let (width, height) = self.turned(size);
        let side = |length: u32| {
            let shown = (f64::from(length) * scale)
                .round()
                .clamp(1.0, f64::from(MOST_SHOWN));
            // Clamped above to 1 ..= MOST_SHOWN.
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped above"
            )]
            let shown = shown as u32;
            shown
        };
        Some((side(width), side(height)))
    }

    /// The box, upright, a picture of `size` is decoded to fit for showing in `area`: as large
    /// as it shows, but no larger than itself or [`MOST_DECODED`] a side.
    pub(super) fn decoded(&self, size: (u32, u32), area: (u32, u32)) -> Option<(u32, u32)> {
        let shown = self.shown(size, area)?;
        let (width, height) = self.turned(shown);
        Some((
            width.min(size.0).min(MOST_DECODED),
            height.min(size.1).min(MOST_DECODED),
        ))
    }

    /// The furthest a picture of `size` scrolls in `area`.
    fn most_scroll(&self, size: (u32, u32), area: (u32, u32)) -> (u32, u32) {
        self.shown(size, area).map_or((0, 0), |(width, height)| {
            (width.saturating_sub(area.0), height.saturating_sub(area.1))
        })
    }

    /// Its scroll, kept within a picture of `size` in `area`.
    pub(super) fn clamped(&self, size: (u32, u32), area: (u32, u32)) -> (u32, u32) {
        let most = self.most_scroll(size, area);
        (self.scroll.0.min(most.0), self.scroll.1.min(most.1))
    }

    /// Makes `change` to how a picture of `size` shows in `room`, or says why it cannot.
    pub(super) fn change(
        &mut self,
        change: ImageChange,
        size: (u32, u32),
        room: Room,
    ) -> Result<(), &'static str> {
        match change {
            ImageChange::Zoom(factor) => {
                self.set_scale(self.scale(size, room.area) * factor, size)?;
            }
            ImageChange::Scale(scale) => self.set_scale(scale, size)?,
            ImageChange::Fit(fit) => self.size = Size::Fit(fit),
            ImageChange::Initial => *self = Self::default(),
            ImageChange::Turn(turn) => self.turn(i16::from(turn)),
            ImageChange::Turned(turns) => self.turns = turns % 4,
            ImageChange::Flip => self.flipped = !self.flipped,
            ImageChange::FlipVertically => {
                self.turn(2);
                self.flipped = !self.flipped;
            }
            ImageChange::Scroll(scroll) => self.scroll_by(scroll, size, room),
            // A visit changes no view: the host starts it before views are asked (`files`).
            ImageChange::Visit(_) => {}
        }
        self.scroll = self.clamped(size, room.area);
        Ok(())
    }

    fn set_scale(&mut self, scale: f64, size: (u32, u32)) -> Result<(), &'static str> {
        let (width, height) = self.turned(size);
        if !scale.is_finite() || scale <= 0.0 {
            return Err("The picture cannot be shown at that size");
        }
        if f64::from(width.max(height)) * scale > f64::from(MOST_SHOWN) {
            return Err("The picture is shown as large as it can be");
        }
        self.size = Size::Scale(scale);
        Ok(())
    }

    fn turn(&mut self, quarters: i16) {
        let turns = (i16::from(self.turns) + quarters).rem_euclid(4);
        self.turns = u8::try_from(turns).unwrap_or_default();
    }

    fn scroll_by(&mut self, scroll: ImageScroll, size: (u32, u32), room: Room) {
        let most = self.most_scroll(size, room.area);
        let (cell_width, cell_height) = (i64::from(room.cell.0), i64::from(room.cell.1));
        // A window less two lines, as Emacs's `next-screen-context-lines`, but at least a line.
        let screen = (i64::from(room.area.1) - 2 * cell_height).max(cell_height);
        let by = |at: u32, step: i64, most: u32| {
            let at = i64::from(at).saturating_add(step).clamp(0, i64::from(most));
            u32::try_from(at).unwrap_or(most)
        };
        let (x, y) = self.scroll;
        self.scroll = match scroll {
            ImageScroll::Lines(lines) => (x, by(y, lines.saturating_mul(cell_height), most.1)),
            ImageScroll::Columns(columns) => (by(x, columns.saturating_mul(cell_width), most.0), y),
            ImageScroll::Screens(screens) => (x, by(y, screens.saturating_mul(screen), most.1)),
            ImageScroll::Left => (0, y),
            ImageScroll::Right => (most.0, y),
            ImageScroll::Top => (0, 0),
            ImageScroll::Bottom => most,
        };
    }
}

#[cfg(test)]
mod tests {
    use oso_core::editor::{ImageChange, ImageFit, ImageScroll};

    use super::{Room, Size, Transform};

    const ROOM: Room = Room {
        area: (400, 300),
        cell: (10, 20),
    };

    fn changed(changes: &[ImageChange], size: (u32, u32)) -> Transform {
        let mut transform = Transform::default();
        for change in changes {
            transform.change(*change, size, ROOM).unwrap();
        }
        transform
    }

    #[test]
    fn a_picture_first_shows_scaled_down_to_fit_and_never_up() {
        let first = Transform::default();
        assert_eq!(first.shown((100, 50), (400, 300)), Some((100, 50)));
        assert_eq!(first.shown((800, 400), (400, 300)), Some((400, 200)));
        assert_eq!(first.shown((400, 800), (400, 300)), Some((150, 300)));
        assert_eq!(first.shown((10_000, 1), (400, 300)), Some((400, 1)));
        assert_eq!(first.shown((5, 5), (0, 0)), None);
    }

    #[test]
    fn fits_go_up_or_down_and_both_only_down() {
        let fit = |fit| changed(&[ImageChange::Fit(fit)], (100, 50));
        assert_eq!(
            fit(ImageFit::Window).shown((100, 50), ROOM.area),
            Some((400, 200))
        );
        assert_eq!(
            fit(ImageFit::Height).shown((100, 50), ROOM.area),
            Some((600, 300)),
            "as tall as the window, scrolled across"
        );
        assert_eq!(
            fit(ImageFit::Width).shown((100, 50), ROOM.area),
            Some((400, 200))
        );
        assert_eq!(
            fit(ImageFit::Both).shown((100, 50), ROOM.area),
            Some((100, 50))
        );
    }

    #[test]
    fn a_zoom_scales_what_shows_and_a_zoom_in_decodes_no_larger_than_the_picture() {
        let zoomed = changed(
            &[ImageChange::Zoom(1.2), ImageChange::Zoom(1.2)],
            (800, 400),
        );
        // Fitted at 0.5, then 0.6 and 0.72 of its own size.
        assert!(matches!(zoomed.size, Size::Scale(scale) if (scale - 0.72).abs() < 1e-9));
        assert_eq!(zoomed.shown((800, 400), ROOM.area), Some((576, 288)));
        assert_eq!(zoomed.decoded((800, 400), ROOM.area), Some((576, 288)));
        let large = changed(&[ImageChange::Scale(4.0)], (800, 400));
        assert_eq!(large.shown((800, 400), ROOM.area), Some((3200, 1600)));
        assert_eq!(large.decoded((800, 400), ROOM.area), Some((800, 400)));
        let mut refused = large;
        assert_eq!(
            refused.change(ImageChange::Scale(100.0), (800, 400), ROOM),
            Err("The picture is shown as large as it can be")
        );
        assert_eq!(refused, large, "a refused size changes nothing");
    }

    #[test]
    fn a_turn_swaps_the_sides_and_flips_follow_emacs() {
        let turned = changed(&[ImageChange::Turn(1)], (800, 400));
        assert_eq!(turned.turns, 1);
        assert_eq!(turned.shown((800, 400), ROOM.area), Some((150, 300)));
        assert_eq!(
            turned.decoded((800, 400), ROOM.area),
            Some((300, 150)),
            "decoded upright"
        );
        assert_eq!(changed(&[ImageChange::Turn(-1)], (8, 4)).turns, 3);
        let vertically = changed(&[ImageChange::Turn(1), ImageChange::FlipVertically], (8, 4));
        assert_eq!((vertically.turns, vertically.flipped), (3, true));
        let reset = changed(
            &[
                ImageChange::Turned(2),
                ImageChange::Flip,
                ImageChange::Initial,
            ],
            (8, 4),
        );
        assert_eq!(reset, Transform::default());
        let original = changed(&[ImageChange::Turn(1), ImageChange::Scale(1.0)], (8, 4));
        assert_eq!(original.turns, 1, "s o keeps the turn, as Emacs does");
    }

    #[test]
    fn scrolls_go_by_lines_columns_and_windows_within_the_picture() {
        let size = (1000, 1000);
        let at = |scrolls: &[ImageScroll]| {
            let mut changes = vec![ImageChange::Scale(1.0)];
            changes.extend(scrolls.iter().map(|scroll| ImageChange::Scroll(*scroll)));
            changed(&changes, size).scroll
        };
        assert_eq!(at(&[ImageScroll::Lines(2)]), (0, 40));
        assert_eq!(at(&[ImageScroll::Columns(3)]), (30, 0));
        assert_eq!(at(&[ImageScroll::Screens(1)]), (0, 260));
        assert_eq!(
            at(&[ImageScroll::Screens(9)]),
            (0, 700),
            "stops at the bottom"
        );
        assert_eq!(at(&[ImageScroll::Bottom]), (600, 700));
        assert_eq!(at(&[ImageScroll::Bottom, ImageScroll::Left]), (0, 700));
        assert_eq!(at(&[ImageScroll::Right, ImageScroll::Top]), (0, 0));
        assert_eq!(at(&[ImageScroll::Lines(-5)]), (0, 0), "stops at the top");
        // A picture that fits scrolls nowhere.
        let small = changed(&[ImageChange::Scroll(ImageScroll::Bottom)], (100, 100));
        assert_eq!(small.scroll, (0, 0));
    }

    #[test]
    fn a_smaller_size_keeps_the_scroll_within_it() {
        let size = (1000, 1000);
        let mut transform = changed(
            &[
                ImageChange::Scale(1.0),
                ImageChange::Scroll(ImageScroll::Bottom),
            ],
            size,
        );
        transform
            .change(ImageChange::Fit(ImageFit::Both), size, ROOM)
            .unwrap();
        assert_eq!(transform.scroll, (0, 0));
    }
}
