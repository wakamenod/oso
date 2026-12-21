//! `C-c C-n` and `C-c C-p` in the floating terminal (ADR 0297): the side's next or previous
//! floating terminal, in the order they were made and around, in place of the one that shows,
//! in the float or in the window below the frame; with none showing, the one after or before
//! the side's last one shown, in the float. A copy that shows gives way as the float closes,
//! as it does at `C-x b` (ADR 0268).
//!
//! Must not depend on: how a frame is drawn.

use oso_core::buffer::BufferId;

use super::Shows;
use crate::app::App;

/// What the echo area says when the side has none to turn to.
const NONE: &str = "No floating terminal";
const NO_OTHER: &str = "No other floating terminal";

impl App {
    /// Shows the side's next floating terminal, or with `forward` false the previous one, in
    /// place of the one that shows.
    pub(super) fn float_turn(&mut self, forward: bool) {
        let floats = self.live_floats();
        if floats.is_empty() {
            return self.editor.message(NONE);
        }
        let (current, shows) = self.float_turned_from();
        let shown = current.is_some();
        let current = current.or_else(|| {
            let side = self.float_side();
            self.terminals.float_last.get(&side).copied()
        });
        let next = turned(&floats, current, forward);
        if shown && current == Some(next) {
            return self.editor.message(NO_OTHER);
        }
        match (shows, self.float_window()) {
            (Shows::Window, Some((split, _))) => {
                self.editor.select_window(split);
                self.editor.show(next);
                self.terminals.map.selected(next, split);
                let side = self.float_side();
                self.terminals.float_last.insert(side, next);
                self.choose_ascii_for_terminal();
            }
            _ => {
                if shown {
                    self.editor.close_buffer_float();
                }
                if self.show_float(next).is_some() {
                    self.choose_ascii_for_terminal();
                }
            }
        }
    }

    /// The side's floating terminal that shows, in the float, or its copy there, or in the
    /// window below the frame, and where; none showing, none and the float.
    fn float_turned_from(&self) -> (Option<BufferId>, Shows) {
        let in_float = (self.editor.buffer_float())
            .filter(|id| self.terminals.map.is_float(*id))
            .or_else(|| self.float_copy_terminal());
        if in_float.is_some() {
            return (in_float, Shows::Float);
        }
        let in_window = (self.float_window())
            .and_then(|(split, _)| self.editor.window_by_id(split))
            .map(|window| window.buffer());
        match in_window {
            Some(id) => (Some(id), Shows::Window),
            None => (None, Shows::Float),
        }
    }
}

/// The floating terminal after `current` in `floats`, or with `forward` false the one before,
/// around the ends; the first or the last without `current` among them.
fn turned(floats: &[BufferId], current: Option<BufferId>, forward: bool) -> BufferId {
    let count = floats.len();
    let at = current.and_then(|current| floats.iter().position(|id| *id == current));
    let to = match (at, forward) {
        (Some(at), true) => (at + 1) % count,
        (Some(at), false) => (at + count - 1) % count,
        (None, true) => 0,
        (None, false) => count - 1,
    };
    floats[to]
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;

    use super::turned;

    #[test]
    fn the_next_and_the_previous_go_around_and_start_at_an_end() {
        let mut editor = Editor::default();
        let [a, b, c, gone] = ["a", "b", "c", "gone"].map(|name| editor.add_terminal_buffer(name));
        let ids = [a, b, c];
        assert_eq!(turned(&ids, Some(a), true), b);
        assert_eq!(turned(&ids, Some(c), true), a);
        assert_eq!(turned(&ids, Some(a), false), c);
        assert_eq!(turned(&ids, Some(b), false), a);
        assert_eq!(turned(&ids, None, true), a);
        assert_eq!(turned(&ids, None, false), c);
        // One that is not among them counts as none.
        assert_eq!(turned(&ids, Some(gone), true), a);
        assert_eq!(turned(&[a], Some(a), true), a);
    }
}
