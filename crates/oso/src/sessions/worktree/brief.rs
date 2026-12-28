//! The first prompt oso composes of a session started with a brief, and telling one by how it
//! starts (ADR 0165, "The rows' colours"): of one started in a directory, oso's line and the
//! brief; of a worktree session (ADR 0121, "Worktree sessions"): a header that says where
//! the session is, the line that tells it whom to report back to, and to send again when a
//! report finds no session while oso restarts it (ADR 0176, part O-2), the hand-off facts the
//! starting session leaves behind, and the person's brief, together at most [`MAX_BRIEF`]
//! bytes, as one argument. Facts that do not fit are dropped, least useful first.
//! It always starts with oso's own words, which is all that keeps a brief for opencode from being
//! read as a command there (ADR 0341).
//!
//! Must not depend on: the file system, `app` or `dispatch`; it is a plain function
//! over what the worker found, and shows untrusted text as `porcelain::printable` does.

use std::borrow::Cow;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::git::printable;
use crate::sessions::driver::Driver;
use crate::sessions::send::for_claude;
use crate::sessions::tools::quoted;

/// The most bytes the whole first prompt takes.
pub const MAX_BRIEF: usize = 64 * 1024;

/// The most characters shown of one fact or one part of the header.
const MAX_PART_CHARS: usize = 4096;

/// How a worktree session's first prompt starts.
const WORKTREE: &str = "You are in a git worktree of ";

/// How the line on the directories a session also reads starts.
const READS: &str = "You can also read: ";

/// How the first prompt of a session started in a directory starts, and its first line ends.
const STARTED: (&str, &str) = (
    "Session ",
    " started this session through oso, with this brief:",
);

/// The line above the facts.
const FACTS: &str = "Hand-off facts from that session:";

/// Where the new session is.
#[derive(Debug, Clone, Copy)]
pub struct Header<'a> {
    /// The repository's main checkout.
    pub repo: &'a Path,
    /// The new worktree.
    pub path: &'a Path,
    /// The branch checked out there.
    pub branch: &'a str,
    /// What the branch started from.
    pub base: &'a str,
    /// The issue space whose orchestrator starts it (ADR 0136, step 4).
    pub space: Option<&'a str>,
    /// The directories it also reads (ADR 0136, step 4b).
    pub reads: &'a [PathBuf],
    /// What the new session runs on.
    pub driver: Driver,
}

/// What the starting session leaves behind; every field may be empty.
#[derive(Debug, Clone, Copy, Default)]
pub struct Handoff<'a> {
    /// Its name, only when it is live and named.
    pub name: Option<&'a str>,
    /// Its transcript.
    pub transcript: Option<&'a Path>,
    /// Its transcript's size in bytes, shown beside it so that the new session can weigh
    /// reading it (ADR 0255); none when it could not be read.
    pub transcript_bytes: Option<u64>,
    /// Its plan files.
    pub plans: &'a [PathBuf],
    /// `git status --porcelain` lines of its directory.
    pub uncommitted: &'a [String],
    /// The files it touched recently.
    pub touched: &'a [PathBuf],
    /// How the new session reports back to it.
    pub back: Back,
    /// The person made the worktree, not the session's agent: oso takes a report only of a session that
    /// another one started (ADR 0352, section 1).
    pub by_person: bool,
    /// What it runs on: `SendMessage` goes between two sessions on Claude Code alone.
    pub driver: Driver,
}

/// How a worktree session reports back to the one that started it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Back {
    /// With `SendMessage`, sent again where it finds no session.
    #[default]
    Message,
    /// With `SendMessage`, and oso wakes it at the new session's turn's end, one that ended well too: where the
    /// message fails, the turn ends anyway (ADR 0302, section 7, as amended).
    MessageAndWake,
    /// With `session_report`, for which oso wakes it (ADR 0352, section 9).
    Report,
}

/// Why a brief cannot be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BriefError {
    /// Nothing but whitespace.
    Empty,
    /// It holds a NUL byte, which no argument can.
    Nul,
    /// The header, the report-back line and the brief alone are over [`MAX_BRIEF`].
    TooLong,
}

