//! Parts of a buffer that are open in buffers of their own (`C-c '`): a Markdown file's code block (ADR 0286)
//! and a table's field (ADR 0384). Which buffer edits which part, and giving it back.
//!
//! Must not depend on: `command` or `keymap`, or what a part is: `code_block` and `cells` read and write
//! theirs.
//!
//! - The source's part is kept as a range and the text read: the range follows the source's
//!   edits, undos and reloads as a marker pair that holds nothing inserted at its ends, and
//!   writing back refuses unless the range still holds that text, byte for byte. What it writes
//!   becomes the text kept. All of it is one edit, one undo step, in the source; nothing goes to
//!   disk.
//! - The edit buffer takes what keeps the source from the agent channel, and its secret
//!   verdict: a source that may hold secrets gives an edit buffer that does. A secret yanked
//!   into it, or any it took, makes the source count as secret when written back.
//! - A link goes when either buffer is killed. A restart refuses while an edit buffer is open,
//!   as for any buffer with no file to read again.

use std::ops::Range;

use super::Editor;
use super::cells::TableLists;
use crate::buffer::{Buffer, BufferId, EditError, Replacement};
use crate::selection::{OffsetEdit, SelectionSet, follow_offset};
use crate::sum_tree::Bias;

/// What a buffer edits a part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PartKind {
    /// A fenced code block of a Markdown buffer.
    CodeBlock,
    /// A field of a table, and whether its window showed it whole.
    Field { open: bool },
}

impl PartKind {
    pub(super) fn is_code_block(self) -> bool {
        self == Self::CodeBlock
    }

    pub(super) fn is_field(self) -> bool {
        matches!(self, Self::Field { .. })
    }
}

/// Which kinds a caller means.
type Of = fn(PartKind) -> bool;

/// Why no part was written back or dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PartError {
    /// The selected buffer edits no part.
    NotLinked,
    /// The source's part is not what was read.
    Changed,
    /// The agent channel may not change the source.
    NotForAgent,
    /// The edit failed.
    Edit(EditError),
}

/// What buffers hold of others' texts, and follows their edits.
#[derive(Default)]
pub(super) struct Derived {
    pub(super) parts: EditedParts,
    /// The lists of tables' rows.
    pub(super) lists: TableLists,
}

/// The parts open in edit buffers.
#[derive(Default)]
pub(super) struct EditedParts {
    links: Vec<Link>,
}

/// An edit buffer and the part it was read from.
struct Link {
    kind: PartKind,
    edit: BufferId,
    source: BufferId,
    /// The part in the source.
    range: Range<usize>,
    /// What `range` held when read, or when last written back.
    text: String,
}

impl EditedParts {
    fn by_edit(&self, edit: BufferId) -> Option<&Link> {
        self.links.iter().find(|link| link.edit == edit)
    }

    /// Lets the links of `buffer` go, as it is killed.
    pub(super) fn forget(&mut self, buffer: BufferId) {
        (self.links).retain(|link| link.edit != buffer && link.source != buffer);
    }

    /// Moves the parts in `buffer` through `steps`, each a step's edits: text inserted at an
    /// end stays out.
    pub(super) fn follow(&mut self, buffer: BufferId, steps: &[Vec<OffsetEdit>]) {
        for link in self.links.iter_mut().filter(|link| link.source == buffer) {
            for edits in steps {
                let start = follow_offset(link.range.start, edits, Bias::Right);
                let end = follow_offset(link.range.end, edits, Bias::Left);
                link.range = start..end.max(start);
            }
        }
    }

    /// Moves the parts in `buffer` through `map`, as a reload moves a cursor.
    pub(super) fn map(&mut self, buffer: BufferId, map: &mut impl FnMut(usize) -> usize) {
        for link in self.links.iter_mut().filter(|link| link.source == buffer) {
            let (start, end) = (map(link.range.start), map(link.range.end));
            link.range = start..end.max(start);
        }
    }
}

impl Editor {
    /// The buffer whose part `buffer` edits, if it is the edit buffer of a part `of` a kind.
    pub(super) fn part_source(&self, buffer: BufferId, of: Of) -> Option<BufferId> {
        let link = self.derived.parts.by_edit(buffer);
        link.filter(|link| of(link.kind)).map(|link| link.source)
    }

    /// What `edit` edits a part of.
    pub(super) fn part_kind(&self, edit: BufferId) -> Option<PartKind> {
        self.derived.parts.by_edit(edit).map(|link| link.kind)
    }

    /// Where the part is that `edit` edits.
    pub(super) fn part_range(&self, edit: BufferId) -> Option<(BufferId, Range<usize>)> {
        let link = self.derived.parts.by_edit(edit)?;
        Some((link.source, link.range.clone()))
    }

    /// Goes to the edit buffer of the part of `source` at `at`, if one is open there.
    pub(super) fn show_open_part(&mut self, source: BufferId, at: usize) -> bool {
        let open = (self.derived.parts.links.iter()).find(|link| {
            link.source == source && (link.range.start..=link.range.end).contains(&at)
        });
        let Some(edit) = open.map(|link| link.edit) else {
            return false;
        };
        self.show(edit);
        true
    }

