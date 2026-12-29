//! What the person sends to a session (ADR 0121, Q17): the text a send pastes, put together
//! from the parts a command gave against the session's directory, and why a send is refused.
//!
//! Must not depend on: the terminal, threads or I/O. These are pure functions over text that
//! run on the UI thread, at most [`MAX_BYTES`] at a time; the app pastes what they give, as
//! the person's bracketed paste, not submitted, escaped first by `escape` (ADR 0121,
//! "Composed text, as amended"), as all text oso composes for a session is.
//!
//! - `@region` is the place, then the text in a fence longer than any run of backticks in it.
//! - `@file:L-L` is the place only, `path:10-20`, which the agent reads itself.
//! - A note is the person's text as written, which goes with the rest, escaped with it.
//! - `@diagnostics` is a line for each of a language server's diagnostics,
//!   `path:line: severity: message`, the message's first line with its blanks as one
//!   (ADR 0138, step 11).
//! - `session-fix-error`'s part is the diagnostic, `path:line:column: severity`, then its
//!   message under a line that says a language server wrote it, in a fence of its own longer
//!   than any run of backticks in it, so that no message can pass as the lines or the ask after
//!   it, then its lines around as `@region` gives lines, then "Fix this error.".
//!
//! A path is relative to the session's directory when it is inside it, and absolute otherwise: to
//! opencode `file /PATH` then, as a text that starts with `/` may be a command there, for all its
//! escape (ADR 0341).
//! Control, bidirectional and invisible characters in it are written as `\u{…}`, so that a file
//! name can neither end a line of the form nor read as another. So are they in a server's
//! message, as the agent channel writes them (`channel::diagnostics::server_text`), but its
//! line breaks, which `session-fix-error` keeps.

use std::fmt::Write as _;
use std::path::Path;

use oso_core::diagnostic::first_line;
use oso_core::display_map::cell::is_invisible;
use oso_core::editor::{SendDiagnostic, SendExcerpt, SendPart, SendStopped};

use crate::channel::diagnostics::server_text;

use super::driver::Driver;
use super::state::{Reason, State};

/// The most a send pastes: 256 KiB (ADR 0121), the commands' own limit.
pub const MAX_BYTES: usize = crate::commands::agent_sessions::MAX_SEND_BYTES;

/// A send is larger than [`MAX_BYTES`]: `bytes` long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge {
    pub bytes: usize,
}

/// Where what is sent goes.
#[derive(Clone, Copy, Debug)]
pub struct To<'a> {
    /// The session's directory.
    pub directory: &'a Path,
    /// What it runs on.
    pub driver: Driver,
}

impl To<'_> {
    /// `path` as the session is given it.
    fn shown(self, path: &Path) -> String {
        let inside = path.strip_prefix(self.directory).unwrap_or(path);
        let shown = escaped(&inside.to_string_lossy());
        match self.driver.refuses_composed(&shown) {
            Some(_) => format!("file {shown}"),
            None => shown,
        }
    }
}

/// The text that pastes `parts` into a session, as it goes `to` it: each part in turn,
/// with a blank line between two. Refused past [`MAX_BYTES`].
pub fn compose(parts: &[SendPart], to: To<'_>) -> Result<String, TooLarge> {
    let mut out = String::new();
    for part in parts {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        match part {
            SendPart::Note(text) => out.push_str(text),
            SendPart::Excerpt(excerpt) => push_excerpt(&mut out, excerpt, to),
            SendPart::Diagnostics(diagnostics) => {
                for (index, diagnostic) in diagnostics.iter().enumerate() {
                    if index > 0 {
                        out.push('\n');
                    }
                    let first = first_line(&diagnostic.message).split_whitespace();
                    let first = first.collect::<Vec<_>>().join(" ");
                    let _ = write!(
                        out,
                        "{}:{}: {}: {}",
                        named(diagnostic, to),
                        diagnostic.line,
                        diagnostic.severity.word(),
                        server_text(&first, false)
                    );
                    if out.len() > MAX_BYTES {
                        return Err(TooLarge { bytes: out.len() });
                    }
                }
            }
            SendPart::FixError { diagnostic, around } => {
                let message = server_text(&diagnostic.message, true);
                let fence = fence(&message);
                let _ = writeln!(
                    out,
                    "{}:{}:{}: {}\nThe language server says:\n{fence}\n{message}\n{fence}",
                    named(diagnostic, to),
                    diagnostic.line,
                    diagnostic.column,
                    diagnostic.severity.word(),
                );
                push_excerpt(&mut out, around, to);
                out.push_str("\n\nFix this error.");
            }
            SendPart::Stopped(stopped) => push_stopped(&mut out, stopped, to),
        }
        if out.len() > MAX_BYTES {
            return Err(TooLarge { bytes: out.len() });
        }
    }
    Ok(out)
}