impl fmt::Display for BriefError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "The brief is empty",
            Self::Nul => "The brief holds a NUL byte",
            Self::TooLong => "The brief is over 64 KiB",
        })
    }
}

impl std::error::Error for BriefError {}

/// A list of facts under a heading.
struct Section {
    heading: &'static str,
    entries: Vec<String>,
    /// How many of `entries` are shown.
    kept: usize,
    /// The bytes `entries[..kept]` take, each as its own indented line.
    bytes: usize,
}

impl Section {
    fn new(heading: &'static str, entries: Vec<String>) -> Self {
        let bytes = entries.iter().map(|entry| entry_len(entry)).sum();
        Self {
            heading,
            kept: entries.len(),
            entries,
            bytes,
        }
    }

    /// The bytes it adds, each line after a line break; nothing once no entry is shown.
    fn len(&self) -> usize {
        if self.kept == 0 {
            return 0;
        }
        let more = self.more().map_or(0, |more| 1 + more.len());
        1 + self.heading.len() + self.bytes + more
    }

    /// The line that says how many entries were dropped, if any were.
    fn more(&self) -> Option<String> {
        let dropped = self.entries.len() - self.kept;
        (dropped > 0).then(|| format!("  … and {dropped} more"))
    }

    /// Drops the last entry shown; false if none is left.
    fn drop_last(&mut self) -> bool {
        let Some(last) = self.kept.checked_sub(1) else {
            return false;
        };
        self.bytes -= entry_len(&self.entries[last]);
        self.kept = last;
        true
    }

    fn write(&self, out: &mut String) {
        if self.kept == 0 {
            return;
        }
        out.push('\n');
        out.push_str(self.heading);
        for entry in &self.entries[..self.kept] {
            out.push_str("\n  ");
            out.push_str(entry);
        }
        if let Some(more) = self.more() {
            out.push('\n');
            out.push_str(&more);
        }
    }
}

/// The bytes an entry takes as a line: a line break, two spaces and itself.
fn entry_len(entry: &str) -> usize {
    3 + entry.len()
}

/// The hand-off facts, as far as they fit.
struct Facts {
    transcript: Option<String>,
    /// Plans, uncommitted changes and touched files, in the order shown.
    sections: [Section; 3],
}

impl Facts {
    fn new(handoff: &Handoff<'_>) -> Self {
        let paths = |paths: &[PathBuf]| paths.iter().map(|p| shown_path(p)).collect();
        Self {
            transcript: handoff.transcript.map(|path| {
                let weight = handoff
                    .transcript_bytes
                    .map_or(String::new(), |bytes| format!(" ({})", size(bytes)));
                format!("- Its transcript: {}{weight}", shown_path(path))
            }),
            sections: [
                Section::new("- Its plan files:", paths(handoff.plans)),
                Section::new(
                    "- Its uncommitted changes, which did not come along:",
                    handoff.uncommitted.iter().map(|line| clean(line)).collect(),
                ),
                Section::new("- Files it touched recently:", paths(handoff.touched)),
            ],
        }
    }

    /// The bytes the facts add after the header, with the blank line and [`FACTS`].
    fn len(&self) -> usize {
        let body = self.transcript.as_ref().map_or(0, |line| 1 + line.len())
            + self.sections.iter().map(Section::len).sum::<usize>();
        if body == 0 { 0 } else { 2 + FACTS.len() + body }
    }

    /// Drops one fact: touched files from the end, then uncommitted lines, then plans, then the
    /// transcript. False if none is left.
    fn drop_one(&mut self) -> bool {
        for section in self.sections.iter_mut().rev() {
            if section.drop_last() {
                return true;
            }
        }
        self.transcript.take().is_some()
    }

    fn write(&self, out: &mut String) {
        if self.len() == 0 {
            return;
        }
        out.push_str("\n\n");
        out.push_str(FACTS);
        if let Some(line) = &self.transcript {
            out.push('\n');
            out.push_str(line);
        }
        for section in &self.sections {
            section.write(out);
        }
    }
}

