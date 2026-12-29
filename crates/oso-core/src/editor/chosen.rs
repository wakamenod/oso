//! The names and the files in a session's composer that the person chose from their list (ADR 0373), as
//! ranges that follow each edit, as the composer keeps no log of edits the host could read later.
//!
//! Must not depend on: `command` or `keymap`, or what the names mean, which is the host's.
//!
//! - An edit that goes into a range drops it. Text put in at either end stays outside: whether the
//!   name still ends there is for the host to see, as it reads the text again.
//! - An undo or a redo drops every range in its buffer, as the steps are not kept.

use std::ops::Range;
use std::path::{Path, PathBuf};

use super::Editor;
use crate::buffer::{Buffer, BufferId};
use crate::selection::OffsetEdit;
use crate::sum_tree::Bias;

/// The chosen ranges, each in its buffer, with the file's whole path for one that names a file.
#[derive(Debug, Default)]
pub(super) struct Chosen(Vec<(BufferId, Range<usize>, Option<PathBuf>)>);

impl Chosen {
    /// Moves the ranges in `buffer` through an edit's `steps`, each ascending in the text before it.
    pub(super) fn follow(&mut self, buffer: BufferId, steps: &[Vec<OffsetEdit>]) {
        self.0.retain_mut(|(of, range, _)| {
            *of != buffer
                || steps.iter().all(|edits| {
                    let moved = through(range, edits);
                    *range = moved.clone().unwrap_or_default();
                    moved.is_some()
                })
        });
    }

    /// Drops the ranges in `buffer`.
    pub(super) fn forget(&mut self, buffer: BufferId) {
        self.0.retain(|(of, ..)| *of != buffer);
    }
}

impl Editor {
    /// Notes that the person chose the name at `range` of `buffer`.
    pub fn mark_chosen(&mut self, buffer: BufferId, range: Range<usize>) {
        if !range.is_empty() && !self.is_chosen(buffer, &range) {
            self.chosen.0.push((buffer, range, None));
        }
    }

    /// Whether what is at `range` of `buffer`, exactly, was chosen and not changed since.
    pub fn is_chosen(&self, buffer: BufferId, range: &Range<usize>) -> bool {
        (self.chosen.0.iter()).any(|(of, chosen, _)| *of == buffer && chosen == range)
    }

    /// Notes that the `@PATH` at `range` of `buffer` was put in for the file at `path`, whole.
    pub(super) fn mark_file(&mut self, buffer: BufferId, range: Range<usize>, path: PathBuf) {
        self.chosen.0.push((buffer, range, Some(path)));
    }

    /// The files whose `@PATH` the list put in `buffer`, each once, in its text's order: those that
    /// still are words of their own there, as they were put in.
    pub fn chosen_files(&self, buffer: BufferId) -> Vec<&Path> {
        let Some(text) = self.buffer(buffer).map(Buffer::text) else {
            return Vec::new();
        };
        let blank = |range: Range<usize>| text.slice(range).to_string().trim().is_empty();
        let word = |range: &Range<usize>| {
            let before = text.clip_offset(range.start.saturating_sub(1), Bias::Left);
            let after = text.clip_offset((range.end + 1).min(text.len()), Bias::Right);
            blank(before..range.start) && blank(range.end..after)
        };
        let mut found: Vec<(usize, &Path)> = (self.chosen.0.iter())
            .filter(|(of, range, _)| *of == buffer && word(range))
            .filter_map(|(_, range, path)| Some((range.start, path.as_deref()?)))
            .collect();
        found.sort_unstable();
        let mut files: Vec<&Path> = Vec::with_capacity(found.len());
        for (_, path) in found {
            if !files.contains(&path) {
                files.push(path);
            }
        }
        files
    }

    /// Every file the list put in a composer, for the host to look at.
    pub fn all_chosen_files(&self) -> impl Iterator<Item = &Path> {
        self.chosen
            .0
            .iter()
            .filter_map(|(.., path)| path.as_deref())
    }

    /// Whether an open buffer of the file at `path` withholds its text, as one a secret was yanked
    /// into: the disk may hold the secret too.
    pub fn withholds_file(&self, path: &Path) -> bool {
        (self.buffers()).any(|(_, buffer)| buffer.is_secret() && buffer.path() == Some(path))
    }

    /// Forgets every name chosen in `buffer`, whose text the host replaces.
    pub fn forget_chosen(&mut self, buffer: BufferId) {
        self.chosen.forget(buffer);
    }
}

