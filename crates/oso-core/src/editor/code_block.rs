//! `C-c '` in Markdown (`markdown-edit-code-block`, ADR 0286, PR 3): the fenced code block at
//! point in a buffer of its own, `*Code: NAME [lang]*`, in the mode its info string's first
//! word names, as Org's src blocks name theirs; written back into the source when asked, or
//! dropped.
//!
//! Must not depend on: `command` or `keymap`; the commands call this.
//!
//! - The block is read as heading motion reads fences, from the buffer's start, within a walk
//!   budget: its opening fence's line to its closing fence's. One the text ends in is none to
//!   edit, as writing it back would close it where it was open.
//! - The edit buffer holds the code without the opening fence's indentation, its line breaks
//!   `\n`. Writing back gives each line that is not empty the indentation again, and each break
//!   the opening line's (`\r\n` or `\n`).
//! - The source's block is kept as a range and the text read: the range follows the source's
//!   edits, undos and reloads as a marker pair that holds nothing inserted at its ends, and
//!   writing back refuses unless the range still holds that text, byte for byte. What it writes
//!   becomes the text kept. All of it is one edit, one undo step, in the source; nothing goes to
//!   disk.
//! - A run of the fence's mark in the code as long as the fence would close it: both fences
//!   grow to one mark more than the longest run.
//! - The edit buffer takes what keeps the source from the agent channel, and its secret
//!   verdict: a source that may hold secrets gives an edit buffer that does. A secret yanked
//!   into it, or any it took, makes the source count as secret when written back.
//! - A link goes when either buffer is killed. A restart refuses while an edit buffer is open,
//!   as for any buffer with no file to read again.

use std::fmt;
use std::ops::Range;

use super::Editor;
use super::indent::src_mode;
use crate::buffer::{Buffer, BufferId, EditError, Mode, Replacement};
use crate::motion::{WalkBudget, markdown_code_block_at};
use crate::selection::{OffsetEdit, SelectionSet, follow_offset};
use crate::sum_tree::Bias;

#[cfg(test)]
mod tests;

/// Why no block was opened, written back or dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodeBlockError {
    /// The primary cursor is in no fenced code block of a Markdown buffer.
    NotInBlock,
    /// The block has no closing fence.
    Unclosed,
    /// The text up to the block's end is too long to read.
    TooFar,
    /// The selected buffer is no block's edit buffer.
    NotLinked,
    /// The source's block is not what was read.
    Changed,
    /// The agent channel may not change the source.
    NotForAgent,
    /// The edit failed.
    Edit(EditError),
}

impl fmt::Display for CodeBlockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotInBlock => "Not in a fenced code block",
            Self::Unclosed => "The code block has no closing fence",
            Self::TooFar => "Too much text up to the code block to read",
            Self::NotLinked => "Not a code block's buffer",
            Self::Changed => "The code block changed in its buffer; not written back",
            Self::NotForAgent => "The code block's buffer is not the agent's to change",
            Self::Edit(error) => return error.fmt(f),
        })
    }
}

impl From<EditError> for CodeBlockError {
    fn from(error: EditError) -> Self {
        Self::Edit(error)
    }
}

/// The blocks open in edit buffers.
#[derive(Default)]
pub(super) struct CodeBlocks {
    links: Vec<Link>,
}

/// An edit buffer and the block it was read from.
struct Link {
    edit: BufferId,
    source: BufferId,
    /// The block in the source: its opening fence's line's start to its closing fence's end.
    range: Range<usize>,
    /// What `range` held when read, or when last written back.
    text: String,
}

impl CodeBlocks {
    fn by_edit(&self, edit: BufferId) -> Option<&Link> {
        self.links.iter().find(|link| link.edit == edit)
    }

    /// Lets the links of `buffer` go, as it is killed.
    pub(super) fn forget(&mut self, buffer: BufferId) {
        (self.links).retain(|link| link.edit != buffer && link.source != buffer);
    }

    /// Moves the blocks in `buffer` through `steps`, each a step's edits: text inserted at an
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

    /// Moves the blocks in `buffer` through `map`, as a reload moves a cursor.
    pub(super) fn map(&mut self, buffer: BufferId, map: &mut impl FnMut(usize) -> usize) {
        for link in self.links.iter_mut().filter(|link| link.source == buffer) {
            let (start, end) = (map(link.range.start), map(link.range.end));
            link.range = start..end.max(start);
        }
    }
}

