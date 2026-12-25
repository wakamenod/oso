//! A native session's tool rows as text and faces (ADR 0165, "The rows' look"): a call's one
//! line, its mark, its icon, its name and what it works on, then, unfolded, its input and
//! its result or its change; and calls that share a row.
//!
//! Must not depend on: the theme, the UI or files; plain functions over a row.
//!
//! - A row's mark is in its row's first column, where no text of Claude's or of a tool's
//!   stands: what an unfolded call shows is four columns further in, and a nested row, a
//!   subagent's or an open row's call, has oso's [`GUIDE`] there.
//! - On a row and in what it shows, what Claude or a tool says is dim, and oso's own words are
//!   not, so that neither a command nor a result can spell an outcome as oso says it. An outcome
//!   has a column of its own between the two (`columns`, ADR 0327).
//! - A change shows at most [`MAX_DIFF_SHOWN`] lines, each cut at [`MAX_DIFF_LINE`] bytes, and
//!   a result at most [`RESULT_LINES`]; either at most [`MAX_SHOWN_RESULT`] bytes of text.
//!   `RET` shows it whole. Only what is shown is walked, and a change's hunks counted.
//! - Answered questions are one line, cut to the row's width, which `TAB` opens on all that was
//!   asked and answered (ADR 0182, "Answered").

use std::path::Path;

use oso_core::editor::Approval;

use oso_core::minibuffer::cells_of;

use super::columns::Columns;
use super::{
    Face, GUIDE, Icon, MAX_TARGET, Rendered, blank_mark, capped, one_line, pictures, target,
};
use crate::sessions::driver::event::MAX_TEXT;
use crate::sessions::driver::event::call::{Hunk, Kind, Server, ToolResult};
use crate::sessions::native::rows::{Answered, Tool, ToolState};

/// The most lines of a result a row shows, its first.
pub(in crate::sessions::native) const RESULT_LINES: usize = 12;
/// The most of a result or a change a row shows, in bytes.
pub(in crate::sessions::native) const MAX_SHOWN_RESULT: usize = 8 << 10;
/// The most lines of a change a row shows, its first.
pub(in crate::sessions::native) const MAX_DIFF_SHOWN: usize = 40;
/// The most of a change's line a row shows, in bytes.
pub(in crate::sessions::native) const MAX_DIFF_LINE: usize = 1 << 10;

/// One call: its line, then, unfolded, its input and its result. Of answered questions, the
/// line is cut to `width` cells.
pub(super) fn tool_row(
    out: &mut Rendered,
    tool: &Tool,
    folded: bool,
    indent: &str,
    (directory, width): (&Path, usize),
) {
    let answered = (tool.answered.as_deref()).filter(|answered| !answered.is_empty());
    let opens = tool.result.as_ref().is_some_and(|result| {
        !result.text.is_empty() || !result.patch.is_empty() || !result.images.is_empty()
    }) || shown_input(tool).is_some()
        || answered.is_some();
    let (mark, face) = match (&tool.state, opens, folded) {
        // The person's turn, not the call's.
        (ToolState::Running, ..) if tool.waiting => ("… ", Face::Dim),
        (ToolState::Streaming | ToolState::Running, ..) => ("… ", Face::Running),
        (ToolState::Failed | ToolState::Denied(_), ..) => ("✗ ", Face::Error),
        (_, false, _) => ("· ", Face::Dim),
        (_, true, true) => ("▸ ", Face::Dim),
        (_, true, false) => ("▾ ", Face::Dim),
    };
    let start = out.text.len();
    head(out, indent, (mark, face), tool.kind);
    let mut after: Vec<(String, Option<Face>)> = Vec::new();
    if tool.input.cut {
        after.push(("input cut".to_owned(), Some(Face::Error)));
    }
    if tool.apart {
        after.push(("outside the project".to_owned(), Some(Face::Error)));
    }
    let progress = tool
        .progress
        .as_deref()
        .filter(|_| tool.state == ToolState::Running && !tool.waiting && tool.approved.is_none());
    after.extend(progress.map(|progress| (squeezed(&one_line(progress)), Some(Face::Dim))));
    after.extend(more_said(tool));
    let columns = Columns {
        name: shown_name(tool),
        result: came_of(tool),
        target: match answered {
            Some(answered) => folded_answers(answered),
            None => squeezed(&target(tool, directory)),
        },
        cut: answered.is_some(),
        file: one_file(tool).map(str::to_owned),
        after,
        faces: None,
    };
    let before = cells_of(&out.text[start..]);
    columns.put(out, before, width);
    out.put("\n", None);
    if !folded {
        call_body(out, tool, &format!("{indent}    "));
    }
}

