//! Shell code in a Justfile: which text of a recipe and of a backtick another grammar parses, and
//! what in it keeps Just's colours (ADR 0349).
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and the host's tree, and runs
//! only on the worker.
//!
//! - Each recipe line, with those it goes on in after a `\`, is read alone, without the `@` and
//!   `-` it starts with. The grammar has a node for each line, so they are gathered here.
//! - A recipe that starts with `#!` is read whole, in its interpreter's language if oso parses
//!   that, each line without the recipe's indentation.
//! - A backtick is a command, and is read as a line is.
//! - An interpolation, `{{name}}`, keeps its colours. The first letter or digit in it is read in
//!   its place, so that the word after it is not taken for the command.
//! - A text longer than [`MAX_SHELL_BYTES`], or of too many parts, has Just's colours alone. When
//!   an edit cuts joined lines past that limit in two, those after it stay plain until they are
//!   edited.

use std::ops::Range;

use oso_core::rope::Rope;
use tree_sitter::Node;

use super::super::nested::Found;
use super::recipe::Reading;
use super::{MAX_SHELL_BYTES, bytes, script_language};
use crate::language::Language;

/// What another grammar parses of `node`, a recipe's body, one of its lines, or a backtick.
pub(in super::super) fn found<'tree>(text: &Rope, node: Node<'tree>) -> Found<'tree> {
    match node.kind() {
        "recipe_body" => script(text, node),
        "recipe_line" => command(text, node),
        _ => backtick(text, node),
    }
}

/// A recipe's whole body, if it starts with `#!`; its lines are looked at one by one if not.
fn script<'tree>(text: &Rope, body: Node<'tree>) -> Found<'tree> {
    let Some(first) = body.child_by_field_name("shebang") else {
        return Found::Skip;
    };
    let plain = Found::Plain(body.byte_range());
    if body.byte_range().len() > MAX_SHELL_BYTES {
        return plain;
    }
    let Some(language) = script_language(text, first) else {
        return plain;
    };
    let mut reading = Reading::new(text, first.start_byte());
    let mut end = first.end_byte();
    let mut cursor = body.walk();
    let mut more = cursor.goto_first_child();
    while more {
        let line = cursor.node();
        if line.kind() == "recipe_line" {
            // The line break is left in, and the indentation and the blank lines are not.
            let start = after_break(text, end, line.start_byte());
            reading.cut(start..line.start_byte());
            interpolations(&mut reading, text, line);
            end = line.end_byte();
        }
        more = cursor.goto_next_sibling();
    }
    match reading.finish(end) {
        Some((ranges, kept)) => Found::Within((ranges, language), kept, body.byte_range()),
        None => plain,
    }
}

/// `from`, or past the line break at it, if that is before `to`.
fn after_break(text: &Rope, from: usize, to: usize) -> usize {
    let breaks = bytes(text, from..to)
        .take(2)
        .take_while(|byte| matches!(byte, b'\r' | b'\n'));
    let mut end = from;
    for byte in breaks {
        end += 1;
        if byte == b'\n' {
            break;
        }
    }
    end
}

/// The lines `line` is joined with, itself among them.
fn command<'tree>(text: &Rope, line: Node<'tree>) -> Found<'tree> {
    let Some(body) = line.parent().filter(|body| body.kind() == "recipe_body") else {
        return Found::Skip;
    };
    let top = text.offset_to_point(body.start_byte()).row;
    let mut row = text.offset_to_point(line.start_byte()).row;
    let mut long = false;
    while row > top && !long && goes_on(text, row - 1) {
        row -= 1;
        long = line.start_byte() - text.line_start(row) > MAX_SHELL_BYTES;
    }
    let from = if long {
        line.start_byte()
    } else {
        text.line_start(row).max(body.start_byte())
    };
    let mut cursor = body.walk();
    if cursor.goto_first_child_for_byte(from).is_none() {
        return Found::Skip;
    }
    let mut reading: Option<Reading> = None;
    let (mut start, mut end) = (from, from);
    let mut next = None;
    loop {
        let node = cursor.node();
        if node.kind() == "recipe_line" {
            let at = text.offset_to_point(node.start_byte()).row;
            if next.is_some_and(|next| next != at) {
                break;
            }
            let reading = reading.get_or_insert_with(|| {
                start = node.start_byte();
                // A line it goes on in may start with a `-` of its own.
                let prefix = node.child(0).filter(|child| child.kind() == "line_prefix");
                Reading::new(text, prefix.map_or(start, |prefix| prefix.end_byte()))
            });
            interpolations(reading, text, node);
            end = node.end_byte();
            let last = text
                .offset_to_point(end.saturating_sub(1).max(node.start_byte()))
                .row;
            if !goes_on(text, last) || end - from > MAX_SHELL_BYTES {
                break;
            }
            next = Some(last + 1);
        }
        if !cursor.goto_next_sibling() {
            break;
        }
    }
    if long || end - start > MAX_SHELL_BYTES {
        return Found::Plain(line.start_byte()..end.max(line.end_byte()));
    }
    match reading.and_then(|reading| reading.finish(end)) {
        Some((ranges, kept)) => Found::Within((ranges, Language::Bash), kept, start..end),
        None => Found::Plain(start..end),
    }
}

/// Whether line `row` ends with a `\`, and so goes on in the next.
fn goes_on(text: &Rope, row: usize) -> bool {
    let start = text.line_start(row);
    let end = start + text.line_len(row);
    let mut last = bytes(text, end.saturating_sub(2).max(start)..end).collect::<Vec<_>>();
    if last.last() == Some(&b'\r') {
        last.pop();
    }
    last.last() == Some(&b'\\')
}

/// The command between a backtick's signs, which are one or three.
fn backtick<'tree>(text: &Rope, node: Node<'tree>) -> Found<'tree> {
    let range = node.byte_range();
    let signs = bytes(text, range.clone())
        .take(3)
        .take_while(|&byte| byte == b'`')
        .count();
    let signs = if signs == 3 { 3 } else { 1 };
    if range.len() > MAX_SHELL_BYTES || range.len() <= 2 * signs || node.has_error() {
        return Found::Skip;
    }
    let mut reading = Reading::new(text, range.start + signs);
    reading.kept.push(range.start..range.start + signs);
    reading.kept.push(range.end - signs..range.end);
    match reading.finish(range.end - signs) {
        Some((ranges, kept)) => Found::Within((ranges, Language::Bash), kept, range),
        None => Found::Skip,
    }
}

/// Leaves the interpolations of `line` out of `reading`, but for a letter or a digit of each.
fn interpolations(reading: &mut Reading, text: &Rope, line: Node) {
    let mut cursor = line.walk();
    let mut more = cursor.goto_first_child();
    while more {
        let node = cursor.node();
        if node.kind() == "interpolation" {
            let Range { start, end } = node.byte_range();
            let letter = bytes(text, start..end)
                .position(|byte| byte.is_ascii_alphanumeric())
                .map_or(end, |at| start + at);
            reading.cut(start..letter);
            reading.cut((letter + 1).min(end)..end);
            reading.kept.push(start..end);
        }
        more = cursor.goto_next_sibling();
    }
}
