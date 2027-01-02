//! What a YAML text's lines say of its structure (ADR 0392, step 4): how deep a level is, read from
//! the lines under its keys, and the columns of the lines a line stands in, which `TAB` stops at.
//!
//! Must not depend on: `buffer` or `editor`, or the tree highlighting parses; it reads lines.
//!
//! - One walk over the lines tells code from what only looks like it: the text of a block scalar,
//!   after `|` or `>`, which is every line deeper than the one it starts on; a quoted text that goes
//!   on over lines; and what stands inside open `[` or `{`, whose lines go where they like.
//! - The width is how far the first line under a key stands in from it. Lines under a key that are
//!   list items say it only where no mapping does, as many files put a `- ` at the key's own column,
//!   or at another depth.
//! - No rules move YAML's lines, so a width is held against where `RET` puts those lines: it must
//!   misplace fewer than two thirds of the lines it does at the setting taken otherwise.

use super::{markers, scalar_header};
use crate::indent::from_text::{STEPS, TRIED, head};
use crate::indent::pass::measure;
use crate::indent::{Budget, LINE_LOOKBACK, Settings, Style};
use crate::rope::Rope;

/// A line of code: no blank one, no comment, and nothing inside a scalar or brackets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Code {
    /// The column it starts at.
    indent: usize,
    /// The column its content starts at, past its `- ` markers.
    content: usize,
    /// It starts with a `- `.
    item: bool,
    /// It is a key with nothing after it, whose block the next line starts.
    key: bool,
}

/// Where a walk over the lines is.
#[derive(Debug, Default)]
struct Walk {
    /// The quote a text goes on in over lines.
    quote: Option<u8>,
    /// How many `[` and `{` are open.
    open: usize,
    /// The column of the line a block scalar started on: every deeper line is its text.
    scalar: Option<usize>,
}

impl Walk {
    /// Reads the next line, without its line break: its code, if it is a line of it.
    fn read(&mut self, line: &str) -> Option<Code> {
        let lead = measure(line, crate::display_map::TabWidth::default());
        if lead.blank {
            return None;
        }
        if let Some(column) = self.scalar {
            if lead.column > column {
                return None;
            }
            self.scalar = None;
        }
        let text = &line.as_bytes()[lead.bytes..];
        if lead.column == 0 && (text.starts_with(b"---") || text.starts_with(b"...")) {
            *self = Self::default();
            return None;
        }
        let goes_on = self.quote.is_some() || self.open > 0;
        let (at, rest) = if goes_on { (0, text) } else { markers(text) };
        let code = self.code(rest);
        if goes_on || (code.is_empty() && at == 0) {
            return None;
        }
        if self.quote.is_none() && self.open == 0 && scalar_header(code) {
            self.scalar = Some(lead.column);
        }
        Some(Code {
            indent: lead.column,
            content: lead.column.saturating_add(at),
            item: at > 0,
            key: self.quote.is_none() && self.open == 0 && code.ends_with(b":"),
        })
    }

    /// `text` up to a comment and the blanks before it, with the quotes and brackets it opens and
    /// closes noted. A quote counts where a value may start, so `don't` opens none.
    fn code<'a>(&mut self, text: &'a [u8]) -> &'a [u8] {
        let mut at = 0;
        let mut before = b' ';
        while let Some(&byte) = text.get(at) {
            let starts = matches!(before, b' ' | b'\t' | b'[' | b'{' | b',');
            match (self.quote, byte) {
                (Some(b'"'), b'\\') => at += 1,
                (Some(quote), _) if byte == quote => self.quote = None,
                (Some(_), _) => {}
                (None, b'"' | b'\'') if starts => self.quote = Some(byte),
                (None, b'#') if matches!(before, b' ' | b'\t') => break,
                // A plain text may hold brackets; one that starts a value opens a collection.
                (None, b'[' | b'{') if starts || self.open > 0 => self.open += 1,
                (None, b']' | b'}') => self.open = self.open.saturating_sub(1),
                _ => {}
            }
            before = byte;
            at += 1;
        }
        text[..at.min(text.len())].trim_ascii_end()
    }
}