/// Answered questions on one line (ADR 0182, "Answered"; the author's (a) on Q5): each
/// question's header, or the start of its text where it has none, and its answer, joined:
/// `Scope → The whole workspace · Lang → Rust`. Each part as a row's line shows text.
fn folded_answers(answered: &[Answered]) -> String {
    let said = |text: &str| squeezed(&one_line(text)).trim().to_owned();
    let parts: Vec<String> = (answered.iter())
        .map(|asked| {
            let header = said(&asked.header);
            let name = if header.is_empty() {
                said(&asked.question)
            } else {
                header
            };
            format!("{name} → {}", said(&asked.answer))
        })
        .collect();
    parts.join(" · ")
}

/// Answered questions opened: each one's header, its whole text, its options, numbered, and
/// the answer after `→`. oso's numbers and marks stand after `body`; Claude's and the person's
/// words three columns further in, never in theirs.
fn answered_body(out: &mut Rendered, answered: &[Answered], body: &str) {
    let words = format!("{body}   ");
    for asked in answered {
        if !asked.header.trim().is_empty() {
            out.lines(&asked.header, &words, Some(Face::Dim), Some(Face::Dim));
        }
        out.lines(&asked.question, &words, Some(Face::Dim), Some(Face::Dim));
        for (number, (label, about)) in asked.options.iter().enumerate() {
            marked(out, (body, &format!("{}  ", number + 1)), label, &words);
            if !about.is_empty() {
                out.lines(about, &words, Some(Face::Dim), Some(Face::Dim));
            }
        }
        marked(out, (body, "→  "), &asked.answer, &words);
    }
}

/// `text` after oso's `mark`, its first line on the mark's, the others after `words`.
fn marked(out: &mut Rendered, (body, mark): (&str, &str), text: &str, words: &str) {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    out.put(body, Some(Face::Dim));
    out.put(blank_mark(mark, first.is_empty()), None);
    out.put(first, Some(Face::Dim));
    out.put("\n", None);
    for line in lines {
        out.put(blank_mark(words, line.is_empty()), Some(Face::Dim));
        out.put(line, Some(Face::Dim));
        out.put("\n", None);
    }
}

/// How a tool row starts: its mark in its first column, and the icon of a tool of `kind`.
fn head(out: &mut Rendered, indent: &str, (mark, face): (&str, Face), kind: Kind) {
    out.put(indent, Some(Face::Dim));
    out.mark(mark, face);
    let (badge, icon) = badge(kind);
    out.tool_icon(badge, icon);
}

/// The path of the one file `tool` reads or changes, which its row says. A search's path may be a
/// directory's, and any other tool's may be anything's.
fn one_file(tool: &Tool) -> Option<&str> {
    let says_path = tool.input.items.is_none() && tool.plan.is_none();
    (tool.input.path.as_deref())
        .filter(|path| says_path && !path.is_empty())
        .filter(|_| matches!(tool.kind, Kind::Read | Kind::Edit))
}

/// The name of `tool` as its row has it: `server:tool` of an MCP server's (ADR 0327).
fn shown_name(tool: &Tool) -> String {
    let server = tool.server.as_ref();
    match server.filter(|server| !server.name.is_empty() && !server.tool.is_empty()) {
        Some(Server { name, tool }) => squeezed(&one_line(&format!("{name}:{tool}"))),
        None => squeezed(&one_line(&tool.name)),
    }
}

