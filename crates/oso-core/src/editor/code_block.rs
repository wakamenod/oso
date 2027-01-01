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
//! - A run of the fence's mark in the code as long as the fence would close it: both fences
//!   grow to one mark more than the longest run.
//! - Which buffer edits which block, and giving it back, `parts` has.

use std::fmt;
use std::ops::Range;

use super::Editor;
use super::indent::src_mode;
#[cfg(test)]
use super::parts::trimmed;
use super::parts::{PartError, PartKind};
use crate::buffer::{Buffer, BufferId, EditError, Mode};
use crate::motion::{WalkBudget, markdown_code_block_at};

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

impl From<PartError> for CodeBlockError {
    fn from(error: PartError) -> Self {
        match error {
            PartError::NotLinked => Self::NotLinked,
            PartError::Changed => Self::Changed,
            PartError::NotForAgent => Self::NotForAgent,
            PartError::Edit(error) => Self::Edit(error),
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
        let at = window.selections.primary().cursor;
        if self.show_open_part(source, at) {
            return Ok(());
        }
        let (_, buffer) = self.current();
        let rope = buffer.text();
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
        self.open_part(PartKind::CodeBlock, (range, text), (edit, cursor));
        Ok(())
    }

    /// The buffer whose block `buffer` edits, if it is a block's edit buffer.
    pub fn code_block_source(&self, buffer: BufferId) -> Option<BufferId> {
        self.part_source(buffer, PartKind::is_code_block)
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
        let held = self.part_to_write(PartKind::is_code_block)?;
        let parts = Parts::of(held).ok_or(CodeBlockError::Changed)?;
        let (window, edit) = self.current();
        let code: String = edit.text().chunks().collect();
        let cursor = window.selections.primary().cursor;
        let written = parts.rebuilt(held, &code, cursor);
        Ok(self.write_part(written, close)?)
    }

    /// Kills the selected edit buffer and goes back to its source, writing nothing back
    /// (`C-c C-k` there).
    ///
    /// # Errors
    ///
    /// [`CodeBlockError::NotLinked`] if it is no block's edit buffer.
    pub fn drop_code_block(&mut self) -> Result<(), CodeBlockError> {
        Ok(self.drop_part(PartKind::is_code_block)?)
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