/// Pushes `excerpt`: its place, then its text in a fence longer than any run of backticks in
/// it, if it has its text.
fn push_excerpt(out: &mut String, excerpt: &SendExcerpt, to: To<'_>) {
    out.push_str(&place(excerpt, to));
    if let Some(text) = &excerpt.text {
        let fence = fence(text);
        let _ = write!(out, "\n{fence}\n{text}");
        if !text.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&fence);
    }
}

/// Pushes what a debugger told, in a fence: a program's names and values are no words of the person's.
fn push_stopped(out: &mut String, stopped: &SendStopped, to: To<'_>) {
    let _ = write!(out, "The {}", stopped.what);
    if let Some(at) = &stopped.place {
        let _ = write!(out, " at {}", place(at, to));
    }
    out.push_str(match stopped.what {
        "stack" => ", the innermost call first, with lines as built:",
        _ => ", as the debugger told:",
    });
    if let Some(text) = &stopped.text {
        let text: Vec<String> = text.lines().map(escaped).collect();
        let text = text.join("\n");
        let fence = fence(&text);
        let _ = write!(out, "\n{fence}\n{text}\n{fence}");
    }
}

/// The file of `diagnostic`, or its buffer's name.
fn named(diagnostic: &SendDiagnostic, to: To<'_>) -> String {
    match &diagnostic.path {
        Some(path) => to.shown(path),
        None => format!("buffer {}", escaped(&diagnostic.buffer)),
    }
}

/// Where `excerpt` is: `path:10-20`, or `path:10` for one line, the path as `to`
/// shows it. A buffer that visits no file is named as a buffer.
pub fn place(excerpt: &SendExcerpt, to: To<'_>) -> String {
    let lines = if excerpt.first == excerpt.last {
        excerpt.first.to_string()
    } else {
        format!("{}-{}", excerpt.first, excerpt.last)
    };
    match &excerpt.path {
        Some(path) => format!("{}:{lines}", to.shown(path)),
        None => format!("buffer {}, lines {lines}", escaped(&excerpt.buffer)),
    }
}

/// A fence of backticks longer than any run of them in `text`, and at least three.
pub fn fence(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for byte in text.bytes() {
        if byte == b'`' {
            run += 1;
            longest = usize::max(longest, run);
        } else {
            run = 0;
        }
    }
    "`".repeat(usize::max(3, longest + 1))
}

/// `text` with each control, bidirectional or invisible character written as `\u{…}`.
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() || is_invisible(c) {
            let _ = write!(out, "\\u{{{:x}}}", u32::from(c));
        } else {
            out.push(c);
        }
    }
    out
}

/// What the app knows of a session when the person sends to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standing {
    /// Its `claude` runs.
    pub running: bool,
    /// Its state, or `None` while no look at its screen has given one since it started.
    pub state: Option<State>,
    /// Its terminal does not echo: a password prompt (ADR 0120, Q17).
    pub echo_off: bool,
    /// The last look matched a `hold` rule: a full-screen view, such as a picker or the
    /// settings, holds the state.
    pub held: bool,
}