/// The badge of a tool of `kind` where marks are text, one plain character, one cell wide, with
/// the space after it, and what the tool does.
fn badge(kind: Kind) -> (&'static str, Icon) {
    match kind {
        Kind::Read => ("≡ ", Icon::Read),
        Kind::Edit => ("✎ ", Icon::Write),
        Kind::Run => ("$ ", Icon::Shell),
        Kind::Search => ("/ ", Icon::Search),
        Kind::Agent => ("@ ", Icon::Agent),
        Kind::Fetch => ("~ ", Icon::Web),
        Kind::Todo => ("☑ ", Icon::Task),
        Kind::Question => ("? ", Icon::Other),
        Kind::Plan | Kind::Channel | Kind::Other => ("* ", Icon::Other),
    }
}

/// An unfolded call's input and result, each line after `body`. Of answered questions, what
/// was asked and answered, and the result only if it failed, as it says the answers again.
fn call_body(out: &mut Rendered, tool: &Tool, body: &str) {
    let answered = (tool.answered.as_deref()).filter(|answered| !answered.is_empty());
    if let Some(answered) = answered {
        answered_body(out, answered, body);
    }
    if let Some(input) = shown_input(tool) {
        out.lines(&input, body, Some(Face::Dim), Some(Face::Dim));
    }
    let Some(result) = (tool.result.as_ref()).filter(|result| answered.is_none() || result.error)
    else {
        return;
    };
    if !result.patch.is_empty() {
        diff(out, result, body);
        return;
    }
    let face = Some(if result.error { Face::Error } else { Face::Dim });
    let (head, note) = first_lines(result);
    // A result of pictures alone shows their labels only (ADR 0231, step 8).
    if !head.is_empty() || result.images.is_empty() {
        out.lines(head, body, Some(Face::Dim), face);
    }
    if let Some(note) = note {
        out.lines(&note, body, Some(Face::Dim), None);
    }
    if !result.images.is_empty() {
        let read = (tool.kind == Kind::Read)
            .then_some(tool.input.path.as_deref())
            .flatten()
            .and_then(pictures::read_name);
        pictures::labels(out, &result.images, (read, tool.all_images), body);
    }
}

/// Calls of one tool that share a row: `Read ×3             a.rs, b.rs, c.rs`, then, unfolded, each
/// call as its own line under it, folded or not on its own.
pub(super) fn group_row(
    out: &mut Rendered,
    tools: &[Tool],
    folded: bool,
    indent: &str,
    (directory, width): (&Path, usize),
) {
    let count = |is: fn(&Tool) -> bool| tools.iter().filter(|tool| is(tool)).count();
    let running = count(|t| matches!(t.state, ToolState::Streaming | ToolState::Running));
    let waits = count(|t| t.waiting && t.state == ToolState::Running);
    let failed = count(|t| t.state == ToolState::Failed);
    let denied = count(|t| matches!(t.state, ToolState::Denied(_)));
    let mark = match (running > 0, failed + denied > 0, folded) {
        (true, ..) if running == waits => ("… ", Face::Dim),
        (true, ..) => ("… ", Face::Running),
        (_, true, _) => ("✗ ", Face::Error),
        (_, _, true) => ("▸ ", Face::Dim),
        (_, _, false) => ("▾ ", Face::Dim),
    };
    let Some(first) = tools.first() else {
        return;
    };
    let start = out.text.len();
    head(out, indent, mark, first.kind);
    let mut targets = String::new();
    for target in tools.iter().map(|tool| target(tool, directory)) {
        if target.is_empty() {
            continue;
        }
        if !targets.is_empty() {
            targets.push_str(", ");
        }
        targets.push_str(&target);
        if targets.len() > MAX_TARGET {
            break;
        }
    }
    let unfinished = count(|t| t.state == ToolState::Unfinished);
    let counts = [
        (count(|t| t.apart), "outside the project", Some(Face::Error)),
        (denied, "denied", Some(Face::Error)),
        (failed, "failed", Some(Face::Error)),
        (unfinished, "unfinished", Some(Face::Dim)),
    ];
    let columns = Columns {
        name: format!("{} ×{}", shown_name(first), tools.len()),
        target: squeezed(&one_line(&targets)),
        after: (counts.into_iter())
            .filter(|(n, ..)| *n > 0)
            .map(|(n, what, face)| (format!("{n} {what}"), face))
            .collect(),
        ..Columns::default()
    };
    let before = cells_of(&out.text[start..]);
    columns.put(out, before, width);
    out.put("\n", None);
    if folded {
        return;
    }
    let inner = format!("{indent}{GUIDE}");
    for (slot, tool) in tools.iter().enumerate() {
        let start = out.text.len();
        tool_row(out, tool, tool.folded, &inner, (directory, width));
        out.calls.push((slot, start..out.text.len()));
    }
}

