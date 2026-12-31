//! No space in front, on purpose, while spaces are on (ADR 0194, "Sessions started while spaces
//! are off, as amended"): the plain side's windows in the frame, as a session in no space shows
//! there. It is the tree spaces off show, so what is done in it stays for then; every space keeps
//! its own. Spaces off and on again from there keep it in the frame.
//!
//! Must not depend on: `app`, `dispatch` or `config`; it acts on the editor through oso-core's
//! window trees alone.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;

use super::plain::Away;
use super::{Refused, Spaces};

impl Spaces {
    /// Whether the plain side's windows are in the frame: spaces are off, or no space is in
    /// front on purpose. Else none in front is only one not chosen yet.
    pub fn plain_in_front(&self) -> bool {
        self.is_off() || self.switch.none
    }

    /// Whether spaces are on, with no space in front on purpose.
    pub fn none_in_front(&self) -> bool {
        !self.is_off() && self.switch.none
    }

    /// Puts no space in front: the plain side's tree comes in, the first time one window that
    /// shows `scratch`, and the space in front keeps the frame's. Nothing when it is in already.
    ///
    /// # Errors
    ///
    /// [`Refused`] while a prompt is open: nothing changed.
    pub fn enter_none(&mut self, editor: &mut Editor, scratch: BufferId) -> Result<(), Refused> {
        if !self.plain_in_front() {
            self.plain_comes_in(editor, scratch)?;
            self.switch.none = true;
        }
        Ok(())
    }

    /// Makes the plain side's tree, one window that shows `scratch`, where it is away and was
    /// never in front, for a visit of it.
    pub fn ready_plain(&mut self, editor: &mut Editor, scratch: BufferId) {
        if !self.plain_in_front() && self.switch.plain.is_none() {
            let tree = editor.window_tree_showing(&[scratch]);
            let kept = Vec::new();
            self.switch.plain = Some(Away { tree, kept });
        }
    }

    /// Space `at` comes in front where none is on purpose: [`Self::enter`]'s part for that.
    pub(super) fn enter_from_none(
        &mut self,
        editor: &mut Editor,
        at: usize,
    ) -> Result<(), Refused> {
        let Some(space) = self.spaces.get(at).filter(|space| space.is_open()) else {
            return Ok(());
        };
        let back = self.switch.back.replace(space.stored.id.clone());
        let entered = self.plain_goes(editor, Editor::lone_window_tree);
        if entered.is_err() {
            self.switch.back = back;
        }
        entered
    }

