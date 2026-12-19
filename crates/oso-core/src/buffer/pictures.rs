//! The grids of pictures a native session's transcript shows below its label lines (ADR 0325):
//! where each picture's tile is in its block and which one is at point, as the host arranged
//! them. A block's key (ADR 0250) names its grid.
//!
//! Must not depend on: `window`, `editor` or `command`.

use std::collections::HashMap;

use super::Buffer;

/// Pictures that came together, in tiles in one block.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PictureGrid {
    /// The cell column of the window's text its tiles count their left from.
    pub column: usize,
    /// In the order they came: row after row, each from left to right.
    pub tiles: Vec<PictureTile>,
    /// Which one is at point while point is on the label line.
    pub at: usize,
}

/// Where one picture of a grid shows, in physical pixels from its column and its block's top.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PictureTile {
    /// What the host draws in it, if it can.
    pub picture: Option<u64>,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// What one step among a grid's pictures passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureStep {
    /// One picture, in the order they came.
    Picture,
    /// A row of them, to the one nearest above or below.
    Row,
}

impl PictureTile {
    /// Its middle across, twice over, so that it is whole.
    fn middle(self) -> u64 {
        u64::from(self.left) * 2 + u64::from(self.width)
    }
}

impl PictureGrid {
    /// Where `n` steps on from the picture at point lead, back if negative, and how many are
    /// left past the last picture, or the first, or past the last row.
    pub(crate) fn walk(&self, step: PictureStep, n: isize) -> (usize, isize) {
        let last = self.tiles.len().saturating_sub(1);
        let at = self.at.min(last);
        match step {
            PictureStep::Picture => {
                let to = at.saturating_add_signed(n).min(last);
                (to, n - to.cast_signed() + at.cast_signed())
            }
            PictureStep::Row => self.walk_rows(at, n),
        }
    }

    /// [`PictureGrid::walk`] by rows from picture `at`: to the one whose middle is nearest its.
    fn walk_rows(&self, at: usize, n: isize) -> (usize, isize) {
        let Some(from) = self.tiles.get(at) else {
            return (at, n);
        };
        let mut tops: Vec<u32> = self.tiles.iter().map(|tile| tile.top).collect();
        tops.dedup();
        let row = tops.iter().position(|top| *top == from.top).unwrap_or(0);
        let to = (row.saturating_add_signed(n)).min(tops.len().saturating_sub(1));
        let nearest = (self.tiles.iter().enumerate())
            .filter(|(_, tile)| tile.top == tops[to])
            .min_by_key(|(_, tile)| tile.middle().abs_diff(from.middle()));
        let left = n - to.cast_signed() + row.cast_signed();
        match nearest {
            Some((picture, _)) if to != row => (picture, left),
            _ => (at, left),
        }
    }

    /// The picture whose tile holds pixel `x` from the grid's column and `y` from its block's
    /// top.
    pub(crate) fn tile_at(&self, x: u32, y: u32) -> Option<usize> {
        let within = |at: u32, start: u32, size: u32| {
            at.checked_sub(start).is_some_and(|inside| inside < size)
        };
        (self.tiles.iter())
            .position(|tile| within(x, tile.left, tile.width) && within(y, tile.top, tile.height))
    }
}

impl Buffer {
    /// The grid of pictures in the block named `key`, if it holds one (ADR 0325).
    pub fn picture_grid(&self, key: u64) -> Option<&PictureGrid> {
        self.picture_grids.get(&key)
    }

    /// Keeps `grids`, by their blocks' keys, in place of those it had; only a native session's
    /// transcript keeps any.
    pub(crate) fn set_picture_grids(&mut self, grids: HashMap<u64, PictureGrid>) {
        if self.is_native_session() {
            self.picture_grids = grids;
        }
    }

    /// Puts picture `at` of the grid in the block named `key` at point.
    pub(crate) fn set_picture_at(&mut self, key: u64, at: usize) {
        if let Some(grid) = self.picture_grids.get_mut(&key) {
            grid.at = at;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PictureGrid, PictureStep, PictureTile};

    /// Two rows: three tiles of unlike widths, then two.
    fn grid(at: usize) -> PictureGrid {
        let tile = |left, top, width| PictureTile {
            picture: None,
            left,
            top,
            width,
            height: 50,
        };
        PictureGrid {
            column: 4,
            tiles: vec![
                tile(0, 0, 40),
                tile(50, 0, 100),
                tile(160, 0, 40),
                tile(0, 60, 100),
                tile(110, 60, 100),
            ],
            at,
        }
    }

    #[test]
    fn steps_stop_at_the_ends_and_say_what_is_left() {
        let walk = |at, n| grid(at).walk(PictureStep::Picture, n);
        assert_eq!(walk(0, 1), (1, 0));
        assert_eq!(walk(2, 2), (4, 0), "on to the next row");
        assert_eq!(walk(3, 3), (4, 2));
        assert_eq!(walk(4, 1), (4, 1));
        assert_eq!(walk(1, -3), (0, -2));
        assert_eq!(walk(0, isize::MIN), (0, isize::MIN));
        assert_eq!(walk(0, isize::MAX), (4, isize::MAX - 4));
        let none = PictureGrid::default();
        assert_eq!(none.walk(PictureStep::Picture, 1), (0, 1));
        assert_eq!(none.walk(PictureStep::Row, -1), (0, -1));
    }

    #[test]
    fn a_row_down_or_up_goes_to_the_nearest_picture_across() {
        let walk = |at, n| grid(at).walk(PictureStep::Row, n);
        assert_eq!(walk(0, 1), (3, 0));
        assert_eq!(walk(2, 1), (4, 0));
        assert_eq!(walk(4, -1), (2, 0));
        assert_eq!(walk(3, -1), (0, 0));
        // Past the last row the rest is left, from the row it got to.
        assert_eq!(walk(2, 3), (4, 2));
        assert_eq!(walk(4, 1), (4, 1));
        assert_eq!(walk(1, -1), (1, -1));
        assert_eq!(walk(1, isize::MIN), (1, isize::MIN));
    }

    #[test]
    fn a_pixel_is_on_a_tile_or_between_them() {
        let at = |x, y| grid(0).tile_at(x, y);
        assert_eq!(at(0, 0), Some(0));
        assert_eq!(at(39, 49), Some(0));
        assert_eq!(at(40, 0), None, "its width past its left is not its");
        assert_eq!(at(50, 20), Some(1));
        assert_eq!(at(0, 55), None, "between the rows");
        assert_eq!(at(209, 109), Some(4));
        assert_eq!(at(210, 109), None);
    }
}
