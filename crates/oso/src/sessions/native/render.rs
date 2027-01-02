//! A native session's row as text and faces (ADR 0165, "The rows' look"): the person's
//! messages after `〉`, an agent's brief under a heading of its own, replies two columns in, thinking and tool calls as one line that `TAB`
//! unfolds (`tools`), an edit as a diff, and each turn's result as a dim line at the right.
//!
//! Must not depend on: the theme, the UI or files; the host maps [`Face`] to the theme's faces
//! and puts the text in the session's buffer.
//!
//! - A row's text ends with a newline, but an empty reply's, which may be empty. A row with a
//!   gap starts with a blank line, which sets it apart from the row before; a turn's result
//!   ends with one.
//! - Only oso's marks stand in a row's first two columns, a nested row's [`GUIDE`] among them: every line of a reply, a note or a
//!   tool's result is further in, whatever its text says, so none passes for a row of oso's.
//! - A reply is drawn as its Markdown says, its marks hidden ([`super::shown`]), with faces no
//!   row of oso's has, its tables for its window's width; its code's own highlighting lies over it.
//! - What comes from the model or a tool is shown as text, never read as anything: what is
//!   shown on a row's one line (a tool's name and target, a reason, a progress line) has its
//!   control characters turned to spaces, and is cut with `…`.
//! - Only what is shown is walked, so drawing a row costs what it shows, not what it holds.
//! - A reply that grows is drawn again from its last line only ([`tail`]).
//! - Paths under the session's directory are shown relative to it.
//! - A row in a finished turn folded to one line shows nothing; that line ends the row before
//!   the turn's rows ([`worked`], ADR 0200), with the labels of the pictures the turn's own calls
//!   brought under it.
//! - A message from another session is one dim line that names it, open its words two columns
//!   in beside a brief's bar (`peer`, ADR 0200); oso's wake, folded to one line, open its words
//!   two columns in, in oso's dim face (`wake`, ADR 0302).

use std::ops::Range;
use std::path::Path;

mod columns;
mod peer;
mod pictures;
mod queued;
mod reply;
mod runs;
mod sending;
mod shelled;
mod signs;
mod thought;
mod tools;
mod wake;
mod worked;

pub use pictures::{PictureLine, TURN_COLUMN, picture_at, picture_name, read_name};
pub use queued::{QueueKeys, queue_rows};
pub(super) use reply::{break_face, reply_lines};
pub use reply::{tables, tail};
pub use sending::sending_rows;
pub use shelled::shelled_rows;
pub use signs::Sign;
pub(super) use thought::first_line;
#[cfg(test)]
pub(super) use tools::{
    MAX_DIFF_LINE, MAX_DIFF_SHOWN, MAX_SHOWN_RESULT, RESULT_LINES, first_lines,
};

use super::capped;
use super::doing::took;
use super::ending::Ended;
use super::rows::{Kind, Row, Tool};
use super::shown::{LineStart, Style};
use super::when::When;
use crate::sessions::driver::event::call;
use crate::sessions::driver::event::turn::{Fault, How};
use crate::sessions::send::output::{outputs_of, parted};

/// What stands in the first two columns of a nested row, a subagent's or an open row's call.
pub const GUIDE: &str = "│ ";
/// The most of what a row's one line shows of a target, in bytes.
const MAX_TARGET: usize = 160;

/// What a stretch of a row's text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// What the person does next, such as a key.
    Prompt,
    /// What the lines of a message of the person's start with, which its bar is drawn by.
    PromptMark,
    /// What the person said.
    Said,
    /// What the lines of an agent's brief start with, and who it is from; also the name of
    /// another session a message is from, and its lines' start (ADR 0200).
    BriefMark,
    /// What an agent wrote to start the session, or another session's message, open.
    Brief,
    /// The marks before a row, and what is said less loudly.
    Dim,
    /// What Claude thought, its words alone: the row's own line is oso's.
    Thought,
    /// A tool's badge, or the blanks its icon is drawn over, by what its tool does.
    Icon(Icon),
    /// A tool's name.
    Tool,
    /// What is looked up and not read (ADR 0354): what came of a call, and a finished turn's line.
    Faint,
    /// The mark of a call or of thinking under way.
    Running,
    /// What a tool works on: a path, a command.
    Target,
    Added,
    Removed,
    Error,
    /// A call that waits for the person.
    Waiting,
    /// A to-do item under way (ADR 0165), in a working session's colour.
    Working,
    /// Of a reply, by its Markdown.
    Reply(Style),
    /// The key that answers a request, on its chip: oso's words alone, never Claude's (ADR 0180).
    KeyChip,
    /// A request's title, and what names it or says why a key did not answer (ADR 0353): oso's alone.
    RequestTitle,
    /// A request's other key, and the arrow at the chosen row of its questions: oso's alone.
    RequestKey,
    /// What a line of a request's block starts with, and oso's words there (ADR 0182): oso's alone.
    RequestBody,
    /// A notice's title (ADR 0393): oso's alone.
    TellTitle,
    /// The mark and the word of one that something failed: oso's alone.
    TellFailed,
    /// What a notice says, which its ground is drawn by.
    TellBody,
}

