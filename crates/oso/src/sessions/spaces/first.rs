//! What a space entered for the first time shows (ADR 0136, as amended): whether an entry is
//! a first one, and of a space's sessions, the one shown last.
//!
//! Must not depend on: `app`, `dispatch` or `config`; the app hands it the sessions and their
//! places in the buffers' order.

use oso_core::buffer::BufferId;

use super::Spaces;

impl Spaces {
    /// Whether entering space `at` now builds its tree from its last buffers: another space is
    /// in front, and `at` has no tree of its own, kept or in the frame.
    pub fn is_first_entry(&self, at: usize) -> bool {
        if self.is_off() {
            return false;
        }
        if !self.none_in_front() && self.current.is_none_or(|front| front == at) {
            return false;
        }
        self.spaces
            .get(at)
            .is_some_and(|space| space.tree.is_none() && !space.entered)
    }

    /// What space `at`'s first entry shows, as given: its last session and its last file
    /// buffer, either none. Unlike [`Spaces::showed`], a session or a file that is no longer the
    /// space's is let go.
    pub fn set_first_shown(
        &mut self,
        at: usize,
        session: Option<BufferId>,
        file: Option<BufferId>,
    ) {
        if let Some(space) = self.spaces.get_mut(at) {
            space.last_session = session;
            space.last_file = file;
        }
    }
}

/// Of `candidates`, each a session's buffer with its place in the buffers' order (the most
/// recently shown first, at 0), the buffer shown last; the first given on a tie.
pub fn first_session(candidates: impl IntoIterator<Item = (usize, BufferId)>) -> Option<BufferId> {
    candidates
        .into_iter()
        .min_by_key(|(at, _)| *at)
        .map(|(_, buffer)| buffer)
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;
    use oso_core::frame::Way;

    use super::super::tests::{add, editor, shown};
    use super::{Spaces, first_session};

    #[test]
    fn the_session_shown_last_is_taken_the_first_one_on_a_tie() {
        let mut editor = editor();
        let one = editor.add_buffer(Buffer::from_text("*claude: one*", ""));
        let two = editor.add_buffer(Buffer::from_text("*claude: two*", ""));
        assert_eq!(first_session([(4, one), (1, two)]), Some(two));
        assert_eq!(
            first_session([(usize::MAX, one), (usize::MAX, two)]),
            Some(one)
        );
        assert_eq!(first_session([]), None);
    }

    #[test]
    fn only_a_space_with_no_tree_away_from_the_front_is_entered_for_the_first_time() {
        let mut editor = editor();
        let mut spaces = Spaces::default();
        let one = add(&mut spaces, "/src/one");
        let two = add(&mut spaces, "/src/two");
        assert!(
            !spaces.is_first_entry(two),
            "with none in front, it takes the frame"
        );
        spaces.adopt(one);
        assert!(!spaces.is_first_entry(one), "in front");
        assert!(spaces.is_first_entry(two));
        let file = editor.add_buffer(Buffer::from_text("two.rs", "2"));
        spaces.showed(two, None, Some(file));
        spaces.enter(&mut editor, two).unwrap();
        assert!(!spaces.is_first_entry(one), "it keeps its tree");
        assert!(!spaces.is_first_entry(two), "in front");
    }

    #[test]
    fn a_session_no_longer_the_spaces_is_let_go() {
        let mut editor = editor();
        let mut spaces = Spaces::default();
        let one = add(&mut spaces, "/src/one");
        let two = add(&mut spaces, "/src/two");
        spaces.adopt(one);
        let moved = editor.add_buffer(Buffer::from_text("*claude: moved*", ""));
        let file = editor.add_buffer(Buffer::from_text("two.rs", "2"));
        spaces.showed(two, Some(moved), Some(file));
        spaces.set_first_shown(two, None, Some(file));
        spaces.enter(&mut editor, two).unwrap();
        assert_eq!(shown(&editor), ["two.rs"]);
        assert_eq!(
            editor.shown(editor.window()).name(),
            "two.rs",
            "without a session, the file's window"
        );
    }

    /// After a restart only the front space's windows come back, and no space has a last session
    /// or file: the app finds them again for a first entry (ADR 0136, as amended), so a switch shows
    /// the space's session and the space left keeps its tree; with nothing, `*scratch*` alone.
    #[test]
    fn after_a_restart_a_first_entry_shows_its_session_and_the_space_left_keeps_its_tree() {
        let mut editor = editor();
        let mut spaces = Spaces::default();
        let one = add(&mut spaces, "/src/one");
        let two = add(&mut spaces, "/src/two");
        let empty = add(&mut spaces, "/src/empty");
        // The carried windows: space one's session beside a.rs.
        let ones = editor.add_buffer(Buffer::from_text("*claude: one*", "1"));
        editor.split_window(Way::Across, false).unwrap();
        editor.show(ones);
        // Space two's session was resumed into its buffer too, as the restart carried it.
        let twos = editor.add_buffer(Buffer::from_text("*claude: two*", "2"));
        let scratch = editor.add_buffer(Buffer::new("*scratch*"));
        spaces.adopt(one);
        let carried = shown(&editor);
        // As the app's `note_space_left` does: the selected window's buffer.
        spaces.showed(one, Some(ones), None);
        assert!(spaces.is_first_entry(two));
        spaces.set_first_shown(two, Some(twos), None);
        spaces.enter(&mut editor, two).unwrap();
        assert_eq!(shown(&editor), ["*claude: two*"]);
        spaces.enter(&mut editor, one).unwrap();
        assert_eq!(shown(&editor), carried, "space one's own tree, as it was");
        assert!(spaces.is_first_entry(empty));
        spaces.set_first_shown(empty, None, Some(scratch));
        spaces.enter(&mut editor, empty).unwrap();
        assert_eq!(shown(&editor), ["*scratch*"]);
        spaces.enter(&mut editor, one).unwrap();
        assert_eq!(shown(&editor), carried, "kept again");
    }
}