/// The setting the YAML `rope` is written with, or none if its text does not say, or `RET` puts two
/// thirds or more as many lines elsewhere by it as by `otherwise`, the setting it takes without.
pub(crate) fn from_text(rope: &Rope, otherwise: Settings) -> Option<Settings> {
    let steps = steps(&head(rope)?.to_string());
    let misses = |size: usize| steps.iter().filter(|&&step| step != size).count();
    let mut common: Vec<(usize, usize)> = (STEPS.iter())
        .map(|&size| (steps.len() - misses(size), size))
        .filter(|&(hits, _)| hits > 0)
        .collect();
    // Stable, so of two as common the smaller goes first.
    common.sort_by_key(|&(hits, _)| std::cmp::Reverse(hits));
    let without = misses(otherwise.indent_size());
    let &(_, size) = common
        .iter()
        .take(TRIED)
        .find(|&&(_, size)| misses(size) * 3 < without * 2)?;
    let size = u32::try_from(size).ok()?;
    Settings::new(size, Style::Spaces, otherwise.tab_width().get())
}

/// How far each line under a key of `text` stands in from the key: those that are keys or values
/// themselves, or if there are none, the list items.
fn steps(text: &str) -> Vec<usize> {
    let (mut mappings, mut lists) = (Vec::new(), Vec::new());
    let mut walk = Walk::default();
    let mut key: Option<usize> = None;
    for line in text.split('\n') {
        let Some(code) = walk.read(line) else {
            // Blank lines and comments may stand between a key and its block, and no document's end.
            if line.starts_with("---") || line.starts_with("...") {
                key = None;
            }
            continue;
        };
        if let Some(step) = key.and_then(|key| code.indent.checked_sub(key))
            && step > 0
        {
            if code.item { &mut lists } else { &mut mappings }.push(step);
        }
        key = code.key.then_some(code.content);
    }
    if mappings.is_empty() { lists } else { mappings }
}

/// The columns of the lines that each of `rows`, ascending, stands in, and of their content past
/// their `- ` markers: of the nearest code line before it that starts further out than the one
/// after, and so on out. One pass over the text before them, from at most [`LINE_LOOKBACK`] back;
/// none for a row past the budget.
pub(crate) fn enclosing(rope: &Rope, rows: &[usize], budget: &mut Budget) -> Vec<Vec<usize>> {
    let mut found = Vec::with_capacity(rows.len());
    let (Some(&first), Some(&last)) = (rows.first(), rows.last()) else {
        return found;
    };
    let from = outermost_before(rope, first);
    let to = rope.line_start(last);
    if budget.spend(to - from) {
        let text: String = rope.chunks_in_range(from..to).collect();
        let mut row = rope.offset_to_point(from).row;
        let mut walk = Walk::default();
        let mut open: Vec<Code> = Vec::new();
        let mut lines = text.split('\n');
        for &wanted in rows {
            while row < wanted {
                let line = lines.next().unwrap_or_default();
                if let Some(code) = walk.read(line) {
                    open.retain(|outer| outer.indent < code.indent);
                    open.push(code);
                }
                row += 1;
            }
            found.push(
                (open.iter())
                    .flat_map(|code| [code.indent, code.content])
                    .collect(),
            );
        }
    }
    found.resize(rows.len(), Vec::new());
    found
}

/// Where to start reading for the line `row`: the first line at column 0 that is at most
/// [`LINE_LOOKBACK`] back, as what stands in nothing, or the line's own start if there is none.
fn outermost_before(rope: &Rope, row: usize) -> usize {
    let end = rope.line_start(row);
    let from = rope.clip_offset(
        end.saturating_sub(LINE_LOOKBACK),
        crate::sum_tree::Bias::Left,
    );
    if from == 0 {
        return 0;
    }
    let text: String = rope.chunks_in_range(from..end).collect();
    let starts = text.match_indices('\n').map(|(at, _)| at + 1);
    let outer = |at: &usize| {
        let first = text.as_bytes().get(*at);
        first.is_some_and(|byte| !matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | b'#'))
    };
    starts.into_iter().find(outer).map_or(end, |at| from + at)
}

#[cfg(test)]
mod tests;
