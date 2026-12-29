//! Which buffer the person's references in a session's composer mean (ADR 0373): the last source
//! buffer they used in the windows of the space in front, with where they were in it.
//!
//! Must not depend on: `command` or `keymap`, the host or I/O.
//!
//! - A source is a file or an unsaved buffer of the person's. A terminal, a web page, a picture, a
//!   PDF, a file the agent channel is still opening and every buffer of oso's own are passed over,
//!   and so are the side window, the browser area and docked windows.
//! - The last used is the first in the editor's order of buffers (ADR 0171) that one of those
//!   windows shows or showed. The frame holds only the front space's windows.
//! - Where the person is in it is what a window that shows it says, the one selected last first,
//!   else what the window selected last that showed it kept.
//! - Only a window that shows it gives regions. What a window kept is not moved by later edits, and
//!   coming back to it shows no region.

use std::ops::Range;

use super::{Editor, HandedStop};
use crate::buffer::{Buffer, BufferId};
use crate::sum_tree::Bias;
use crate::window::Window;

/// The buffer a reference means, and where the person is in it.
#[derive(Clone)]
pub struct Source<'a> {
    /// The buffer's id.
    pub id: BufferId,
    /// The buffer.
    pub buffer: &'a Buffer,
    /// The primary cursor's offset.
    pub cursor: usize,
    /// The active regions, none of them empty, in the buffer's order.
    pub regions: Vec<Range<usize>>,
    /// What may go of the program debugged in the buffer's project, or why nothing, with the number of its
    /// last change (ADR 0371).
    pub stopped: Option<(u64, &'a Result<HandedStop, &'static str>)>,
}

impl std::fmt::Debug for Source<'_> {
    /// Without the buffer, whose text belongs in no log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Source")
            .field("id", &self.id)
            .field("cursor", &self.cursor)
            .field("regions", &self.regions)
            .finish_non_exhaustive()
    }
}

impl Editor {
    /// The last source buffer used in the frame's windows, or `None` if they showed none.
    pub fn reference_source(&self) -> Option<Source<'_>> {
        let (side, area) = (self.side_window(), self.area_windows());
        let windows: Vec<&Window> = (self.recent.iter())
            .filter(|id| Some(**id) != side && !area.contains(id))
            .filter_map(|id| self.window_by_id(*id))
            .filter(|window| window.docked().is_none())
            .collect();
        let by_id = self.buffers_by_id();
        self.buffer_order.iter().find_map(|id| {
            let buffer = by_id.get(&id).copied().filter(|buffer| is_source(buffer))?;
            let (cursor, regions) = place_in(&windows, id)?;
            Some(Source {
                id,
                buffer,
                cursor: buffer.text().clip_offset(cursor, Bias::Left),
                regions,
                stopped: self.debugged_beside(buffer),
            })
        })
    }
}

/// The cursor and the active regions in `buffer` of the first of `windows` that shows it, else the
/// cursor the first that showed it kept.
fn place_in(windows: &[&Window], buffer: BufferId) -> Option<(usize, Vec<Range<usize>>)> {
    if let Some(window) = windows.iter().find(|window| window.buffer() == buffer) {
        let set = &window.selections;
        let active = set.mark_active().is_active();
        let mut regions: Vec<Range<usize>> = (set.iter())
            .filter(|_| active)
            .map(|selection| selection.range())
            .filter(|range| !range.is_empty())
            .collect();
        regions.sort_unstable_by_key(|range| range.start);
        return Some((set.primary().cursor, regions));
    }
    let (_, place) = (windows.iter().copied())
        .find_map(|window| window.places().find(|(id, _)| *id == buffer))?;
    Some((place.selections.primary().cursor, Vec::new()))
}

