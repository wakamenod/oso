//! Shell code in a Makefile: which text of a recipe's line, of `$(shell …)` and of `!=` Bash's
//! grammar parses, and what in it keeps Make's colours (ADR 0349).
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and the host's tree, and runs
//! only on the worker.
//!
//! - Each recipe line, with those it goes on in, is read alone, without the `@`, `-` and `+` it
//!   starts with.
//! - `$$` is the shell's `$`: Bash reads one of the two.
//! - A variable or a call of Make's, `$(CC)`, keeps its colours. Bash reads its name's first
//!   letter in its place, so that the word after it is not taken for the command: a whole name
//!   may be a word of the shell's, as in `$(if …)`.
//! - `$(shell …)` in such text is Bash's own `$(…)`, its command read with the text around it.
//! - A text longer than [`MAX_SHELL_BYTES`], as a fence's limit, or of more than [`MAX_PARTS`] has
//!   Make's colours alone. The tree is walked with a `TreeCursor`, never by recursion.

use std::ops::Range;

use oso_core::rope::Rope;
use tree_sitter::Node;

use super::super::nested::{Found, included};
use super::{MAX_SHELL_BYTES, bytes};

/// The most parts one text is read in: a parser looks for its place among them again and again, so
/// that thousands on a line cost more than a slice.
const MAX_PARTS: usize = 1 << 10;

/// What Bash's grammar parses of `node`, a recipe line's text or a `$(shell …)`'s command.
pub(in super::super) fn found<'tree>(text: &Rope, node: Node<'tree>) -> Found<'tree> {
    if node.byte_range().len() > MAX_SHELL_BYTES {
        return Found::Skip;
    }
    let mut reading = Reading {
        text,
        from: node.start_byte(),
        parts: Vec::new(),
        kept: Vec::new(),
    };
    if node.kind() == "shell_text" {
        reading.from += bytes(text, node.byte_range())
            .take_while(|byte| matches!(byte, b'@' | b'-' | b'+' | b' ' | b'\t'))
            .count();
    }
    let mut cursor = node.walk();
    let mut more = cursor.goto_first_child();
    while more {
        more = reading.enter(cursor.node()) && cursor.goto_first_child();
        while !more {
            more = cursor.goto_next_sibling();
            if !more && !cursor.goto_parent() {
                break;
            }
        }
    }
    reading.cut(node.end_byte()..node.end_byte());
    let Reading {
        parts, mut kept, ..
    } = reading;
    if parts.is_empty() || parts.len() > MAX_PARTS {
        return Found::Skip;
    }
    kept.sort_unstable_by_key(|range| range.start);
    let ranges = parts.into_iter().flat_map(|part| included(text, part));
    Found::Shell(ranges.collect(), kept)
}

/// What Bash reads of a text, as far as its tree is walked.
struct Reading<'text> {
    text: &'text Rope,
    /// The start of what is not yet in a part.
    from: usize,
    parts: Vec<Range<usize>>,
    kept: Vec<Range<usize>>,
}

impl Reading<'_> {
    /// Leaves `range` out.
    fn cut(&mut self, range: Range<usize>) {
        if self.from < range.start {
            self.parts.push(self.from..range.start);
        }
        self.from = self.from.max(range.end);
    }

    /// Reads `node`, and says whether to go on into its children.
    fn enter(&mut self, node: Node) -> bool {
        let range = node.byte_range();
        match node.kind() {
            "escape"
            | "variable_reference"
            | "substitution_reference"
            | "automatic_variable"
            | "function_call"
            | "shell_function"
                if self.starts_with(&range, b"$$") =>
            {
                self.cut(range.start..range.start + 1);
                true
            }
            "variable_reference"
            | "substitution_reference"
            | "automatic_variable"
            | "function_call" => {
                // `$(`, then the name; `$@` has its sign there, and `$<` would redirect.
                let open = self.starts_with(&range, b"$(") || self.starts_with(&range, b"${");
                let mut name = range.start + if open { 2 } else { 1 };
                if self.starts_with(&(name..range.end), b"<") {
                    name = range.start;
                }
                self.cut(range.start..name);
                self.cut(name + 1..range.end);
                self.kept.push(range);
                false
            }
            "shell_function" => {
                // `$(`, the command, and `)`.
                let command = node
                    .named_child(0)
                    .map_or(range.end..range.end, |command| command.byte_range());
                self.cut(range.start + 2..command.start);
                self.kept.push(range.start..command.start);
                self.kept.push(command.end..range.end);
                true
            }
            _ => true,
        }
    }

    fn starts_with(&self, range: &Range<usize>, start: &[u8]) -> bool {
        bytes(self.text, range.clone())
            .take(start.len())
            .eq(start.iter().copied())
    }
}