    /// Shows `edit` in the selected window, a buffer for the part of its buffer at `range`, which holds
    /// `text`, with the cursor at `cursor`.
    pub(super) fn open_part(
        &mut self,
        kind: PartKind,
        (range, text): (Range<usize>, String),
        (mut edit, cursor): (Buffer, usize),
    ) {
        let (window, buffer) = self.current();
        let source = window.buffer();
        if buffer.withheld_from_agents() {
            edit.withhold_from_agents();
        }
        if buffer.kept_from_agent_changes() {
            edit.keep_from_agent_changes();
        }
        if buffer.is_secret() {
            edit.treat_as_secret();
        }
        let edit = self.add_buffer(edit);
        self.derived.parts.links.push(Link {
            kind,
            edit,
            source,
            range,
            text,
        });
        self.show(edit);
        self.windows[self.selected].selections = SelectionSet::new(cursor);
    }

    /// The text that the part of the selected edit buffer had when it was read, if it is one `of` a kind and the
    /// source's still has it and may be changed.
    pub(super) fn part_to_write(&self, of: Of) -> Result<&str, PartError> {
        let id = self.current().0.buffer();
        let link = (self.derived.parts.by_edit(id).filter(|link| of(link.kind)))
            .ok_or(PartError::NotLinked)?;
        let source = self.buffer(link.source).ok_or(PartError::NotLinked)?;
        let withheld =
            source.kept_from_agent_changes() || source.withheld_from_agents() || source.is_secret();
        if self.runs_for_agent() && withheld {
            return Err(PartError::NotForAgent);
        }
        let held = source.text();
        let kept = link.range.end <= held.len() && link.range.len() == link.text.len() && {
            let mut at = 0;
            held.chunks_in_range(link.range.clone()).all(|chunk| {
                at += chunk.len();
                link.text.as_bytes()[at - chunk.len()..at] == *chunk.as_bytes()
            })
        };
        match kept {
            true => Ok(&link.text),
            false => Err(PartError::Changed),
        }
    }

    /// Writes `text` as the part of the selected edit buffer, once [`Self::part_to_write`] gave it, and with
    /// `close`, goes back to the source with the cursor `at` bytes into the part and kills the edit buffer.
    pub(super) fn write_part(
        &mut self,
        (text, at): (String, usize),
        close: bool,
    ) -> Result<(), PartError> {
        let (window, edit) = self.current();
        let (id, secret) = (window.buffer(), edit.is_secret());
        let link = self.derived.parts.by_edit(id).ok_or(PartError::NotLinked)?;
        let (source, start) = (link.source, link.range.start);
        let changed = trimmed(&link.text, &text);
        let edits = [Replacement {
            range: start + changed.start..start + changed.end_old,
            text: &text[changed.start..changed.end_new],
        }];
        if changed.start < changed.end_old || changed.start < changed.end_new {
            self.apply_edits(source, &edits).map_err(PartError::Edit)?;
        }
        if secret && (self.buffer_mut(source)).is_some_and(Buffer::treat_as_secret) {
            self.check_run_text(source);
            self.note_secret_shown();
        }
        let links = &mut self.derived.parts.links;
        if let Some(link) = links.iter_mut().find(|link| link.edit == id) {
            link.range = start..start + text.len();
            link.text = text;
        }
        if let Some(edit) = self.buffer_mut(id) {
            edit.mark_saved(edit.content_id());
        }
        if close {
            self.derived.parts.forget(id);
            self.show(source);
            self.windows[self.selected].selections = SelectionSet::new(start + at);
            self.kill_buffer(id);
        }
        Ok(())
    }

    /// Kills the selected edit buffer of a part `of` a kind and goes back to its source, writing nothing back.
    pub(super) fn drop_part(&mut self, of: Of) -> Result<(), PartError> {
        let id = self.current().0.buffer();
        let source = self.part_source(id, of).ok_or(PartError::NotLinked)?;
        self.derived.parts.forget(id);
        self.show(source);
        self.kill_buffer(id);
        Ok(())
    }

    /// `name`, or if a buffer has it, `name<2>`, `name<3>`…
    pub(super) fn unique_name(&self, name: &str) -> String {
        let mut unique = name.to_owned();
        let mut n = 1;
        while self
            .buffers
            .iter()
            .any(|(_, buffer)| buffer.name() == unique)
        {
            n += 1;
            unique = format!("{name}<{n}>");
        }
        unique
    }
}

/// What differs between `old` and `new`: past their common start, before their common end.
pub(super) struct Changed {
    pub(super) start: usize,
    pub(super) end_old: usize,
    pub(super) end_new: usize,
}

/// The span of `old` that `new` replaces, past what they share at their ends, on char
/// boundaries.
pub(super) fn trimmed(old: &str, new: &str) -> Changed {
    let mut start = (old.bytes().zip(new.bytes()))
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let room = old.len().min(new.len()) - start;
    let mut end = (old.bytes().rev().zip(new.bytes().rev()))
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - end) || !new.is_char_boundary(new.len() - end) {
        end -= 1;
    }
    Changed {
        start,
        end_old: old.len() - end,
        end_new: new.len() - end,
    }
}
