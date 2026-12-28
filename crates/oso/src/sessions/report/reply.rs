//! What the orchestrator reads of a worker (ADR 0352, section 7): a reply in three parts that never mix. `oso` is
//! what oso saw, `worker` what the worker says, `ran` the text of its commands with oso's word on each.
//!
//! Must not depend on: files, git's runs, threads, the channel, the UI or the app; plain values in, JSON out.
//!
//! - **No text of the worker's stands in `oso`:** a command there is named by its place in the report.
//! - A branch, a path and a directory in `oso` are names that the worker could have chosen: the tool's description says
//!   that they are names, and no words of oso's.
//! - What is not known is said to be, never left out in silence.

use serde_json::{Map, Value, json};

use super::{Report, Words};
use crate::git::printable;
use crate::sessions::driver::event::command::End;

impl End {
    /// It in the words of section 4.
    pub fn words(&self) -> String {
        match self {
            Self::NoError | Self::Status(0) => "ran, no error".to_owned(),
            Self::Status(status) => format!("ran, ended with {status}"),
            Self::Signal(name) => format!("ran, ended by {}", printable(name, MAX_SIGNAL)),
            Self::Error => "ran, error".to_owned(),
            Self::NotKnown => "ran, end not known".to_owned(),
            Self::BeganNotKnown => "began, end not known".to_owned(),
            Self::Refused => "refused".to_owned(),
        }
    }
}

/// The most characters of a signal's name.
const MAX_SIGNAL: usize = 32;

/// What oso's record says of a command that the report names (section 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mark {
    Ran(End),
    /// The record goes back to the session's start and holds no such call.
    NotFound,
    /// A TUI worker's hooks told of no such call.
    NotSeen,
    /// oso has no record, or one with a gap.
    NotCheckable,
}

impl Mark {
    pub fn words(&self) -> String {
        match self {
            Self::Ran(end) => end.words(),
            Self::NotFound => "not found".to_owned(),
            Self::NotSeen => "not seen".to_owned(),
            Self::NotCheckable => "not checkable".to_owned(),
        }
    }
}

/// A mark and what stands beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub mark: Mark,
    /// The worker says another end than oso saw.
    pub differs: bool,
    /// A tool edited a file after it ran.
    pub edited_after: bool,
    pub by_subagent: bool,
    /// Where it ran, if that is not the session's directory.
    pub directory: Option<String>,
}

/// Whether the files are as they were when the report was filed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Since {
    Unchanged,
    /// So many files changed.
    Changed(usize),
    /// Why it is not known, in oso's words.
    NotKnown(&'static str),
}

/// Whether the files are as they were, and what that leaves open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compared {
    pub since: Since,
    /// So many files that may hold secrets differed from the commit, and were not compared.
    pub secret: usize,
}

/// A file that differs from where the branch left its landing branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    pub path: String,
    /// The lines added and removed; none for a file that is not text.
    pub lines: Option<(usize, usize)>,
}

/// What oso saw of the work tree (section 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    pub commit: String,
    /// None where no branch is checked out.
    pub branch: Option<String>,
    pub compared_with: String,
    /// At most [`MAX_FILES`], and how many more there are.
    pub files: Vec<Changed>,
    pub more_files: usize,
    pub uncommitted: usize,
    /// Files left out as they may hold secrets, and those git was told not to look at.
    pub secret: usize,
    pub not_looked_at: usize,
}

/// The most files a reply names.
pub const MAX_FILES: usize = 200;

/// What oso saw, beside the marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub since: Compared,
    /// The work tree, or why nothing is known of it.
    pub tree: Result<Tree, &'static str>,
    /// How many of oso's buffers under the worktree are not saved.
    pub unsaved: usize,
    /// Another session runs in the same directory.
    pub shared: bool,
    /// One for each command of the report, in its order.
    pub commands: Vec<Checked>,
}

/// Where the record of commands came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    Stream,
    /// A TUI worker's hooks, which its own shell could run too.
    Hooks,
}

/// The text of a command, or why it is not given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Text {
    /// Its text up to a limit, and its whole length in bytes if that is more.
    Given {
        text: String,
        whole: Option<usize>,
    },
    MayHoldSecret,
}

/// One command that the worker ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub number: u64,
    pub text: Text,
    pub end: End,
    /// The report names it.
    pub named: bool,
    pub by_subagent: bool,
    pub directory: Option<String>,
}

/// The worker's commands, the newest first (section 4a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    pub from: From,
    /// The record does not go back to the session's start.
    pub gap: bool,
    pub earlier_not_kept: u64,
    pub withheld: usize,
    /// Older ones are kept that this answer does not give.
    pub more: bool,
    pub commands: Vec<Command>,
}

/// What `session_report_read` answers of `session`. A worker that filed nothing has no `report`; `ran` is none for
/// the worker itself, which reads its own report without it.
pub fn reply(session: &str, report: Option<(&Report, &Facts)>, ran: Option<&Ran>) -> Value {
    let mut all = Map::new();
    all.insert("session".to_owned(), json!(line(session)));
    match report {
        None => {
            all.insert("report".to_owned(), json!("none filed"));
        }
        Some((report, facts)) => {
            all.insert("number".to_owned(), json!(report.number));
            all.insert("filed".to_owned(), json!(report.filed));
            all.insert("oso".to_owned(), oso(facts));
            all.insert("worker".to_owned(), worker(&report.words));
        }
    }
    if let Some(ran) = ran {
        all.insert("ran".to_owned(), commands(ran));
    }
    Value::Object(all)
}

