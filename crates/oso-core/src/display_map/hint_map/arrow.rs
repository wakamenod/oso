//! The arrow that padding starts with after the name of a column that a table is sorted by (ADR 0384, step 7).
//!
//! Must not depend on: anything else of oso's.

/// Which way the values go from the top down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arrow {
    Up,
    Down,
}

/// A blank and an arrow, and the blanks that may follow: no longer than any hint, in bytes.
const UP: &str = " ↑                                                                                                                                                                                                                                            ";
const DOWN: &str = " ↓                                                                                                                                                                                                                                            ";

impl Arrow {
    /// The cells it takes, with the blank before it.
    pub(crate) const CELLS: usize = 2;

    /// The arrow in `cells` cells, the rest of them blank.
    pub(super) fn and_blanks(self, cells: usize) -> &'static str {
        let text = match self {
            Self::Up => UP,
            Self::Down => DOWN,
        };
        // The arrow is three bytes in one cell.
        &text[..(cells.max(Self::CELLS) + 2).min(text.len())]
    }
}

#[cfg(test)]
mod tests {
    use super::super::{MAX_HINT_BYTES, cells_of};
    use super::*;

    #[test]
    fn it_takes_two_cells_and_blanks_follow() {
        assert_eq!(Arrow::Up.and_blanks(2), " ↑");
        assert_eq!(Arrow::Down.and_blanks(5), " ↓   ");
        for arrow in [UP, DOWN] {
            assert_eq!(arrow.len(), MAX_HINT_BYTES);
            assert_eq!(cells_of(arrow), MAX_HINT_BYTES - 2);
        }
    }
}
