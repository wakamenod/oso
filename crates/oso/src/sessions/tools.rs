//! The session tools' rules (ADR 0121, "The bridge and the channel"; step 6): each tool's
//! reach and whether it asks the person, the person's refusals, and what the person's
//! question says.
//!
//! Must not depend on: `app`, `dispatch`, threads or the disk; the app carries a
//! call out and asks these rules first.
//!
//! - A tool that asks starts nothing until the person's `y`, from the window, unless the
//!   person's configuration lets a session they started start sessions without asking, within
//!   [`starts_without_asking`]'s rules (ADR 0135). No tool types into a terminal, answers a
//!   session's dialog, or reads what a terminal withholds.
//! - The refusals and the rate are kept by session, never by connection: a session that
//!   connects again keeps them. No count of calls waits for the person (ADR 0177); a session
//!   makes at most [`guard::CALLS_A_MINUTE`] calls that ask or change in any minute (ADR 0178).
//! - Names, branches and paths in a question are the agent's or a repository's text: each is
//!   quoted, escaped and cut.

use oso_core::command::Reach;

mod add_repo;
pub mod answer;
mod archive;
pub mod close;
pub mod drivers;
mod guard;
pub mod message;
pub mod remove;
mod rename;
pub mod repo;
pub mod report;
pub mod restart;
mod resume;
pub mod space_new;
pub mod wake;

pub use add_repo::{add_dir, add_repo_question, add_repo_said, addable};
pub use archive::{
    Archivable, Archive, Runs, archivable, archive_asks, archive_question, archived_said,
    registry_idle, stops_without_asking,
};
pub use guard::{Guard, Refusal};
pub use remove::{REMOVE_DETAILS, remove_question};
pub use rename::{Renamable, renamable, rename_clash, rename_note, renamed_said};
pub use resume::{Resumable, bring_back_question, brought_back, on_opencode, resumable};

use super::identity::Origin;
use crate::channel::protocol::sessions::{RunMode, StartsAs};

/// Whether a tool asks the person before it acts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asks {
    /// It acts, or only reads, with no question.
    No,
    /// Each call asks, as an `Agent:` question; `n` refuses it.
    Each,
    /// As [`Asks::Each`], unless the person's configuration lets the caller start sessions
    /// without asking, within [`starts_without_asking`]'s rules (ADR 0135).
    UnlessAllowed,
    /// As [`Asks::Each`], unless the person's configuration lets the caller restart oso without
    /// asking, within [`restart::goes`]'s rules (ADR 0230).
    UnlessRestartsAllowed,
}

/// A session tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tool {
    pub name: &'static str,
    pub reach: Reach,
    pub asks: Asks,
    /// The MCP hint that it may destroy what cannot be had back.
    pub destructive: bool,
    /// Whether a connection that is no hosted session's bridge may call it (the author's
    /// choice, step 6): the reading tools, within the selected window's project, and
    /// `move_to_space`, which asks each time (ADR 0151).
    pub outside: bool,
    /// Whether it starts a session, so that one started without asking counts toward the
    /// caller's `agents_start_limit` (ADR 0135); `space_add_repo` starts none (ADR 0161, Q4).
    pub starts: bool,
}

impl Tool {
    /// Whether it asks or changes.
    const fn asks_or_changes(&self) -> bool {
        matches!(self.reach, Reach::Change) || !matches!(self.asks, Asks::No)
    }

    /// The MCP hint that it only reads: it neither changes nor asks.
    pub const fn read_only(&self) -> bool {
        !self.asks_or_changes()
    }
}

const fn reads(name: &'static str) -> Tool {
    Tool {
        name,
        reach: Reach::Look,
        asks: Asks::No,
        destructive: false,
        outside: true,
        starts: false,
    }
}