/// What `session_report` answers the worker: its report's number, whether that took the place of one nobody had read,
/// whether its orchestrator is told as its turn ends, and what oso saw.
pub fn filed(number: u64, (replaced_unread, told): (bool, bool), facts: &Facts) -> Value {
    json!({
        "number": number,
        "replaced_unread": replaced_unread,
        "oso": oso(facts),
        "orchestrator_told": told,
    })
}

fn oso(facts: &Facts) -> Value {
    let mut oso = json!({
        "since": match &facts.since.since {
            Since::Unchanged => "unchanged".to_owned(),
            Since::Changed(1) => "changed: 1 file".to_owned(),
            Since::Changed(files) => format!("changed: {files} files"),
            Since::NotKnown(why) => format!("not known: {why}"),
        },
        "unsaved": facts.unsaved,
        "shared": facts.shared,
        "commands": facts.commands.iter().map(checked).collect::<Vec<_>>(),
    });
    match facts.since.secret {
        0 => {}
        1 => oso["not_compared"] = json!("1 file that may hold secrets"),
        files => oso["not_compared"] = json!(format!("{files} files that may hold secrets")),
    }
    match &facts.tree {
        Err(why) => oso["head"] = json!(format!("not known: {why}")),
        Ok(tree) => {
            oso["head"] = json!({ "commit": tree.commit });
            if let Some(branch) = &tree.branch {
                oso["head"]["branch"] = json!(line(branch));
            }
            oso["compared_with"] = json!(line(&tree.compared_with));
            oso["files"] = tree.files.iter().take(MAX_FILES).map(changed).collect();
            oso["uncommitted"] = json!(tree.uncommitted);
            let more = tree.more_files + tree.files.len().saturating_sub(MAX_FILES);
            for (name, count) in [
                ("more_files", more),
                ("may_hold_secrets", tree.secret),
                ("not_looked_at", tree.not_looked_at),
            ] {
                if count > 0 {
                    oso[name] = json!(count);
                }
            }
        }
    }
    oso
}

fn changed(file: &Changed) -> Value {
    let mut value = json!({ "path": line(&file.path) });
    if let Some((added, removed)) = file.lines {
        value["added"] = json!(added);
        value["removed"] = json!(removed);
    }
    value
}

fn checked(checked: &Checked) -> Value {
    let mut value = json!({ "mark": checked.mark.words() });
    if let Mark::Ran(end) = &checked.mark {
        exit(&mut value, end);
    }
    for (name, holds) in [
        ("differs", checked.differs),
        ("edited_after", checked.edited_after),
        ("by_subagent", checked.by_subagent),
    ] {
        if holds {
            value[name] = json!(true);
        }
    }
    place(&mut value, checked.directory.as_deref());
    value
}

/// The status that `end` says, as a number.
fn exit(value: &mut Value, end: &End) {
    if let End::Status(status) = end {
        value["exit"] = json!(status);
    }
}

fn place(value: &mut Value, directory: Option<&str>) {
    if let Some(directory) = directory {
        value["in"] = json!(line(directory));
    }
}

/// The worker's words. What it left out is given as empty, so that the reader sees that it said nothing.
fn worker(words: &Words) -> Value {
    let claims = words.commands.iter().map(|claim| {
        let mut value =
            json!({ "command": shown(&claim.command), "outcome": claim.outcome.name() });
        if let Some(note) = &claim.note {
            value["note"] = json!(shown(note));
        }
        value
    });
    json!({
        "status": words.status.name(),
        "summary": shown(&words.summary),
        "commands": claims.collect::<Vec<_>>(),
        "left": words.left.iter().map(|text| shown(text)).collect::<Vec<_>>(),
        "stopped": words.stopped.as_deref().map(shown).unwrap_or_default(),
    })
}

fn commands(ran: &Ran) -> Value {
    json!({
        "from": match ran.from { From::Stream => "stream", From::Hooks => "hooks" },
        "gap": ran.gap,
        "earlier_not_kept": ran.earlier_not_kept,
        "withheld": ran.withheld,
        "more": ran.more,
        "commands": ran.commands.iter().map(command).collect::<Vec<_>>(),
    })
}

/// One command, as a reply has it.
pub(super) fn command(command: &Command) -> Value {
    let mut value = json!({ "n": command.number, "end": command.end.words() });
    match &command.text {
        Text::MayHoldSecret => value["withheld"] = json!("may hold a secret"),
        Text::Given { text, whole } => {
            value["command"] = json!(shown(text));
            if let Some(bytes) = whole {
                value["cut"] = json!(true);
                value["bytes"] = json!(bytes);
            }
        }
    }
    for (name, holds) in [
        ("named", command.named),
        ("by_subagent", command.by_subagent),
    ] {
        if holds {
            value[name] = json!(true);
        }
    }
    place(&mut value, command.directory.as_deref());
    value
}

/// Another agent's text on its lines, with every other character that does not show escaped.
pub(super) fn shown(text: &str) -> String {
    let lines = text.split('\n').map(|line| {
        let parts = line.split('\t').map(|part| printable(part, usize::MAX));
        parts.collect::<Vec<_>>().join("\t")
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// A path or a name as one line.
pub(super) fn line(text: &str) -> String {
    printable(text, usize::MAX)
}