/// What a tool does, which its icon and its colour tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Read,
    Write,
    Shell,
    Search,
    Agent,
    Web,
    Task,
    Other,
}

/// A row's text, its faces as byte ranges of the text, and for a row of several calls shown
/// open, each call's place in it and its bytes, for `TAB` and `RET` on one call.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    pub faces: Vec<(Range<usize>, Face)>,
    pub calls: Vec<(usize, Range<usize>)>,
    /// Each picture's label line, for `RET` on it (ADR 0231, step 8).
    pub pictures: Vec<(Range<usize>, PictureLine)>,
    /// The lines of each whole table of a reply among its row's, which depend on the width, and
    /// about what they took to draw, in cells.
    pub tables: Vec<Range<usize>>,
    pub cells: usize,
    /// The lines of a reply's headings among its row's, which have room below them (ADR 0354).
    pub headings: Vec<usize>,
    /// Those of them that are drawn larger, of level 1 (ADR 0354, step 9).
    pub titles: Vec<usize>,
    /// The lines of each of the person's messages being sent, which have room around them as the
    /// row they become has.
    pub said: Vec<Range<usize>>,
    /// What is drawn as a picture, by its byte, in the text's order; `None` where marks are text.
    pub signs: Option<Vec<(usize, Sign)>>,
    /// A line of it is cut to the width it was drawn for, so that another width draws it again:
    /// an answered question's (ADR 0182).
    pub fitted: bool,
}

impl Rendered {
    pub(super) fn put(&mut self, text: &str, face: Option<Face>) {
        let start = self.text.len();
        self.text.push_str(text);
        if let Some(face) = face
            && !text.is_empty()
        {
            self.faces.push((start..self.text.len(), face));
        }
    }

    /// `text`'s lines, each after `before`, its spaces; `face` on each line's text, if any. An
    /// empty line has no spaces at its end, so that no row ends in them.
    fn lines(&mut self, text: &str, before: &str, mark: Option<Face>, face: Option<Face>) {
        let mut any = false;
        for line in text.lines() {
            self.put(blank_mark(before, line.is_empty()), mark);
            self.put(line, face);
            self.put("\n", None);
            any = true;
        }
        if !any {
            self.put("\n", None);
        }
    }

    /// A message: its first line after `first`, the others in line with it. What a line starts
    /// with, or an empty one's break, is in `mark`, a face no other row has; the rest in `words`.
    fn said(&mut self, first: &str, text: &str, (mark, words): (Face, Face)) {
        for (at, line) in text
            .lines()
            .chain(text.is_empty().then_some(""))
            .enumerate()
        {
            let before = blank_mark(if at == 0 { first } else { "  " }, line.is_empty());
            self.put(before, Some(mark));
            self.put(line, Some(words));
            // With the words, so that a line is two runs.
            let end = if before.is_empty() { mark } else { words };
            self.put("\n", Some(end));
        }
    }
}

/// The mark before a line: `mark`, or for an empty line, `mark` without the spaces at its end.
fn blank_mark(mark: &str, empty: bool) -> &str {
    if empty {
        mark.trim_end_matches(' ')
    } else {
        mark
    }
}

/// Puts `text`, a message of the person's, `mark` before it, in `faces`, as [`Rendered::said`] has
/// them. The outputs of their commands in it are one line while folded (ADR 0374): `open` is whether
/// they show, or `None` where they cannot be opened yet, which no sign says otherwise.
fn persons(
    out: &mut Rendered,
    mark: &str,
    (text, open): (&str, Option<bool>),
    faces: (Face, Face),
) {
    let Some((wrote, outputs)) = parted(text) else {
        return out.said(mark, text, faces);
    };
    let mut mark = mark;
    if !wrote.is_empty() {
        out.said(mark, wrote, faces);
        mark = "  ";
    }
    let sign = match open {
        Some(true) => "▾",
        Some(false) => "▸",
        None => " ",
    };
    out.said(mark, &format!("{sign} {}", outputs_of(outputs)), faces);
    if open == Some(true) {
        out.said("  ", outputs, faces);
    }
}