/// The tools, the reading ones first. A change here is a change of what an agent may do: the
/// test below spells the table out, so that review sees it.
pub const TOOLS: [Tool; 24] = [
    reads("session_list"),
    reads("session_state"),
    // It runs git and `gh` with no question, as the author chose (ADR 0121, step 4).
    reads("worktree_list"),
    // A hosted session's own space, which another connection has none of (ADR 0136, step 4).
    Tool {
        outside: false,
        ..reads("space_status")
    },
    // A worker's, for its orchestrator or who started it (ADR 0352).
    report::READ,
    // No question once every check holds (Q14). A branch not merged asks the person each time,
    // whatever their configuration, after the job's checks (ADR 0220), and so does a removal
    // of a worktree that holds a session outside the caller's own space (ADR 0221).
    Tool {
        name: "worktree_remove",
        reach: Reach::Change,
        asks: Asks::No,
        destructive: true,
        outside: false,
        starts: false,
    },
    Tool {
        name: "start_worktree_session",
        reach: Reach::Change,
        asks: Asks::UnlessAllowed,
        destructive: false,
        outside: false,
        starts: true,
    },
    Tool {
        name: "session_start",
        reach: Reach::Change,
        asks: Asks::UnlessAllowed,
        destructive: false,
        outside: false,
        starts: true,
    },
    // It writes only the person's message buffer of the caller's worktree, for oso's newest
    // request there, and commits nothing (ADR 0127, step 6a).
    Tool {
        name: "draft_set",
        reach: Reach::Change,
        asks: Asks::No,
        destructive: false,
        outside: false,
        starts: false,
    },
    // Only an outside session's, which moves into a space on the person's `y` (ADR 0151).
    Tool {
        name: "move_to_space",
        reach: Reach::Change,
        asks: Asks::Each,
        destructive: false,
        outside: true,
        starts: false,
    },
    // A space's orchestrator resumes a stopped session of its space, as `session-resume` does,
    // and as ADR 0135 lets a start go without asking (ADR 0153).
    Tool {
        name: "session_resume",
        reach: Reach::Change,
        asks: Asks::UnlessAllowed,
        destructive: false,
        outside: false,
        starts: true,
    },
    // A session's name in oso's record and its buffer's, no more: metadata only, as ADR 0121's
    // table has it (ADR 0155).
    rename::TOOL,
    // A space's orchestrator adds a repository to its space, as `space-add-repo` does; one oso
    // does not trust always asks (ADR 0161).
    Tool {
        name: "space_add_repo",
        reach: Reach::Change,
        asks: Asks::UnlessAllowed,
        destructive: false,
        outside: false,
        starts: false,
    },
    // A session's row, as the person's `A` archives it, which `A` undoes: a stopped one with
    // no question; one that runs only when idle, stopped first as ADR 0135 lets a start go
    // without asking (ADR 0179).
    Tool {
        name: "session_archive",
        reach: Reach::Change,
        asks: Asks::UnlessAllowed,
        destructive: false,
        outside: false,
        starts: false,
    },
    // A space's orchestrator's one answer to a native worker's tool call, as the person lets
    // it per tool: no question, as the call is the worker's, and the person sees it (ADR 0186).
    Tool {
        name: "session_answer",
        reach: Reach::Change,
        asks: Asks::No,
        destructive: false,
        outside: false,
        starts: false,
    },
    // Any hosted session closes an open space, as the person's `space-close` does, which
    // `space-reopen` undoes: no question, and only while each session that runs there is idle
    // on screen and by Claude Code's registry; the caller's own space once its turn ends
    // (ADR 0219).
    Tool {
        name: "space_close",
        reach: Reach::Change,
        asks: Asks::No,
        destructive: false,
        outside: false,
        starts: false,
    },
    // `oso-restart`'s path, asked unless the person's configuration allows it (ADR 0230).
    restart::TOOL,
    space_new::TOOL,
    // A space's orchestrator adds a pull request its space waits on to the record, with one
    // `gh pr view` and no question: it changes only oso's record (ADR 0275, Q4).
    Tool {
        name: "space_pull_add",
        reach: Reach::Change,
        asks: Asks::No,
        destructive: false,
        outside: false,
        starts: false,
    },
    // Any hosted session asks the person to finish an open space, as `space-finish` does: the
    // plan is the request, always answered by the person, who alone marks it (ADR 0275, Q5).
    Tool {
        name: "space_finish",
        reach: Reach::Change,
        asks: Asks::Each,
        destructive: true,
        outside: false,
        starts: false,
    },
    // A space's orchestrator sets which turn ends of a worker of its space wake it: oso's
    // record only, with no question (ADR 0302, step 3).
    wake::TOOL,
    // A worker's report of its own work, kept by oso (ADR 0352).
    report::FILE,
    message::TOOL,
    // Words in front of the person, and nothing else (ADR 0393).
    super::tells::TOOL,
];

