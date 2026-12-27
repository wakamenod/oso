//! What a tool call gave, as the common events have it: its text, the lines its files' changes
//! added and removed, and its pictures (ADR 0341).
//!
//! Must not depend on: files, threads or the UI; plain functions over what `acp` read.
//!
//! - ACP gives a change as a file's text before and after. A side that was cut makes no hunks, as
//!   its end would read as removed, and nor does a diff that runs past [`TIME`].
//! - opencode calls a command that failed `completed`, and says its exit status or a signal's name beside
//!   it. Any but 0 is an error, but for a search that found nothing (`searches`).
//! - Where a command ended with an error and no status, a rule or the person refused it (ADR 0352).
//! - A picture's base64 is decoded here, on the thread that reads the line, up to [`MAX_IMAGE`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use similar::{Algorithm, DiffOp, capture_diff_slices_deadline, group_diff_ops};

use super::searches::finds_nothing_with_1;
use crate::carry::base64::unbase64;
use crate::sessions::driver::acp::fields::{Raw, Text};
use crate::sessions::driver::acp::tools::{Block, Diff, Picture, Piece, Status, ToolCall};
use crate::sessions::driver::event::call::{Hunk, MAX_DIFF_BYTES, MAX_DIFF_LINES, ToolResult};
use crate::sessions::driver::event::command::End;
use crate::sessions::driver::event::images::{
    Image, Images, KEPT, MAX_IMAGE, MAX_IMAGES, Source, file_name,
};
use crate::sessions::driver::event::{MAX_NAME, MAX_TEXT};

/// The most time the diffs of one result take in all.
const TIME: Duration = Duration::from_millis(200);
/// The lines shown around a change.
const CONTEXT: usize = 3;
/// The most of a diff's line kept, in bytes.
const MAX_DIFF_LINE: usize = MAX_TEXT / 64;

/// What `call`, one that ended, gave; `command` is what it ran, where it is known whole.
pub(super) fn result(call: &ToolCall, command: Option<&str>) -> ToolResult {
    let pieces = call.gave.iter().flat_map(|gave| &gave.read);
    let (mut text, mut cut) = (String::new(), false);
    let mut images = Images::default();
    let mut patch = Patch::new(Instant::now() + TIME);
    for piece in pieces {
        match piece {
            Piece::Block(Block::Text(more)) => cut |= !add(&mut text, more),
            Piece::Block(Block::File {
                text: Some(more), ..
            }) => cut |= !add(&mut text, more),
            Piece::Block(Block::Link { uri, .. }) => cut |= !add(&mut text, uri),
            Piece::Block(Block::Picture(_)) if images.read.len() == MAX_IMAGES => {
                images.unread += 1;
            }
            Piece::Block(Block::Picture(picture)) => {
                let image = image(picture, &call.id, images.read.len());
                images.read.push(image);
            }
            Piece::Diff(diff) => patch.add(diff),
            Piece::Block(Block::File { .. } | Block::Other(_)) | Piece::Other(_) => {}
        }
    }
    let patch = patch.hunks;
    let lines = || patch.iter().flat_map(|hunk| &hunk.lines);
    let count = |sign| lines().filter(|line| line.starts_with(sign)).count();
    let end = end(call, command.is_some());
    ToolResult {
        tool_use_id: call.id.clone(),
        error: call.status == Some(Status::Failed) || failed(&end, command),
        end,
        lines: text.lines().count(),
        cut: cut || call.gave.as_ref().is_some_and(|gave| gave.unread > 0),
        text,
        changed: (count('+'), count('-')),
        patch,
        images,
    }
}

/// How the command that `call` ran ended, by what opencode says of it: a signal's name, or an exit status. One
/// that went on in the background, or was interrupted, has neither. `shell`: it is known to be a command.
fn end(call: &ToolCall, shell: bool) -> End {
    let output = call.output.as_ref().and_then(Raw::value);
    let said = |key: &str| output.and_then(|output| output.get("metadata")?.get(key));
    let signal = said("signal").and_then(Value::as_str);
    if let Some(name) = signal.filter(|name| !name.is_empty()) {
        return End::Signal(name[..name.floor_char_boundary(MAX_NAME)].to_owned());
    }
    if let Some(status) = said("exit").and_then(Value::as_i64) {
        return End::Status(status);
    }
    let interrupted = said("interrupted") == Some(&Value::Bool(true));
    match call.status {
        Some(Status::Failed) if interrupted => End::NotKnown,
        Some(Status::Failed) if shell => End::Refused,
        Some(Status::Failed) => End::Error,
        _ => End::NotKnown,
    }
}