/// How many lines [`persons`] puts.
pub fn persons_lines(text: &str, folded: bool) -> usize {
    let lines = |text: &str| text.lines().count();
    match parted(text) {
        None => lines(text).max(1),
        Some((wrote, outputs)) => lines(wrote) + 1 + if folded { 0 } else { lines(outputs) },
    }
}

/// Puts the row of a message that starts a turn and is not the person's, another session's
/// (ADR 0200) or oso's wake (ADR 0302), folded or open, for a window `width` cells wide.
fn not_the_persons(out: &mut Rendered, row: &Row, width: usize) {
    match &row.kind {
        Kind::Peer { from, body } => {
            peer::peer_row(out, (from.as_deref(), body), row.folded, width)
        }
        Kind::Wake { summary, body } => {
            wake::wake_row(out, (summary.as_deref(), body), row.folded, width);
        }
        _ => {}
    }
}

/// `row` as it shows with its marks as text, its paths relative to `directory`, for a window
/// `width` cells wide.
pub fn render(row: &Row, directory: &Path, width: usize) -> Rendered {
    render_with(row, directory, (width, false))
}

/// As [`render`], with room for its pictures and what each stands for, if `pictures` (ADR 0355).
pub fn render_with(row: &Row, directory: &Path, (width, pictures): (usize, bool)) -> Rendered {
    // In a folded turn: its line is the row before's (ADR 0200).
    if row.hidden {
        return Rendered::default();
    }
    if matches!(row.kind, Kind::Reply { .. }) {
        return tail(row, LineStart::default(), width);
    }
    let mut out = Rendered::drawn_with(pictures);
    if row.gap {
        out.put("\n", None);
    }
    let indent = GUIDE.repeat(usize::from(row.depth));
    let follow = format!("{indent}  ");
    match &row.kind {
        Kind::Prompt(text) => {
            persons(
                &mut out,
                "〉",
                (text, Some(!row.folded)),
                (Face::PromptMark, Face::Said),
            );
            if let Some(unread) = row.unread {
                out.put(&format!("  {}\n", unread.words()), Some(Face::Dim));
            }
        }
        Kind::Brief { from, text } => {
            // No `〉`: it is not the person's.
            out.put(
                &format!("@ from {}\n", one_line(from)),
                Some(Face::BriefMark),
            );
            out.said("  ", text, (Face::BriefMark, Face::Brief));
        }
        Kind::Reply { .. } => {}
        Kind::Thinking {
            text,
            millis,
            streaming,
        } => thought::thought_row(
            &mut out,
            (text, *millis, *streaming),
            row.folded,
            &indent,
            width,
        ),
        Kind::Tools(tools) => match tools.as_slice() {
            [tool] => tools::tool_row(&mut out, tool, row.folded, &indent, (directory, width)),
            _ => tools::group_row(&mut out, tools, row.folded, &indent, (directory, width)),
        },
        Kind::Note(text) => out.lines(text, &follow, Some(Face::Dim), Some(Face::Dim)),
        Kind::Pictures(images) => pictures::labels(&mut out, images, (None, true), "  "),
        Kind::Peer { .. } | Kind::Wake { .. } => not_the_persons(&mut out, row, width),
        Kind::Shelled(command) => shelled::shelled_row(&mut out, command),
        Kind::Compacted { pre, post } => compacted(&mut out, *pre, *post),
        Kind::Result(ended) => {
            let face = if ended.result.failed() {
                Face::Error
            } else {
                Face::Dim
            };
            let end = end_row(ended);
            if !end.is_empty() {
                out.put(&format!("  {end}\n"), Some(face));
            }
            out.put("\n", None);
        }
        Kind::Unreadable(bytes) => {
            let line = format!("⚠ unreadable event ({bytes} bytes)\n");
            out.put(&line, Some(Face::Error));
        }
    }
    // The line of the finished turn that follows, which a turn's result ends a blank line before.
    if let Some(turn) = &row.worked {
        let after_blank = matches!(row.kind, Kind::Result(_));
        worked::worked_line(&mut out, turn, after_blank, width);
        // What the agent showed stays in sight (ADR 0200, as amended).
        if turn.folded() {
            pictures::turn_labels(&mut out, &turn.pictures);
        }
    }
    out
}