/// Why nothing may be pasted into the session `name` as it stands, or `None` if a paste may
/// go. A paste into an open dialog could choose one of its options, so a session that needs
/// input is refused, and so are one whose screen no look has judged yet and one a full-screen
/// view holds, where a paste could go to a picker or a setting. No state allows more than a
/// paste the person reads before pressing Enter.
pub fn refusal(name: &str, standing: Standing) -> Option<String> {
    if !standing.running || standing.state.is_some_and(State::ended) {
        return Some(format!("{name} is not running: session-resume first"));
    }
    if standing.echo_off {
        return Some(format!(
            "{name} waits for a password; nothing is pasted there"
        ));
    }
    let asks = match standing.state {
        None => {
            return Some(format!(
                "{name}'s screen is not judged yet; send again in a moment"
            ));
        }
        Some(State::NeedsInput(reason)) => reason,
        Some(_) if standing.held => {
            return Some(format!("{name} shows a full-screen view; close it first"));
        }
        Some(_) => return None,
    };
    let what = match asks {
        Reason::Permission => "is asking for permission",
        Reason::Question => "is asking a question",
        Reason::Plan => "is asking to approve a plan",
        Reason::Elicitation => "has an MCP server asking for input",
        Reason::Dialog => "shows a dialog",
        Reason::Startup => "is waiting at a startup screen",
    };
    Some(format!("{name} {what}; answer it first"))
}

/// What Claude Code's input box holds, as its screen shows it, for the one submit oso makes
/// (`review-ask`, ADR 0163).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputBox {
    /// Nothing typed: the prompt sign alone, or its `Try "…"` hint, whole or cut; or, read
    /// with each character's ink ([`input_box_drawn`]), a faint placeholder (ADR 0248).
    Empty,
    /// Text at the prompt sign, on one row or several: the person's draft, or an earlier paste.
    Held,
    /// No input box oso pastes into, and why.
    Other(NoBox),
}

/// Why the screen shows no input box oso pastes into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoBox {
    /// No two rules with rows between them, as a full-screen view or a screen not drawn yet
    /// shows, or a TUI that draws its box another way.
    NoRules,
    /// The box's first row does not start with the prompt sign: another mode (`!`, `#`), a
    /// dialog or a picker in its place.
    NoSign,
    /// A dialog's options or a slash command's menu: `❯ 1. Yes` or `❯ /…` at the sign, or a
    /// row under it with another sign, an option, or text without the box's indent.
    Menu,
}

impl NoBox {
    /// What the echo area says the session `name` shows, after "nothing was sent" is added.
    pub fn said(self, name: &str) -> String {
        match self {
            Self::NoRules => format!(
                "{name} shows no input box now: no prompt box between two rules on its screen"
            ),
            Self::NoSign => format!(
                "{name} shows no input box now: no prompt sign in its box (a dialog, a picker or \
                 another mode)"
            ),
            Self::Menu => {
                format!("{name} shows a dialog's options or a command menu at its prompt")
            }
        }
    }
}

/// The fewest columns the input box's rules span: the TUI draws them the terminal's width.
const MIN_BOX_RULE_CHARS: usize = 20;

/// The input box `rows` show, read from the bottom: the rows between the last two rules, the
/// first starting with the prompt sign `❯`, any others the box's two-space indent then text,
/// or blank. The rules are found as the state rules find them (`screen::last_two_rules`): a
/// run of `─`, or one with the session's name at its right end, as the TUI draws the top rule
/// of a session started with `--name`; then held to more than the state rules ask, as the text
/// model output can forge is: both at the row's start and at least [`MIN_BOX_RULE_CHARS`]
/// long, the bottom one `─` alone. A dialog, a picker, a mode with another sign, and a box
/// whose rows go on as a dialog's would (another sign, an option, no indent) read as
/// [`InputBox::Other`], so that oso pastes and submits nothing there.
pub fn input_box(rows: &[String]) -> InputBox {
    let Some((above, below)) = box_rules(rows) else {
        return InputBox::Other(NoBox::NoRules);
    };
    let inside = &rows[above + 1..below];
    let Some(first) = inside.first() else {
        return InputBox::Other(NoBox::NoRules);
    };
    let Some(rest) = first.strip_prefix('❯') else {
        return InputBox::Other(NoBox::NoSign);
    };
    // The sign is followed by a no-break space (U+00A0), which `trim` drops too.
    let rest = rest.trim();
    if option(rest) || rest.starts_with('/') || !inside[1..].iter().all(|row| draft_row(row)) {
        return InputBox::Other(NoBox::Menu);
    }
    if inside.len() == 1 && (rest.is_empty() || hint(rest)) {
        return InputBox::Empty;
    }
    InputBox::Held
}