/// Whether `buffer` is the person's text.
fn is_source(buffer: &Buffer) -> bool {
    !buffer.is_internal()
        && !buffer.is_terminal()
        && !buffer.is_page()
        && !buffer.is_viewed()
        && !buffer.agent_pending()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{FrameSize, Way};
    use crate::selection::{MarkActive, Selection, SelectionSet};

    fn editor() -> (Editor, [BufferId; 2]) {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 60,
            columns: 160,
        });
        let ids =
            ["a", "b"].map(|name| editor.add_buffer(Buffer::from_text(name, "one\ntwo\nthree\n")));
        (editor, ids)
    }

    fn named(editor: &Editor) -> (String, usize, Vec<Range<usize>>) {
        let source = editor.reference_source().unwrap();
        (
            source.buffer.name().to_owned(),
            source.cursor,
            source.regions,
        )
    }

    fn select(editor: &mut Editor, mark: usize, cursor: usize) {
        let selection = Selection {
            mark: Some(mark),
            ..Selection::at(cursor)
        };
        let mut set = SelectionSet::from_parts(vec![selection], 0).unwrap();
        set.set_mark_active(MarkActive::Active);
        editor.current_mut().0.selections = set;
    }

    #[test]
    fn the_selected_window_s_file_gives_its_cursor_and_region() {
        let (mut editor, [a, _]) = editor();
        editor.show(a);
        select(&mut editor, 1, 6);
        assert_eq!(
            named(&editor),
            ("a".into(), 6, std::iter::once(1..6).collect())
        );
        editor
            .current_mut()
            .0
            .selections
            .set_mark_active(MarkActive::Inactive);
        assert_eq!(named(&editor), ("a".into(), 6, vec![]), "no region shows");
    }

    #[test]
    fn oso_s_own_buffer_over_a_file_leaves_the_file_with_its_cursor_and_no_region() {
        let (mut editor, [a, _]) = editor();
        editor.show(a);
        select(&mut editor, 1, 6);
        editor.toggle_messages();
        assert_eq!(named(&editor), ("a".into(), 6, vec![]));
    }

    #[test]
    fn a_kept_cursor_past_a_text_cut_since_is_put_in_it() {
        let (mut editor, [a, _]) = editor();
        editor.show(a);
        select(&mut editor, 1, 13);
        editor.toggle_messages();
        let (_, buffer) = editor.buffers.iter_mut().find(|(id, _)| *id == a).unwrap();
        *buffer = Buffer::from_text("a", "é");
        assert_eq!(named(&editor), ("a".into(), 2, vec![]));
    }

    #[test]
    fn the_file_used_last_is_meant_whichever_window_it_was_in() {
        let (mut editor, [a, b]) = editor();
        // `a` was in the first window before `*Messages*`; `b` is in the second, used last.
        editor.show(a);
        editor.toggle_messages();
        let first = editor.window().id();
        let second = editor.split_window(Way::Across, true).unwrap();
        editor.show(b);
        editor.select_window(first);
        assert_eq!(named(&editor).0, "b", "the first window's `a` is older");
        // `a` again in the first window, then `*Messages*` over it.
        editor.show(a);
        editor.toggle_messages();
        assert_eq!(named(&editor).0, "a", "though `b` still shows");
        editor.select_window(second);
        assert_eq!(named(&editor).0, "b");
    }

    #[test]
    fn a_window_that_shows_the_file_comes_before_one_that_left_it() {
        let (mut editor, [a, _]) = editor();
        editor.show(a);
        select(&mut editor, 0, 1);
        let first = editor.window().id();
        editor.split_window(Way::Across, true).unwrap();
        select(&mut editor, 4, 7);
        editor.select_window(first);
        editor.toggle_messages();
        assert_eq!(
            named(&editor),
            ("a".into(), 7, std::iter::once(4..7).collect())
        );
    }

    #[test]
    fn a_file_no_window_showed_is_not_meant() {
        let (mut editor, _) = editor();
        editor.toggle_messages();
        assert_eq!(named(&editor).0, "*scratch*");
        let scratch = editor.reference_source().unwrap().id;
        editor.kill_buffer(scratch);
        let name = editor
            .reference_source()
            .map(|source| source.buffer.name().to_owned());
        assert!(name.is_none_or(|name| name != "a" && name != "b"));
    }
}