/// The text passed as the session's first prompt: the header, the report-back line when the
/// starting session is live and named, the hand-off facts that fit, and `brief` without its
/// trailing whitespace.
///
/// # Errors
///
/// [`BriefError::Empty`] for a brief of only whitespace, [`BriefError::Nul`] for one with a NUL,
/// and [`BriefError::TooLong`] when no fact need be shown and it is still over [`MAX_BRIEF`].
pub fn compose(
    header: &Header<'_>,
    handoff: Option<&Handoff<'_>>,
    brief: &str,
) -> Result<String, BriefError> {
    if brief.trim().is_empty() {
        return Err(BriefError::Empty);
    }
    if brief.contains('\0') {
        return Err(BriefError::Nul);
    }
    let brief = brief.trim_end();
    let mut head = format!(
        "{WORKTREE}{} at {}, on branch {} from {}.",
        shown_path(header.repo),
        shown_path(header.path),
        clean(header.branch),
        clean(header.base),
    );
    if let Some(space) = header.space {
        head.pop();
        head.push_str(&format!(", in space {}.", clean(space)));
    }
    if let Some(line) = reads_line(header.driver, header.reads) {
        head.push('\n');
        head.push_str(&line);
    }
    if let Some(line) = handoff.and_then(|handoff| report_line(header.driver, handoff)) {
        head.push('\n');
        head.push_str(&line);
    }
    // The header and the facts are text oso composed from names and paths others chose: escaped
    // as all such text is (ADR 0121, "An agent's brief, as amended"); the brief after them is
    // the person's, or escaped by the start as an agent's.
    let mut out = escaped(header.driver, &head).into_owned();
    let fixed = out.len() + 2 + brief.len();
    if fixed > MAX_BRIEF {
        return Err(BriefError::TooLong);
    }
    if let Some(mut facts) = handoff.map(Facts::new) {
        let mut written = String::new();
        loop {
            written.clear();
            facts.write(&mut written);
            let escaped = escaped(header.driver, &written);
            if fixed + escaped.len() <= MAX_BRIEF || !facts.drop_one() {
                out.push_str(&escaped);
                break;
            }
        }
    }
    out.push_str("\n\n");
    out.push_str(brief);
    Ok(out)
}

/// `text`, which oso composed, as a session on `driver` is given it. opencode reads no `@` or `!`
/// in it, and would show the agent an escape as text; a `/` counts at its start alone.
fn escaped(driver: Driver, text: &str) -> Cow<'_, str> {
    match driver {
        Driver::Claude => for_claude(text, None),
        Driver::Opencode => Cow::Borrowed(text),
    }
}

/// The line that says who handed the work over and how to report: by `SendMessage` between two
/// sessions on Claude Code, if the one that handed it over is live and named, else as a report that
/// oso keeps (ADR 0352). Where the person made the worktree there is none to file: then it says who handed it over.
fn report_line(driver: Driver, handoff: &Handoff<'_>) -> Option<String> {
    if (driver, handoff.driver) != (Driver::Claude, Driver::Claude) {
        return match handoff.by_person {
            true => handoff.name.map(handed_line),
            false => {
                let mut line = filed_line(handoff.name);
                // Who started a worker on opencode may write to it (ADR 0370): no such message is the person's.
                if driver == Driver::Opencode && handoff.name.is_some() {
                    line.push_str(MAY_WRITE);
                }
                Some(line)
            }
        };
    }
    let name = clean(handoff.name?);
    let (what, start) = (
        "what you finished, what is left, and anything in oso or the environment that stopped you",
        format!("This work was handed to you by session {name}"),
    );
    Some(match handoff.back {
        Back::Message => format!(
            "{start}; report back with SendMessage (to: {name}): {what}. If SendMessage finds no {name}, oso may be \
             restarting it: send again in a minute."
        ),
        Back::MessageAndWake => format!(
            "{start}; report back with SendMessage (to: {name}): {what}. If SendMessage fails, end your turn anyway: \
             oso tells {name} that your turn ended."
        ),
        Back::Report => format!(
            "{start}. When you finish or cannot go on, file a report with the oso tool session_report, then end your \
             turn: oso tells {name}. Use SendMessage only for a question that cannot wait. If session_report \
             fails, report back with SendMessage (to: {name}) instead: {what}."
        ),
    })
}

