//! How the windows that show a buffer lay it out and move through it: whether its long lines
//! wrap (ADR 0100), and its goal column (ADR 0190).
//!
//! Must not depend on: `window` or `editor`; a buffer does not know its windows.

use super::Buffer;

impl Buffer {
    /// Whether its long lines wrap in the windows that show it, each at its own width, rather
    /// than run past the right edge (ADR 0100).
    pub fn wraps(&self) -> bool {
        self.wraps
    }

    /// Wraps its long lines or not. The editor brings its windows along.
    pub(crate) fn set_wraps(&mut self, wraps: bool) {
        self.wraps = wraps;
    }

    /// The display column, in cells, that `next-line` and `previous-line` go to in every line
    /// they reach, as Emacs's buffer-local `goal-column`. `None` while none is set. A restart
    /// does not carry it.
    pub fn goal_column(&self) -> Option<usize> {
        self.goal_column
    }

    /// Sets the goal column, in cells, or clears it with `None`.
    pub fn set_goal_column(&mut self, cells: Option<usize>) {
        self.goal_column = cells;
    }
}

#[cfg(test)]
mod tests {
    use crate::buffer::Buffer;

    #[test]
    fn a_new_buffer_has_no_goal_column_until_one_is_set() {
        let mut buffer = Buffer::from_text("a", "abc");
        assert_eq!(buffer.goal_column(), None);
        buffer.set_goal_column(Some(7));
        assert_eq!(buffer.goal_column(), Some(7));
        buffer.set_goal_column(None);
        assert_eq!(buffer.goal_column(), None);
    }
}