/// The tool named `name`.
pub fn tool(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// What a call that would ask is told while another agent's question waits.
pub const QUESTION_WAITS: &str = "a question an agent caused waits for the person; try again";

/// The longest a quoted field of a question is shown, in cells.
const FIELD: usize = 80;

/// `text` quoted for a question: its quotes and backslashes escaped, and every character
/// that is neither printable ASCII nor CJK ([`cjk_cells`]) written as a `\u{…}` escape, so
/// that no invisible, look-alike, control or bidirectional character can change how the
/// question reads. Past [`FIELD`] cells its middle goes, so that a path keeps the end that
/// names it.
pub fn quoted(text: &str) -> String {
    quoted_within(text, FIELD)
}

/// `text` quoted as [`quoted`] quotes it, its middle going only past `field` cells.
pub fn quoted_within(text: &str, field: usize) -> String {
    use std::fmt::Write;
    let mut escaped = String::with_capacity(text.len());
    // Where each character shown ends in `escaped`, and the cells up to there.
    let mut ends = Vec::with_capacity(text.len());
    let mut cells = 0;
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                escaped.push('\\');
                escaped.push(c);
                cells += 2;
            }
            ' '..='~' => {
                escaped.push(c);
                cells += 1;
            }
            other => match cjk_cells(other) {
                Some(wide) => {
                    escaped.push(other);
                    cells += wide;
                }
                None => {
                    let start = escaped.len();
                    let _ = write!(escaped, "\\u{{{:x}}}", u32::from(other));
                    cells += escaped.len() - start;
                }
            },
        }
        ends.push((escaped.len(), cells));
    }
    if cells > field {
        // The head: what fits in a quarter; the tail: what fits in the rest, less the `…`.
        let head = ends
            .iter()
            .take_while(|&&(_, at)| at <= field / 4)
            .last()
            .map_or(0, |&(end, _)| end);
        let room = (field - field / 4).saturating_sub(1);
        let tail = ends
            .iter()
            .find(|&&(_, at)| cells - at <= room)
            .map_or(escaped.len(), |&(end, _)| end);
        escaped = format!("{}…{}", &escaped[..head], &escaped[tail.max(head)..]);
    }
    format!("\"{escaped}\"")
}

/// The cells of `c` if a question shows it as it is: a Japanese, Chinese or Korean letter,
/// kana, or CJK punctuation. Each is a whole cluster of its own, takes one or two cells, and
/// looks like no ASCII character. Not the ideographic space (U+3000) or the half fill space
/// (U+303F), which show as blanks; nor the compatibility ideographs, each the same as another;
/// nor the fullwidth ASCII forms, which look like the ASCII they stand for.
fn cjk_cells(c: char) -> Option<usize> {
    match u32::from(c) {
        // Halfwidth katakana and its marks.
        0xFF61..=0xFF9F => Some(1),
        // CJK punctuation, hiragana and katakana, less their combining marks; katakana's
        // phonetic extensions.
        0x3001..=0x3029 | 0x3030..=0x303E | 0x3041..=0x3098 | 0x309B..=0x30FF | 0x31F0..=0x31FF => {
            Some(2)
        }
        // CJK unified ideographs, extension A, then B to I.
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0x20000..=0x2EBEF | 0x30000..=0x323AF => Some(2),
        // Hangul syllables.
        0xAC00..=0xD7A3 => Some(2),
        _ => None,
    }
}

/// A brief's size in lines, for a question.
pub fn lines(brief: &str) -> usize {
    brief.lines().count().max(1)
}

fn brief_part(lines: usize) -> String {
    let unit = if lines == 1 { "line" } else { "lines" };
    format!(", with a brief of {lines} {unit} (? to read it)")
}

/// Where a worktree session's branch starts, for its question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch<'a> {
    /// A branch that exists, at its tip.
    Existing,
    /// A new branch, from this revision, as shown.
    New { from: &'a str },
}

/// The question of `start_worktree_session`: `caller` starts a session in a new worktree at
/// `place` on `branch`.
pub fn worktree_question(
    caller: &str,
    place: &str,
    branch: &str,
    start: Branch<'_>,
    brief_lines: usize,
) -> String {
    format!(
        "let session {} start {}{}?",
        quoted(caller),
        in_worktree(place, branch, start),
        brief_part(brief_lines)
    )
}

/// What the echo area says of a `start_worktree_session` that started with no question
/// (ADR 0135), with `explain` the keys of `session-explain` (ADR 0143).
pub fn worktree_started(
    caller: &str,
    place: &str,
    branch: &str,
    start: Branch<'_>,
    brief_lines: usize,
    explain: &str,
) -> String {
    format!(
        "session {} is starting {}, without asking ({}; {explain} explains)",
        quoted(caller),
        in_worktree(place, branch, start),
        brief_said(Some(brief_lines))
    )
}

/// "a session in a new worktree … on … branch …".
fn in_worktree(place: &str, branch: &str, start: Branch<'_>) -> String {
    let on = match start {
        Branch::Existing => format!("on existing branch {}", quoted(branch)),
        Branch::New { from } => format!("on new branch {} from {}", quoted(branch), quoted(from)),
    };
    format!("a session in a new worktree {} {on}", quoted(place))
}