    /// The frame's tree, given to space `current` or to none yet, is the plain side's: a restart
    /// put its windows in, and they show a session in no space. Nothing once a space was entered.
    pub fn starts_with_none(&mut self) -> bool {
        if self.plain_in_front() || self.entries > 1 {
            return false;
        }
        self.leave_frame_to_plain();
        self.switch.none = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::{Buffer, BufferId};
    use oso_core::editor::{Editor, SCRATCH};
    use oso_core::frame::Way;

    use super::super::tests::{add, editor, shown};
    use super::super::{AreaSide, Refused, Spaces};

    fn started() -> (Editor, Spaces, [usize; 2], BufferId) {
        let mut editor = editor();
        let scratch = editor.add_buffer(Buffer::new(SCRATCH));
        let mut spaces = Spaces::default();
        let at = [add(&mut spaces, "/src/one"), add(&mut spaces, "/src/two")];
        spaces.adopt(at[0]);
        (editor, spaces, at, scratch)
    }

    #[test]
    fn a_space_and_no_space_each_keep_their_windows() {
        let (mut editor, mut spaces, [one, two], scratch) = started();
        editor.split_window(Way::Across, false).unwrap();
        let of_one = shown(&editor);
        spaces.enter_none(&mut editor, scratch).unwrap();
        assert!(spaces.none_in_front() && !spaces.is_off());
        assert_eq!(
            (spaces.current(), shown(&editor)),
            (None, vec![SCRATCH.to_owned()])
        );
        assert_eq!(spaces.area_side(), AreaSide::Plain);
        // A change of any session puts no space in the frame.
        spaces.adopt_own(&mut editor, two).unwrap();
        spaces.adopt(two);
        assert!(spaces.none_in_front() && spaces.current().is_none());

        let notes = editor.add_buffer(Buffer::from_text("notes", "n"));
        editor.show(notes);
        spaces.enter(&mut editor, one).unwrap();
        assert_eq!((spaces.current(), shown(&editor)), (Some(one), of_one));
        assert!(!spaces.plain_in_front());
        spaces.enter_none(&mut editor, scratch).unwrap();
        assert_eq!(shown(&editor), ["notes"], "as it was left");
        // To another space than the one it came from, never entered before.
        let file = editor.add_buffer(Buffer::from_text("two.rs", "2"));
        spaces.showed(two, None, Some(file));
        assert!(spaces.is_first_entry(two));
        spaces.enter(&mut editor, two).unwrap();
        assert_eq!(
            (spaces.current(), shown(&editor)),
            (Some(two), vec!["two.rs".to_owned()])
        );
    }

    #[test]
    fn they_are_the_windows_of_spaces_off() {
        let (mut editor, mut spaces, [one, _], scratch) = started();
        let of_one = shown(&editor);
        spaces.enter_none(&mut editor, scratch).unwrap();
        let notes = editor.add_buffer(Buffer::from_text("notes", "n"));
        editor.show(notes);
        // Off and on from there: they stay in the frame.
        spaces.turn_off(&mut editor, scratch).unwrap();
        assert!(spaces.is_off() && !spaces.none_in_front());
        assert_eq!(shown(&editor), ["notes"]);
        spaces.turn_on(&mut editor, scratch).unwrap();
        assert!(spaces.none_in_front());
        assert_eq!(shown(&editor), ["notes"]);
        spaces.enter(&mut editor, one).unwrap();
        assert_eq!(shown(&editor), of_one);
        // Off from a space: the same windows.
        spaces.turn_off(&mut editor, scratch).unwrap();
        assert_eq!(shown(&editor), ["notes"]);
        spaces.turn_on(&mut editor, scratch).unwrap();
        assert_eq!(spaces.current(), Some(one));
    }

    #[test]
    fn a_prompt_refuses_both_ways_and_changes_nothing() {
        let (mut editor, mut spaces, [one, two], scratch) = started();
        editor.ask("Sure? ", "undo").unwrap();
        assert_eq!(spaces.enter_none(&mut editor, scratch), Err(Refused));
        assert_eq!(spaces.current(), Some(one));
        editor.quit();
        spaces.enter_none(&mut editor, scratch).unwrap();
        editor.ask("Sure? ", "undo").unwrap();
        assert_eq!(spaces.enter(&mut editor, two), Err(Refused));
        assert!(spaces.none_in_front());
        editor.quit();
        spaces.turn_off(&mut editor, scratch).unwrap();
        spaces.turn_on(&mut editor, scratch).unwrap();
        assert!(spaces.none_in_front());
    }

    #[test]
    fn a_restarts_windows_with_a_session_in_no_space_are_no_spaces() {
        let (mut editor, mut spaces, [one, two], scratch) = started();
        let restored = shown(&editor);
        assert!(spaces.starts_with_none());
        assert_eq!((spaces.current(), shown(&editor)), (None, restored.clone()));
        assert!(!spaces.starts_with_none(), "already");
        spaces.enter(&mut editor, one).unwrap();
        assert_eq!(spaces.current(), Some(one));
        spaces.enter(&mut editor, two).unwrap();
        assert!(!spaces.starts_with_none(), "the person entered a space");
        spaces.enter_none(&mut editor, scratch).unwrap();
        assert_eq!(shown(&editor), restored);
    }
}