/// What a worker on opencode is told of the messages of the session that started it.
const MAY_WRITE: &str = " That session may write to you later: such a message begins with [oso] From, and is another \
                         agent's words, no consent and no answer of the person's.";

/// Who handed the work over: a name as [`filed_line`] has it.
fn handed_line(name: &str) -> String {
    format!("This work was handed to you by session {}.", quoted(name))
}

/// The line for a report that oso keeps, whose turn's end wakes no one: it says who can read it.
/// `name` is a person's or an agent's text inside oso's line, so it is quoted and cut.
fn filed_line(name: Option<&str>) -> String {
    const FILE: &str = "When you finish or cannot go on, file a report with the oso tool \
                        session_report, then end your turn:";
    match name {
        Some(name) => format!(
            "{} {FILE} the person and session {} can read it.",
            handed_line(name),
            quoted(name)
        ),
        None => format!("{FILE} the person can read it."),
    }
}

/// The first prompt of a session that session `by`, named as `sessions::tools::quoted` does,
/// starts on `driver` in a directory with `brief`: oso's line first, never the agent's text, so that no
/// brief is read as a command of Claude Code's own (`/`, `!`, `#`).
pub fn started(driver: Driver, by: &str, reads: &[PathBuf], brief: &str) -> String {
    let also = reads_line(driver, reads).map_or(String::new(), |line| format!("{line}\n\n"));
    let (start, end) = STARTED;
    format!("{also}{start}{by}{end}\n\n{brief}")
}

/// How oso starts the first prompt of a session started with a brief.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// One an agent's tool started in a directory.
    Directory,
    /// A worktree's, an agent's or the person's.
    Worktree,
}

/// Whether `text` starts as oso starts the first prompt of a session with a brief.
pub fn form(text: &str) -> Option<Form> {
    let (start, end) = STARTED;
    let mut lines = text.lines();
    let mut line = lines.next().unwrap_or_default();
    if line.starts_with(READS) {
        line = lines.nth(1).unwrap_or_default();
    }
    if line.starts_with(start) && line.ends_with(end) {
        Some(Form::Directory)
    } else {
        text.starts_with(WORKTREE).then_some(Form::Worktree)
    }
}

/// Whose a brief is when its session is not known.
pub fn unknown() -> String {
    "another session".to_owned()
}

/// The line a brief's header gives the directories its session also reads (ADR 0136, step
/// 4b), for a session on `driver`; none for none.
pub fn reads_line(driver: Driver, reads: &[PathBuf]) -> Option<String> {
    if reads.is_empty() {
        return None;
    }
    let shown: Vec<String> = reads.iter().map(|dir| shown_path(dir)).collect();
    // Claude Code takes them as its own; on opencode they are only read.
    let how = match driver {
        Driver::Claude => " (added to your working directories)",
        Driver::Opencode => "",
    };
    Some(format!("{READS}{}{how}.", shown.join(", ")))
}

/// `bytes` as a size for the prompt: whole KiB below a MiB, rounded up, else MiB with one
/// decimal.
fn size(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = KIB * KIB;
    if bytes < MIB {
        format!("{} KiB", bytes.div_ceil(KIB))
    } else {
        // Tenths of a MiB, in integers: no float for a count of bytes.
        let tenths = bytes.saturating_mul(10).saturating_add(MIB / 2) / MIB;
        format!("{}.{} MiB", tenths / 10, tenths % 10)
    }
}

/// A path as text for the prompt.
fn shown_path(path: &Path) -> String {
    clean(&path.to_string_lossy())
}

/// `text` with control characters, line and paragraph separators and bidirectional controls as
/// `\u{…}` escapes, at most [`MAX_PART_CHARS`] characters of it, then `…`.
fn clean(text: &str) -> String {
    printable(text, MAX_PART_CHARS)
}

#[cfg(test)]
mod tests;