/// "brief: N lines", or "no brief".
fn brief_said(lines: Option<usize>) -> String {
    match lines {
        Some(1) => "brief: 1 line".to_owned(),
        Some(lines) => format!("brief: {lines} lines"),
        None => "no brief".to_owned(),
    }
}

/// Whether a caller's calls may go without asking at all, where they otherwise would ask: the one
/// rule every such call is judged by first.
#[derive(Clone, Copy, Debug)]
pub struct CallerStanding {
    /// `[sessions] agents_start_without_asking` at oso's start, and no `agent-starts-ask` since.
    pub allowed: bool,
    /// How the calling session started. Whether it is connected to claude.ai changes nothing
    /// (ADR 0189).
    pub caller: Origin,
}

impl CallerStanding {
    /// Whether its calls may go without asking.
    pub fn goes_unasked(self) -> bool {
        self.allowed && self.caller.by_the_person()
    }
}

/// What a start without asking needs (ADR 0135).
#[derive(Clone, Copy, Debug)]
pub struct Unasked {
    /// The tool is one the setting covers: [`Asks::UnlessAllowed`].
    pub tool: Asks,
    /// The caller's standing.
    pub standing: CallerStanding,
    /// The project the session would start in is trusted, its directory's repository the
    /// caller's.
    pub trusted: bool,
    /// The caller's live sessions that started without asking, and those starting.
    pub live_unasked: usize,
    /// `[sessions] agents_start_limit`.
    pub limit: StartLimit,
}

/// `[sessions] agents_start_limit`: how many live sessions one caller may have started without
/// asking (ADR 0135, Q5, and ADR 0144).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartLimit {
    /// At most this many.
    Most(u8),
    /// `"none"`: no limit.
    Unlimited,
}

impl StartLimit {
    /// Whether a caller with `live` such sessions may start one more.
    pub fn allows(self, live: usize) -> bool {
        match self {
            Self::Most(most) => live < usize::from(most),
            Self::Unlimited => true,
        }
    }
}

/// Whether a call that would ask starts without asking: only as the person's configuration
/// allows, from a session the person started, so that it reaches one level, in a trusted
/// project, and below the caller's limit, if it has one; else it asks as before (ADR 0135).
pub fn starts_without_asking(unasked: Unasked) -> bool {
    unasked.tool == Asks::UnlessAllowed
        && unasked.standing.goes_unasked()
        && unasked.trusted
        && unasked.limit.allows(unasked.live_unasked)
}

/// What the echo area says of a `session_start` that started with no question (ADR 0135), with
/// `explain` the keys of `session-explain` (ADR 0143).
pub fn start_started(
    caller: &str,
    directory: &str,
    brief_lines: Option<usize>,
    explain: &str,
) -> String {
    format!(
        "session {} is starting a session in {}, without asking ({}; {explain} explains)",
        quoted(caller),
        quoted(directory),
        brief_said(brief_lines)
    )
}

/// The question of `session_start`: `caller` starts a session in `directory`, with a brief of
/// `brief_lines` if it has one; `shared` when another session runs there.
pub fn start_question(
    caller: &str,
    directory: &str,
    brief_lines: Option<usize>,
    shared: bool,
) -> String {
    let brief = brief_lines.map(brief_part).unwrap_or_default();
    let shared = if shared {
        " Another session runs there."
    } else {
        ""
    };
    format!(
        "let session {} start a session in {}{brief}?{shared}",
        quoted(caller),
        quoted(directory)
    )
}

/// The question of `session_resume`: `caller` resumes session `name` in `directory`.
pub fn resume_question(caller: &str, name: &str, directory: &str) -> String {
    format!(
        "let session {} resume session {} in {}?",
        quoted(caller),
        quoted(name),
        quoted(directory)
    )
}

/// What the echo area says of a `session_resume` that went ahead with no question (ADR 0153).
pub fn resume_started(caller: &str, name: &str, directory: &str) -> String {
    format!(
        "session {} is resuming session {} in {}, without asking",
        quoted(caller),
        quoted(name),
        quoted(directory)
    )
}

/// `said`, a question or what the echo area says of a start, with the directories the new
/// session also reads (ADR 0136, step 4b), each quoted; as it was with none.
pub fn also_reads(said: String, dirs: &[std::path::PathBuf]) -> String {
    if dirs.is_empty() {
        return said;
    }
    let dirs: Vec<String> = (dirs.iter())
        .map(|dir| quoted(&dir.display().to_string()))
        .collect();
    let count = match dirs.len() {
        1 => "1 more directory".to_owned(),
        n => format!("{n} more directories"),
    };
    format!("{said} It also reads {count}: {}.", dirs.join(", "))
}