/// What came of a call, in the column for it: oso's words alone, faint but for what went wrong, and
/// for a call whose end never came, which is quiet (ADR 0354).
fn came_of(tool: &Tool) -> Option<(String, Option<Face>)> {
    let said = |text: &str, face| Some((text.to_owned(), face));
    match &tool.state {
        ToolState::Streaming | ToolState::Running => None,
        ToolState::Denied(_) => said("denied", Some(Face::Error)),
        ToolState::Failed => said("error", Some(Face::Error)),
        ToolState::Unfinished => said("unfinished", Some(Face::Dim)),
        ToolState::Done => {
            let result = tool.result.as_ref()?;
            if !result.patch.is_empty() {
                let (added, removed) = result.changed;
                return said(&format!("+{added} −{removed}"), Some(Face::Faint));
            }
            // A picture's label says what it read (ADR 0231, step 8).
            let pictures = result.text.is_empty() && !result.images.is_empty();
            (tool.kind == Kind::Read && !pictures)
                .then(|| (counted(result.lines), Some(Face::Faint)))
        }
    }
}

/// What more is said of a call, after what it works on: that it waits for the person, how it was
/// approved or allowed, how much of it came, or why it was denied.
fn more_said(tool: &Tool) -> Option<(String, Option<Face>)> {
    let under_way = matches!(tool.state, ToolState::Running | ToolState::Done);
    // A plan's row alone says so in words; any other's block says so itself
    // (ADR 0308, as amended).
    if tool.waiting && tool.state == ToolState::Running && tool.kind == Kind::Plan {
        return Some(("waiting for you".to_owned(), Some(Face::Waiting)));
    }
    // The person's approval (part 3d), until it fails.
    if let Some((edited, after)) = tool.approved.filter(|_| under_way) {
        let edited = if edited { ", edited" } else { "" };
        let after = match after {
            Approval::Manual => "",
            Approval::AcceptEdits => ", accept edits",
            Approval::Auto => ", auto",
        };
        return Some((format!("approved{edited}{after}"), None));
    }
    // The space's orchestrator's allow (ADR 0186), until it fails.
    if let Some(allowed) = tool.allowed.as_ref().filter(|_| under_way) {
        return Some((one_line(allowed), None));
    }
    match &tool.state {
        ToolState::Streaming => Some((format!("{} bytes", tool.streamed), None)),
        ToolState::Denied(why) => Some((squeezed(&one_line(why)), Some(Face::Error)))
            .filter(|(why, _)| !why.trim().is_empty()),
        _ => None,
    }
}

/// `text`, on one line, with its runs of spaces as one, so that none pads what follows to a
/// row of its own.
fn squeezed(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        let blank = c.is_whitespace();
        if !(blank && space) {
            line.push(if blank { ' ' } else { c });
        }
        space = blank;
    }
    line
}

/// The input an unfolded call shows above its result: a command its line did not show whole,
/// or an unknown tool's input.
fn shown_input(tool: &Tool) -> Option<String> {
    if tool.kind == Kind::Run {
        let command = tool.input.text.as_deref()?;
        let long = command.contains('\n') || command.len() > MAX_TARGET;
        return long.then(|| format!("$ {command}"));
    }
    tool.input.detail.clone()
}

