//! Shell code in build files: which text of a Dockerfile's `RUN`, `CMD` and `ENTRYPOINT` another
//! grammar parses (ADR 0349); [`super::nested`] parses and paints it, as it does HTML's scripts.
//! [`recipe`] says it of a Makefile's, and [`just`] of a Justfile's.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and the host's tree, and runs
//! only on the worker.
//!
//! - A command in shell form is Bash's. Its joined line ends, the comment and blank lines between
//!   them, and its heredocs' markers are left out, so that Bash reads the one line the shell gets.
//! - A heredoc that is the whole command of a `RUN` is a script: Bash's, or if it starts with `#!`
//!   in the language of its interpreter, if oso parses that. Any other heredoc is a command's
//!   input, a string.
//! - An instruction longer than [`MAX_SHELL_BYTES`], its heredocs too, has plain commands, as a
//!   fence's limit.
//! - `SHELL` is not looked at. Children are walked with a `TreeCursor`, never by recursion.

use std::ops::Range;

use oso_core::buffer::Mode;
use oso_core::rope::Rope;
use tree_sitter::Node;

use super::nested::{Found, included, own_ranges};
use crate::language::Language;

pub(super) mod just;
pub(super) mod recipe;

/// The longest instruction whose command is highlighted, in bytes: a fence's limit.
const MAX_SHELL_BYTES: usize = super::fence::MAX_FENCE_BYTES;

/// The longest `#!` line read: a longer one names no interpreter.
const MAX_FIRST_LINE: usize = 128;

/// What another grammar parses of `node`, an instruction the Dockerfile's injection query found:
/// its command in shell form, or the heredoc that is its whole command.
pub(super) fn found<'tree>(text: &Rope, node: Node<'tree>) -> Found<'tree> {
    if node.byte_range().len() > MAX_SHELL_BYTES {
        return Found::Skip;
    }
    let (mut command, mut heredoc) = (None, None);
    let mut cursor = node.walk();
    if cursor.goto_first_child() {
        loop {
            let child = cursor.node();
            match child.kind() {
                "shell_command" => command = Some(child),
                "heredoc_block" if heredoc.is_none() => heredoc = Some(child),
                _ => {}
            }
            if !cursor.goto_next_sibling() {
                break;
            }
        }
    }
    let Some((parts, markers)) = command.map(|command| command_parts(text, command)) else {
        return Found::Skip;
    };
    let blank = parts
        .iter()
        .all(|part| bytes(text, part.clone()).all(|byte| byte.is_ascii_whitespace()));
    if !blank {
        let ranges = parts.into_iter().flat_map(|part| included(text, part));
        return Found::Code(ranges.collect(), Language::Bash);
    }
    let script = heredoc
        .filter(|_| markers == 1)
        .and_then(|block| block.named_child(0))
        .filter(|content| content.kind() == "heredoc_content");
    match script.and_then(|script| Some((script, script_language(text, script)?))) {
        Some((script, language)) => Found::Code(own_ranges(script), language),
        None => Found::Skip,
    }
}

/// The parts of `command` the shell reads, in order, and how many heredocs it opens. A blank line
/// after a joined line's end is left out too, as Docker leaves it out: Bash would end the command
/// there.
fn command_parts(text: &Rope, command: Node) -> (Vec<Range<usize>>, usize) {
    let (mut parts, mut markers) = (Vec::new(), 0);
    let mut from = command.start_byte();
    let mut cursor = command.walk();
    let mut more = cursor.goto_first_child();
    while more {
        let child = cursor.node();
        if child.is_named() {
            parts.push(from..child.start_byte());
            from = child.end_byte();
            if child.kind() == "heredoc_marker" {
                markers += 1;
            } else {
                from = past_blank_lines(text, from..command.end_byte());
            }
        }
        more = cursor.goto_next_sibling();
    }
    parts.push(from..command.end_byte());
    parts.retain(|part| part.start < part.end);
    (parts, markers)
}

/// The start of the first line of `range` that is not blank, or of its last.
fn past_blank_lines(text: &Rope, range: Range<usize>) -> usize {
    let mut start = range.start;
    for (at, byte) in (range.start..).zip(bytes(text, range)) {
        if byte == b'\n' {
            start = at + 1;
        } else if !byte.is_ascii_whitespace() {
            break;
        }
    }
    start
}

/// The language of `script`, a heredoc's text: Bash without a `#!` line, and with one its
/// interpreter's, if oso parses that.
fn script_language(text: &Rope, script: Node) -> Option<Language> {
    let first: Vec<u8> = bytes(text, script.byte_range())
        .take_while(|&byte| byte != b'\n')
        .take(MAX_FIRST_LINE + 1)
        .collect();
    if first.starts_with(b"#!") {
        Mode::for_interpreter(&first).and_then(Language::of)
    } else {
        Some(Language::Bash)
    }
}

/// The bytes of `range`, read from the rope as they are asked for.
fn bytes(text: &Rope, range: Range<usize>) -> impl Iterator<Item = u8> + '_ {
    text.chunks_in_range(range).flat_map(str::bytes)
}