/// `said`, a question or what the echo area says of a start, with what its call said of how the new
/// session `runs`; as it was where it said nothing.
pub fn with_runs(said: String, runs: &StartsAs) -> String {
    let said = with_mode(with_model(said, runs.model.as_deref()), runs.mode);
    match runs.driver {
        Some(driver) => format!("{said} Driver: {driver}."),
        None => said,
    }
}

/// `said`, a question or what the echo area says of a start, with the model the new session
/// runs, which `is_model` took (ADR 0121, "A start's model, as amended"); as it was with none.
fn with_model(said: String, model: Option<&str>) -> String {
    match model {
        Some(model) => format!("{said} Model: {model}."),
        None => said,
    }
}

/// `said`, a question or what the echo area says of a start, with the mode a tool asked the
/// new session to run in (ADR 0121, "A start's mode, as amended"); as it was with none.
fn with_mode(said: String, mode: Option<RunMode>) -> String {
    match mode {
        Some(mode) => format!("{said} Mode: {}.", mode.name()),
        None => said,
    }
}

/// Whether a start runs natively: as `asked`, else as `[sessions] mode` (`configured`) says,
/// and only where it `may`, a trusted project with a brief for an agent's start (ADR 0165);
/// `tui` always runs a terminal.
pub fn runs_natively(asked: Option<RunMode>, configured: bool, may: bool) -> bool {
    let wanted = match asked {
        Some(RunMode::Native) => true,
        Some(RunMode::Tui) => false,
        None => configured,
    };
    wanted && may
}

/// What a start's reply notes of its mode: why a session `native` was asked for runs in a
/// terminal, when it does.
pub fn mode_note(asked: Option<RunMode>, native: bool) -> Option<&'static str> {
    (asked == Some(RunMode::Native) && !native)
        .then_some("native needs a trusted project and a brief: started as tui")
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod model_tests {
    use crate::channel::protocol::sessions::RunMode;

    /// The question, `?` and the echo of a start without asking name the model a tool asked
    /// for (ADR 0121, "A start's model, as amended"); none is said with none.
    #[test]
    fn a_question_names_the_model_the_new_session_runs() {
        let said = super::with_model("let it start?".to_owned(), None);
        assert_eq!(said, "let it start?");
        let said = super::with_model("let it start?".to_owned(), Some("claude-opus-5-5[1m]"));
        assert_eq!(said, "let it start? Model: claude-opus-5-5[1m].");
    }

    /// They name the mode a tool asked for only when it asked for one (ADR 0121, "A start's
    /// mode, as amended").
    #[test]
    fn a_question_names_the_mode_only_when_one_was_asked() {
        let runs = super::StartsAs {
            model: Some("a/b".to_owned()),
            mode: Some(RunMode::Native),
            driver: Some("opencode"),
        };
        let said = super::with_runs("let it start?".to_owned(), &runs);
        assert_eq!(
            said,
            "let it start? Model: a/b. Mode: native. Driver: opencode."
        );
        let said = super::with_runs("let it start?".to_owned(), &super::StartsAs::default());
        assert_eq!(said, "let it start?");
        let said = super::with_mode("let it start?".to_owned(), None);
        assert_eq!(said, "let it start?");
        let said = super::with_mode("let it start?".to_owned(), Some(RunMode::Tui));
        assert_eq!(said, "let it start? Mode: tui.");
        let said = super::with_mode("let it start?".to_owned(), Some(RunMode::Native));
        assert_eq!(said, "let it start? Mode: native.");
    }

    /// A start runs natively only where it may: a mode asked chooses as `[sessions] mode`
    /// would, and `tui` always runs a terminal.
    #[test]
    fn a_mode_asked_chooses_as_the_configuration_would_within_the_same_rule() {
        for may in [false, true] {
            for configured in [false, true] {
                let native = |asked| super::runs_natively(asked, configured, may);
                assert_eq!(native(None), configured && may);
                assert_eq!(native(Some(RunMode::Native)), may);
                assert!(!native(Some(RunMode::Tui)));
            }
        }
    }

    /// The reply says how the session runs, and why when `native` was asked and it is not.
    #[test]
    fn the_reply_says_why_a_native_start_runs_in_a_terminal() {
        assert_eq!(super::mode_note(Some(RunMode::Native), true), None);
        assert_eq!(super::mode_note(Some(RunMode::Tui), false), None);
        assert_eq!(super::mode_note(None, false), None);
        let note = super::mode_note(Some(RunMode::Native), false).unwrap();
        assert!(note.contains("started as tui"), "{note}");
    }
}