impl Editor {
    /// Opens the fenced code block at the primary cursor in a buffer of its own
    /// (`markdown-edit-code-block`, `C-c '`), or goes to the one it is open in.
    ///
    /// # Errors
    ///
    /// Nothing opens: a buffer not in Markdown, a cursor in no block, a block with no closing
    /// fence, or too much text up to its end to read.
    pub fn markdown_edit_code_block(&mut self) -> Result<(), CodeBlockError> {
        let (window, buffer) = self.current();
        let source = window.buffer();
        if buffer.mode() != Mode::Markdown || buffer.is_internal() {
            return Err(CodeBlockError::NotInBlock);
        }
        let rope = buffer.text();
        let at = window.selections.primary().cursor;
        let open = (self.code_blocks.links.iter()).find(|link| {
            link.source == source && (link.range.start..=link.range.end).contains(&at)
        });
        if let Some(edit) = open.map(|link| link.edit) {
            self.show(edit);
            return Ok(());
        }
        let line = rope.line_start(rope.offset_to_point(at).row);
        let lines = markdown_code_block_at(&buffer.display(), line, &mut WalkBudget::new())
            .ok_or(CodeBlockError::TooFar)?
            .ok_or(CodeBlockError::NotInBlock)?;
        let close = lines.close.ok_or(CodeBlockError::Unclosed)?;
        let range = lines.open..rope.line_end(rope.offset_to_point(close).row);
        let text: String = rope.chunks_in_range(range.clone()).collect();
        let parts = Parts::of(&text).ok_or(CodeBlockError::NotInBlock)?;
        let (code, cursor) = parts.code(&text, at.checked_sub(range.start));
        let word = parts.word(&text);
        let name = self.unique_name(&match word {
            Some(word) => format!("*Code: {} [{word}]*", buffer.name()),
            None => format!("*Code: {}*", buffer.name()),
        });
        let mut edit = Buffer::from_text(name, &code);
        edit.set_mode(src_mode(word));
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
        let link = Link {
            edit,
            source,
            range,
            text,
        };
        self.code_blocks.links.push(link);
        self.show(edit);
        self.windows[self.selected].selections = SelectionSet::new(cursor);
        Ok(())
    }

    /// The buffer whose block `buffer` edits, if it is a block's edit buffer.
    pub fn code_block_source(&self, buffer: BufferId) -> Option<BufferId> {
        self.code_blocks.by_edit(buffer).map(|link| link.source)
    }

    /// Writes the selected edit buffer's code back into its block (`C-x C-s` there), and with
    /// `close`, goes back to the source at the cursor's place and kills the edit buffer
    /// (`C-c '`).
    ///
    /// # Errors
    ///
    /// Nothing changes: no block's edit buffer, a block changed in the source since it was
    /// read, a read-only source, or for the agent channel, a source it may not change.
    pub fn write_back_code_block(&mut self, close: bool) -> Result<(), CodeBlockError> {
        let (window, edit) = self.current();
        let id = window.buffer();
        let link = (self.code_blocks.by_edit(id)).ok_or(CodeBlockError::NotLinked)?;
        let source = self.buffer(link.source).ok_or(CodeBlockError::NotLinked)?;
        let withheld =
            source.kept_from_agent_changes() || source.withheld_from_agents() || source.is_secret();
        if self.runs_for_agent() && withheld {
            return Err(CodeBlockError::NotForAgent);
        }
        let held = source.text();
        let kept = link.range.end <= held.len() && link.range.len() == link.text.len() && {
            let mut at = 0;
            held.chunks_in_range(link.range.clone()).all(|chunk| {
                at += chunk.len();
                link.text.as_bytes()[at - chunk.len()..at] == *chunk.as_bytes()
            })
        };
        if !kept {
            return Err(CodeBlockError::Changed);
        }
        let parts = Parts::of(&link.text).ok_or(CodeBlockError::Changed)?;
        let code: String = edit.text().chunks().collect();
        let cursor = window.selections.primary().cursor;
        let (text, at) = parts.rebuilt(&link.text, &code, cursor);
        let (source_id, start) = (link.source, link.range.start);
        let secret = edit.is_secret();
        let changed = trimmed(&link.text, &text);
        let edits = [Replacement {
            range: start + changed.start..start + changed.end_old,
            text: &text[changed.start..changed.end_new],
        }];
        if changed.start < changed.end_old || changed.start < changed.end_new {
            self.apply_edits(source_id, &edits)?;
        }
        if secret && (self.buffer_mut(source_id)).is_some_and(Buffer::treat_as_secret) {
            self.check_run_text(source_id);
            self.note_secret_shown();
        }
        if let Some(link) = self
            .code_blocks
            .links
            .iter_mut()
            .find(|link| link.edit == id)
        {
            link.range = start..start + text.len();
            link.text = text;
        }
        if let Some(edit) = self.buffer_mut(id) {
            edit.mark_saved(edit.content_id());
        }
        if close {
            self.code_blocks.forget(id);
            self.show(source_id);
            self.windows[self.selected].selections = SelectionSet::new(start + at);
            self.kill_buffer(id);
        }
        Ok(())
    }

    /// Kills the selected edit buffer and goes back to its source, writing nothing back
    /// (`C-c C-k` there).
    ///
    /// # Errors
    ///
    /// [`CodeBlockError::NotLinked`] if it is no block's edit buffer.
    pub fn drop_code_block(&mut self) -> Result<(), CodeBlockError> {
        let id = self.current().0.buffer();
        let source = self
            .code_block_source(id)
            .ok_or(CodeBlockError::NotLinked)?;
        self.code_blocks.forget(id);
        self.show(source);
        self.kill_buffer(id);
        Ok(())
    }