/// How a character on the screen is drawn, as far as reading the input box cares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ink {
    /// Faint (SGR 2), as Claude Code draws a placeholder.
    pub dim: bool,
    /// Inverse (SGR 7), as Claude Code draws its cursor.
    pub inverse: bool,
}

/// What Claude Code's input box holds, as [`input_box`] reads it from the text of `rows`, but
/// with each character's ink in `inks` (row by row, character by character; a character with
/// none is plain): a box whose only text is its placeholder reads as empty (ADR 0248). Claude
/// Code draws the placeholder, its `Try "…"` hint or the prompt it suggests once a turn ends,
/// while the box holds nothing, faint, its first character inverse where the cursor stands on
/// it. Anything else, a single plain character among it, reads as [`InputBox::Held`], as a
/// draft lost is worse than a refusal.
pub fn input_box_drawn(rows: &[String], inks: &[Vec<Ink>]) -> InputBox {
    match input_box(rows) {
        InputBox::Held if placeholder_only(rows, inks) => InputBox::Empty,
        boxed => boxed,
    }
}

/// The text in Claude Code's input box, as [`input_box_drawn`] reads it, if it holds any: its
/// rows, the prompt sign and the one space after it taken off the first, the box's two-space
/// indent off the others, each without its trailing blanks, and no blank rows at the end.
pub fn box_draft(rows: &[String], inks: &[Vec<Ink>]) -> Option<Vec<String>> {
    if input_box_drawn(rows, inks) != InputBox::Held {
        return None;
    }
    let (above, below) = box_rules(rows)?;
    let inside = &rows[above + 1..below];
    let first = inside.first()?.strip_prefix('❯')?;
    let first = first.strip_prefix(['\u{a0}', ' ']).unwrap_or(first);
    let mut draft: Vec<String> = std::iter::once(first)
        .chain(
            inside[1..]
                .iter()
                .map(|row| row.strip_prefix("  ").unwrap_or(row)),
        )
        .map(|row| row.trim_end().to_owned())
        .collect();
    while draft.last().is_some_and(String::is_empty) {
        draft.pop();
    }
    Some(draft)
}

/// Whether the input box `rows` show, its rules found as [`input_box`] finds them, holds only a
/// placeholder by `inks`: after the prompt sign and its space, every character that is not
/// blank faint, but the first, which may be the cursor, inverse and not faint, with a faint one
/// right after it; and at least one faint.
fn placeholder_only(rows: &[String], inks: &[Vec<Ink>]) -> bool {
    let Some((above, below)) = box_rules(rows) else {
        return false;
    };
    let mut faint = false;
    for (at, row) in rows.iter().enumerate().take(below).skip(above + 1) {
        let row_inks = inks.get(at).map_or(&[][..], Vec::as_slice);
        let ink = |index: usize| row_inks.get(index).copied().unwrap_or_default();
        let chars: Vec<char> = row.chars().collect();
        let first = at == above + 1;
        // The sign and the space after it.
        let start = if first {
            if chars.first() != Some(&'❯') || !matches!(chars.get(1), Some(' ' | '\u{a0}')) {
                return false;
            }
            2
        } else {
            0
        };
        for (index, &ch) in chars.iter().enumerate().skip(start) {
            let drawn = ink(index);
            if drawn.dim && !drawn.inverse {
                faint = true;
                continue;
            }
            if ch.is_whitespace() && !drawn.inverse && !drawn.dim {
                continue;
            }
            // The cursor on the placeholder's first character.
            let cursor = first && index == start && drawn.inverse && !drawn.dim;
            let next = ink(index + 1);
            if !(cursor && next.dim && !next.inverse && chars.get(index + 1).is_some()) {
                return false;
            }
        }
    }
    faint
}