/// A change's first lines, each after its number:
/// an added or a kept line's in the file as it is now, a removed one's as it was.
fn diff(out: &mut Rendered, result: &ToolResult, body: &str) {
    // At most this many hunks show a line.
    let hunks = result.patch.iter().take(MAX_DIFF_SHOWN);
    let digits = hunks.clone().map(last_number).max().unwrap_or(0);
    let digits = digits.to_string().len().max(4);
    let total: usize = result.patch.iter().map(|hunk| hunk.lines.len()).sum();
    let (mut shown, mut bytes) = (0, MAX_SHOWN_RESULT);
    for (at, hunk) in hunks.enumerate() {
        if shown == MAX_DIFF_SHOWN || bytes == 0 {
            break;
        }
        if at > 0 {
            out.put(&format!("{body}{:>digits$}\n", "⋮"), Some(Face::Dim));
        }
        let (mut old, mut new) = (hunk.old_start, hunk.new_start);
        for line in &hunk.lines {
            if shown == MAX_DIFF_SHOWN || bytes == 0 {
                break;
            }
            shown += 1;
            let sign = line.chars().next().unwrap_or(' ');
            let (face, number) = match sign {
                '+' => (Some(Face::Added), Some(&mut new)),
                '-' => (Some(Face::Removed), Some(&mut old)),
                ' ' => {
                    old = old.saturating_add(1);
                    (None, Some(&mut new))
                }
                // Such as `\ No newline at end of file`, which is no line of the file.
                _ => (Some(Face::Dim), None),
            };
            let number = number.map_or(String::new(), |number| {
                let shown = number.to_string();
                *number = number.saturating_add(1);
                shown
            });
            let (sign, rest) = match face {
                Some(Face::Dim) => (' ', line.as_str()),
                _ => (sign, line.get(1..).unwrap_or("")),
            };
            let (kept, cut) = capped(rest, MAX_DIFF_LINE.min(bytes));
            bytes -= kept.len();
            // A changed line's face is on its indent, which its band is drawn by, and on its
            // sign and text; its number is not in it, so that no text can pass for one.
            let numbered = format!("{number:>digits$} ");
            let signed = format!("{sign} ");
            let (numbered, signed) = match (kept.is_empty(), sign) {
                (true, ' ') => (numbered.trim_end(), ""),
                (true, _) => (numbered.as_str(), signed.trim_end()),
                _ => (numbered.as_str(), signed.as_str()),
            };
            out.put(body, face.or(Some(Face::Dim)));
            out.put(numbered, Some(Face::Dim));
            out.put(signed, face);
            out.put(kept, face);
            if cut {
                out.put("…", face);
            }
            out.put("\n", None);
        }
    }
    if total > shown {
        let more = more(total - shown);
        out.put(body, Some(Face::Dim));
        out.put(&more, None);
        out.put("\n", None);
    }
}

/// The largest line number `hunk` shows.
fn last_number(hunk: &Hunk) -> u64 {
    let lines = u64::try_from(hunk.lines.len()).unwrap_or(u64::MAX);
    hunk.old_start.max(hunk.new_start).saturating_add(lines)
}

/// `1 line`, `2 lines`.
fn counted(lines: usize) -> String {
    format!("{lines} line{}", if lines == 1 { "" } else { "s" })
}

/// What says that `lines` more are not shown.
fn more(lines: usize) -> String {
    format!("… {} more: RET shows all …", counted(lines))
}

/// A result's first [`RESULT_LINES`] lines, at most [`MAX_SHOWN_RESULT`] bytes of them, and
/// what says that there is more, or that its text was cut as it came. It walks only what it
/// shows.
pub(in crate::sessions::native) fn first_lines(result: &ToolResult) -> (&str, Option<String>) {
    let text = &result.text;
    let near = capped(text, MAX_SHOWN_RESULT).0;
    let end = (near.match_indices('\n').nth(RESULT_LINES - 1)).map_or(near.len(), |(at, _)| at);
    let head = &text[..end];
    if matches!(&text[end..], "" | "\n") && !result.cut {
        return (head, None);
    }
    let skipped = result.lines.saturating_sub(head.lines().count());
    let mib = MAX_TEXT >> 20;
    let note = match (skipped, result.cut) {
        (0, false) => "… cut: RET shows it all …".to_owned(),
        (0, true) => format!("… cut at {mib} MiB as it came …"),
        (skipped, false) => more(skipped),
        (skipped, true) => format!("… {} more, cut at {mib} MiB as it came …", counted(skipped)),
    };
    (head, Some(note))
}