/// Where `range` is after `edits`, or `None` if one goes into it.
fn through(range: &Range<usize>, edits: &[OffsetEdit]) -> Option<Range<usize>> {
    let (mut added, mut removed) = (0, 0);
    for edit in edits {
        if edit.start >= range.end {
            break;
        }
        if edit.start + edit.old_len > range.start {
            return None;
        }
        added += edit.new_len;
        removed += edit.old_len;
    }
    Some(range.start + added - removed..range.end + added - removed)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::buffer::{Buffer, Replacement};

    fn composer(text: &str) -> (Editor, BufferId) {
        let mut editor = Editor::default();
        let id = editor.add_buffer(Buffer::from_text("*compose: x*", text));
        editor.show(id);
        (editor, id)
    }

    fn edit(editor: &mut Editor, id: BufferId, range: Range<usize>, text: &str) {
        editor
            .apply_edits(id, &[Replacement { range, text }])
            .unwrap();
    }

    #[test]
    fn text_typed_at_either_end_keeps_the_name_chosen() {
        let (mut editor, id) = composer("a @cursor");
        editor.mark_chosen(id, 2..9);
        edit(&mut editor, id, 9..9, " fails");
        assert!(editor.is_chosen(id, &(2..9)));
        edit(&mut editor, id, 2..2, "so ");
        assert!(editor.is_chosen(id, &(5..12)));
        edit(&mut editor, id, 0..5, "");
        assert!(editor.is_chosen(id, &(0..7)));
        assert!(!editor.is_chosen(id, &(0..6)), "the range exactly");
    }

    #[test]
    fn an_edit_that_goes_into_the_name_drops_it_alone() {
        for range in [0..1, 3..4, 6..7, 0..7, 2..2, 5..9] {
            let (mut editor, id) = composer("@cursor @cursor");
            editor.mark_chosen(id, 0..7);
            editor.mark_chosen(id, 8..15);
            edit(&mut editor, id, range.clone(), "x");
            let first = (0..16).any(|end| editor.is_chosen(id, &(0..end)));
            assert!(!first, "{range:?}");
            let len = editor.buffer(id).unwrap().text().len();
            assert_eq!(editor.is_chosen(id, &(len - 7..len)), range.end <= 8);
        }
    }

    #[test]
    fn another_buffer_an_undo_and_a_text_replaced_keep_nothing() {
        let (mut editor, id) = composer("@cursor");
        let other = editor.add_buffer(Buffer::from_text("other", "@cursor"));
        editor.mark_chosen(id, 0..7);
        assert!(!editor.is_chosen(other, &(0..7)));
        edit(&mut editor, other, 0..7, "");
        assert!(editor.is_chosen(id, &(0..7)));
        edit(&mut editor, id, 7..7, "x");
        editor.undo().unwrap();
        assert!(!editor.is_chosen(id, &(0..7)));
        editor.mark_chosen(id, 0..7);
        editor.forget_chosen(id);
        assert!(!editor.is_chosen(id, &(0..7)));
    }

    /// A file's `@PATH` follows edits, and counts while it is a word of its own, once however often.
    #[test]
    fn a_file_put_in_counts_while_it_is_a_word_of_its_own() {
        let (mut editor, id) = composer("@b.rs @a.rs @b.rs ");
        for (range, path) in [(12..17, "/w/b.rs"), (6..11, "/w/a.rs"), (0..5, "/w/b.rs")] {
            editor.mark_file(id, range, path.into());
        }
        let paths = |names: &[&'static str]| -> Vec<&Path> {
            names.iter().map(|&name| Path::new(name)).collect()
        };
        assert_eq!(editor.chosen_files(id), paths(&["/w/b.rs", "/w/a.rs"]));
        edit(&mut editor, id, 0..0, "see ");
        assert_eq!(editor.chosen_files(id), paths(&["/w/b.rs", "/w/a.rs"]));
        edit(&mut editor, id, 0..4, "x");
        assert_eq!(
            editor.chosen_files(id),
            paths(&["/w/a.rs", "/w/b.rs"]),
            "x@b.rs"
        );
        edit(&mut editor, id, 12..12, "x");
        assert_eq!(editor.chosen_files(id), paths(&["/w/b.rs"]), "@a.rsx");
        edit(&mut editor, id, 15..16, "");
        assert_eq!(editor.chosen_files(id), paths(&[]), "one goes into it");
    }

    proptest! {
        /// A range kept still holds the text it was chosen with.
        #[test]
        fn what_is_kept_is_what_was_chosen(
            cuts in prop::collection::vec((0usize..24, 0usize..6, "[a-c@]{0,4}"), 1..8),
        ) {
            const NAME: &str = "@cursor";
            let (mut editor, id) = composer("0123 @cursor 56789");
            editor.mark_chosen(id, 5..12);
            for (start, len, text) in cuts {
                let max = editor.buffer(id).unwrap().text().len();
                let start = start.min(max);
                edit(&mut editor, id, start..(start + len).min(max), &text);
                let whole = editor.buffer(id).unwrap().text().to_string();
                for (_, range, _) in &editor.chosen.0 {
                    prop_assert_eq!(&whole[range.clone()], NAME);
                }
            }
        }
    }
}