    /// `name`, or if a buffer has it, `name<2>`, `name<3>`…
    fn unique_name(&self, name: &str) -> String {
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

/// Where the parts of a block's text are: its opening line, its code and its closing line.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Parts {
    /// The opening line's leading blanks, which every line of code takes off.
    lead: Range<usize>,
    mark: u8,
    /// The opening fence's marks, and the closing one's.
    open: Range<usize>,
    close: Range<usize>,
    /// The code: past the opening line's break, to the closing line's start.
    code: Range<usize>,
    /// The opening line's break.
    ending: &'static str,
}

impl Parts {
    /// The parts of `text`, an opening fence's line to a closing fence's end; `None` if it is
    /// not one.
    fn of(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        let first = text.find('\n')?;
        let last = text.rfind('\n')? + 1;
        let blanks = |from: usize| {
            from + (bytes[from..].iter())
                .take_while(|&&byte| matches!(byte, b' ' | b'\t'))
                .count()
        };
        let lead = 0..blanks(0);
        let mark = *bytes.get(lead.end)?;
        let marks =
            |from: usize| from..from + bytes[from..].iter().take_while(|&&b| b == mark).count();
        let open = marks(lead.end);
        let close = marks(blanks(last));
        let ending = match first > 0 && bytes[first - 1] == b'\r' {
            true => "\r\n",
            false => "\n",
        };
        Some(Self {
            lead,
            mark,
            open,
            close,
            code: first + 1..last,
            ending,
        })
        .filter(|parts| matches!(mark, b'`' | b'~') && parts.open.len() >= 3)
    }

    /// The info string's first word, past a `{` and a `.`, to a blank, `,` or `}`.
    fn word<'a>(&self, text: &'a str) -> Option<&'a str> {
        let line = text[self.open.end..].lines().next().unwrap_or("");
        let word = line.trim_start_matches([' ', '\t']);
        let word = word
            .strip_prefix('{')
            .unwrap_or(word)
            .trim_start_matches([' ', '\t']);
        let word = word.strip_prefix('.').unwrap_or(word);
        let end = word.find([' ', '\t', ',', '}', '\r']).unwrap_or(word.len());
        Some(&word[..end]).filter(|word| !word.is_empty())
    }

    /// The code of `text` as its edit buffer shows it, and where `at`, an offset in `text` if
    /// after its start, goes in it: its line's start, past what was taken off, if in the code.
    fn code(&self, text: &str, at: Option<usize>) -> (String, usize) {
        let lead = &text.as_bytes()[self.lead.clone()];
        let mut code = String::with_capacity(self.code.len());
        let mut cursor = 0;
        let mut start = self.code.start;
        for line in text[self.code.clone()].split_inclusive('\n') {
            let body = line.trim_end_matches('\n').trim_end_matches('\r');
            let off = (body.bytes().zip(lead))
                .take_while(|(byte, lead)| byte == *lead)
                .count();
            if let Some(at) = at.filter(|at| (start..start + line.len()).contains(at)) {
                cursor = code.len() + at.saturating_sub(start + off).min(body.len() - off);
            }
            code.push_str(&body[off..]);
            code.push('\n');
            start += line.len();
        }
        (code, cursor)
    }

    /// `text` with its code replaced by `code` from an edit buffer, the fences grown if a run
    /// of their mark in it is as long as the opening one, and where `at`, an offset in `code`,
    /// goes in it.
    fn rebuilt(&self, text: &str, code: &str, at: usize) -> (String, usize) {
        let mark = char::from(self.mark);
        let longest = (code.split(|c| c != mark)).map(str::len).max().unwrap_or(0);
        let open = self.open.len().max(longest + 1);
        let close = self.close.len().max(open);
        let lead = &text[self.lead.clone()];
        let info = &text[self.open.end..self.code.start - self.ending.len()];
        let mut out = String::with_capacity(text.len() + code.len());
        out.push_str(lead);
        out.extend(std::iter::repeat_n(mark, open));
        out.push_str(info);
        out.push_str(self.ending);
        let mut cursor = None;
        let mut start = 0;
        for line in code.split_inclusive('\n') {
            let body = line.trim_end_matches('\n').trim_end_matches('\r');
            let lead = if body.is_empty() { "" } else { lead };
            if (start..start + line.len()).contains(&at) {
                cursor = Some(out.len() + lead.len() + (at - start).min(body.len()));
            }
            out.push_str(lead);
            out.push_str(body);
            out.push_str(self.ending);
            start += line.len();
        }
        let cursor = cursor.unwrap_or(out.len());
        out.push_str(&text[self.code.end..self.close.start]);
        out.extend(std::iter::repeat_n(mark, close));
        out.push_str(&text[self.close.end..]);
        (out, cursor)
    }
}

/// What differs between `old` and `new`: past their common start, before their common end.
struct Changed {
    start: usize,
    end_old: usize,
    end_new: usize,
}

/// The span of `old` that `new` replaces, past what they share at their ends, on char
/// boundaries.
fn trimmed(old: &str, new: &str) -> Changed {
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