/// A compaction's line, from and to so many tokens where it says.
fn compacted(out: &mut Rendered, pre: Option<u64>, post: Option<u64>) {
    let counts = match (pre, post) {
        (Some(pre), Some(post)) => format!(" · {} → {} tokens", tokens(pre), tokens(post)),
        _ => String::new(),
    };
    out.put(&format!("── compacted{counts} ──\n"), Some(Face::Dim));
}

/// What the row at a turn's end says, which no other place does (ADR 0327): how it failed, how long
/// it took and when it ended where its line does not say so, and how many of its calls were denied.
fn end_row(ended: &Ended) -> String {
    let result = &ended.result;
    let mut parts = Vec::new();
    match &result.how {
        How::Done => {}
        How::Interrupted => parts.push("✗ interrupted".to_owned()),
        How::Failed { kind, why } => {
            let why = (why.as_deref()).map_or(String::new(), |why| format!(" ({})", one_line(why)));
            parts.push(format!("✗ failed{}{why}", fault(kind)));
        }
    }
    if ended.says_time {
        parts.extend(result.millis.map(took));
        parts.extend(ended.when.map(When::said));
    }
    if result.denials > 0 {
        parts.push(format!("{} denied", result.denials));
    }
    parts.join(" · ")
}

/// What follows `failed` for a turn's `kind`, in oso's words where it has some.
fn fault(kind: &Fault) -> String {
    let words = match kind {
        Fault::Error => return String::new(),
        Fault::TurnLimit => "turn limit reached",
        Fault::BudgetLimit => "budget limit reached",
        Fault::TokenLimit => "token limit reached",
        Fault::BadOutput => "no valid structured output",
        Fault::Refused => "the model refused",
        Fault::Other(words) => return format!(": {}", one_line(words)),
    };
    format!(": {words}")
}

/// What a call works on, on one line: a path relative to `directory`, a command, a pattern.
pub fn target(tool: &Tool, directory: &Path) -> String {
    let input = &tool.input;
    let path = input.path.as_deref().map(|path| relative(path, directory));
    let text = input
        .text
        .as_deref()
        .map(|text| capped(text, MAX_TARGET + 4).0);
    let shown = match tool.kind {
        call::Kind::Search => match (text, path) {
            (Some(pattern), Some(path)) => format!("\"{pattern}\" in {path}"),
            (Some(pattern), None) => format!("\"{pattern}\""),
            (None, path) => path.unwrap_or_default(),
        },
        call::Kind::Agent => {
            let kind = input.agent.as_deref().unwrap_or("agent");
            text.map_or_else(|| kind.to_owned(), |text| format!("{kind} · {text}"))
        }
        call::Kind::Question => {
            let question = input.question.as_deref().unwrap_or_default();
            capped(question, MAX_TARGET + 4).0.to_owned()
        }
        _ if let Some(items) = input.items => format!("{items} items"),
        _ if let Some(lines) = tool.plan => match lines {
            1 => "a plan of 1 line".to_owned(),
            lines => format!("a plan of {lines} lines"),
        },
        _ => path.or_else(|| text.map(str::to_owned)).unwrap_or_default(),
    };
    one_line(&shown)
}

/// `path` relative to `directory` when it is under it.
fn relative(path: &str, directory: &Path) -> String {
    match Path::new(path).strip_prefix(directory) {
        Ok(rest) if !rest.as_os_str().is_empty() => rest.to_string_lossy().into_owned(),
        _ => path.to_owned(),
    }
}

/// `text` on one line, its control characters as spaces, cut to [`MAX_TARGET`] with `…`.
pub(super) fn one_line(text: &str) -> String {
    let (shown, cut) = capped(text, MAX_TARGET);
    let mut line: String = shown
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if cut {
        line.push('…');
    }
    line
}

/// A token count as the CLI says it: `20.2k` past a thousand.
pub fn tokens(count: u64) -> String {
    if count < 1000 {
        return count.to_string();
    }
    #[expect(clippy::cast_precision_loss, reason = "a count shown to one decimal")]
    let thousands = count as f64 / 1000.0;
    format!("{thousands:.1}k")
}