/// Whether `command` failed as it ended so.
fn failed(end: &End, command: Option<&str>) -> bool {
    match end {
        End::Signal(_) => true,
        End::Status(1) => !command.is_some_and(finds_nothing_with_1),
        End::Status(status) => *status != 0,
        _ => false,
    }
}

/// Adds `more` to `text` as lines of its own, within [`MAX_TEXT`]; whether it is all there.
fn add(text: &mut String, more: &Text) -> bool {
    if !text.is_empty() && text.len() < MAX_TEXT {
        text.push('\n');
    }
    let end = more.text.floor_char_boundary(MAX_TEXT - text.len());
    text.push_str(&more.text[..end]);
    end == more.text.len() && !more.cut
}

/// The hunks of a result's diffs, within their limits.
struct Patch {
    hunks: Vec<Hunk>,
    deadline: Instant,
    /// The lines and the bytes that may still come.
    lines: usize,
    bytes: usize,
}

impl Patch {
    fn new(deadline: Instant) -> Self {
        Self {
            hunks: Vec::new(),
            deadline,
            lines: MAX_DIFF_LINES,
            bytes: MAX_DIFF_BYTES,
        }
    }

    fn add(&mut self, diff: &Diff) {
        let none = Text::default();
        let old = diff.old.as_ref().unwrap_or(&none);
        if old.cut || diff.new.cut || Instant::now() >= self.deadline {
            return;
        }
        let old: Vec<&str> = old.text.split_inclusive('\n').collect();
        let new: Vec<&str> = diff.new.text.split_inclusive('\n').collect();
        let until = Some(self.deadline);
        let ops = capture_diff_slices_deadline(Algorithm::Myers, &old, &new, until);
        // One cut short reads as a change of nearly everything.
        if Instant::now() >= self.deadline {
            return;
        }
        for group in group_diff_ops(ops, CONTEXT) {
            if let Some(hunk) = self.hunk(&group, &old, &new) {
                self.hunks.push(hunk);
            }
        }
    }

    /// The hunk of `group`, as far as there is room; `None` when there is none.
    fn hunk(&mut self, group: &[DiffOp], old: &[&str], new: &[&str]) -> Option<Hunk> {
        let (first, last) = (group.first()?, group.last()?);
        let mut lines = Vec::new();
        let removed = |op: &DiffOp| old[op.old_range()].iter().map(|line| ('-', *line));
        let added = |op: &DiffOp| new[op.new_range()].iter().map(|line| ('+', *line));
        for op in group {
            let all: Vec<(char, &str)> = match op {
                DiffOp::Equal { .. } => (old[op.old_range()].iter())
                    .map(|line| (' ', *line))
                    .collect(),
                op => removed(op).chain(added(op)).collect(),
            };
            for (sign, line) in all {
                let line = line.trim_end_matches(['\n', '\r']);
                let line = &line[..line.floor_char_boundary(MAX_DIFF_LINE)];
                if self.lines == 0 || line.len() >= self.bytes {
                    self.lines = 0;
                    break;
                }
                self.lines -= 1;
                self.bytes -= line.len() + 1;
                // A lone return within a line would start a row of its own.
                lines.push(format!("{sign}{}", line.replace('\r', " ")));
            }
        }
        // From 1, as a file's lines are; 0 for a side with none.
        let span =
            |from: usize, to: usize| ((from + usize::from(to > from)) as u64, (to - from) as u64);
        let (old_start, old_lines) = span(first.old_range().start, last.old_range().end);
        let (new_start, new_lines) = span(first.new_range().start, last.new_range().end);
        (!lines.is_empty()).then_some(Hunk {
            old_start,
            old_lines,
            new_start,
            new_lines,
            lines,
        })
    }
}

/// The `n`th picture that call `id` gave. One whose call's id names no file is not kept.
fn image(picture: &Picture, id: &str, n: usize) -> Image {
    let unread = |source| Image {
        source,
        name: None,
        bytes: None,
        sent: None,
    };
    let Some(base64) = &picture.base64 else {
        return unread(Source::TooLarge { len: MAX_IMAGE + 1 });
    };
    let mime = picture.mime.strip_prefix("image/").unwrap_or_default();
    let kind = KEPT.into_iter().find(|kind| kind.name() == mime);
    let Some((kind, bytes)) = kind.zip(unbase64(base64)) else {
        return unread(Source::Unreadable);
    };
    let len = bytes.len();
    if len > MAX_IMAGE {
        return unread(Source::TooLarge { len });
    }
    let name = file_name(id, n, kind);
    Image {
        source: Source::Data { kind, len },
        bytes: name.is_some().then(|| Arc::from(bytes)),
        name,
        sent: None,
    }
}