/// The rows of the input box's two rules, as [`input_box`] holds them: the last two, at the
/// row's start and at least [`MIN_BOX_RULE_CHARS`] long, the bottom one `─` alone.
fn box_rules(rows: &[String]) -> Option<(usize, usize)> {
    let (Some(above), Some(below)) = super::screen::last_two_rules(rows) else {
        return None;
    };
    let long =
        |row: &str| row.starts_with('─') && row.chars().nth(MIN_BOX_RULE_CHARS - 1).is_some();
    let plain = rows[below].trim_end().chars().all(|c| c == '─');
    (long(&rows[above]) && long(&rows[below]) && plain).then_some((above, below))
}

/// Whether Claude Code's input box, its rules read as [`input_box`] reads them, holds `text`,
/// a line of oso's own, and nothing else, on one row or wrapped over several, with no menu,
/// picker or list of suggestions under it: what oso's unasked submit of `/add-dir PATH` (ADR
/// 0185) or of a wake's line (ADR 0302) waits for. Each row must be the text's next characters
/// exactly, the box's indent aside; a row may break only where the text has a space, which the
/// break takes, or anywhere in a run with no space, as the TUI wraps. So a key the person typed
/// meanwhile, or a paste that did not arrive, holds it back.
pub fn holds_line(rows: &[String], text: &str) -> bool {
    let Some((above, below)) = box_rules(rows) else {
        return false;
    };
    let inside = &rows[above + 1..below];
    let Some(first) = inside.first().and_then(|row| row.strip_prefix('❯')) else {
        return false;
    };
    // A command's menu, a picker or suggestions list their rows under the box.
    let listed = (rows[below + 1..].iter()).any(|row| {
        let row = row.trim_start();
        row.starts_with(['❯', '/', '~', '.', '>'])
    });
    if listed {
        return false;
    }
    // The sign is followed by a no-break space.
    let first = first.strip_prefix(['\u{a0}', ' ']).unwrap_or(first);
    let mut rest = text;
    for (at, row) in std::iter::once(first)
        .chain(inside[1..].iter().map(String::as_str))
        .enumerate()
    {
        if at > 0 && row.trim().is_empty() {
            continue;
        }
        let row = match at {
            0 => row.trim_end(),
            _ => match row.strip_prefix("  ") {
                Some(row) => row.trim(),
                None => return false,
            },
        };
        if at > 0 {
            rest = rest.strip_prefix(' ').unwrap_or(rest);
        }
        let Some(after) = rest.strip_prefix(row) else {
            return false;
        };
        rest = after;
    }
    rest.is_empty()
}

/// Whether `text` is a dialog's option, `1. Yes`.
fn option(text: &str) -> bool {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && text[digits..].starts_with(". ")
}

/// Whether `row`, under the sign's row, goes on a draft or a wrapped paste: blank, or the box's
/// two-space indent then text that is neither another sign nor an option.
fn draft_row(row: &str) -> bool {
    if row.trim().is_empty() {
        return true;
    }
    (row.strip_prefix("  ")).is_some_and(|text| {
        let text = text.trim();
        !text.starts_with('❯') && !option(text)
    })
}

/// Whether `text` at an empty prompt is its hint, `Try "…"`, whole or cut with `…` in a
/// narrow terminal.
fn hint(text: &str) -> bool {
    text.strip_prefix("Try \"")
        .is_some_and(|hinted| hinted.ends_with('"') || hinted.ends_with('…'))
}

mod escape;
mod expanded;
mod names;
pub mod output;
pub mod shell;

pub use escape::{
    Command, after_draft, for_claude, for_driver, opens_mention, reference, starts_command,
};
pub use expanded::expanded;
pub use names::{Named, Names, ended, may_start, names};

#[cfg(test)]
mod drawn_tests;
#[cfg(test)]
mod tests;
