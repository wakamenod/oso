//! The agent channel's session methods (ADR 0121, "The bridge and the channel"), one for each
//! session tool of `oso mcp`, parsed into plain data. What each may do, and for whom, is the
//! sessions module's to say; this only reads what was sent.
//!
//! Must not depend on: sockets, threads, editor state or the sessions module.
//!
//! - `session_list`: `{"offset": 0}` lists the sessions from the first.
//! - `session_state`: `{"session": "ID or name"}`.
//! - `worktree_list`: `{"repo": "api"}`, the linked worktrees of the caller's repository, or of
//!   the space's member `repo` for a space's orchestrator (ADR 0136, step 4).
//! - `worktree_remove`: `{"path": "/abs/repo/.claude/worktrees/x"}`.
//! - `start_worktree_session`: `{"branch": "x", "base": "main", "brief": "…", "name": "x",
//!   "repo": "api", "with_dirs": ["/abs/web"], "model": "sonnet", "mode": "tui"}`; `base`,
//!   `name`, `repo`, `with_dirs`, `model` and `mode` are optional.
//! - `session_start`: `{"directory": "/abs/repo", "name": "x", "brief": "…", "repo": "api",
//!   "with_dirs": ["/abs/web"], "model": "sonnet", "mode": "tui"}`, each optional.
//! - `driver`, on either start: one of [`DRIVERS`], what the new session runs on.
//! - `wake`, on either start: one of [`WAKES`], what of the new session's turn ends wake its
//!   orchestrator (ADR 0302).
//! - `model`: the new session's `--model`, one word that [`is_model`] takes (ADR 0121, "A
//!   start's model, as amended").
//! - `mode`: `"native"` or `"tui"`, how the new session runs ([`RunMode`]; ADR 0121, "A
//!   start's mode, as amended").
//! - `with_dirs`: at most [`MAX_WITH_DIRS`] absolute paths the new session also reads (ADR
//!   0136, step 4b).
//! - `space_status`: the caller's space, its repositories and its sessions.
//! - `draft_set`: `{"kind": "commit", "id": "1a2b3c4d", "text": "…"}`, the draft of the commit
//!   message oso asked for with `id` (ADR 0127, step 6a).
//! - `move_to_space`: `{"space": "fix-login"}`, the open space a session started outside oso
//!   moves into (ADR 0151).
//! - `session_resume`: `{"session": "ID or name"}`, a stopped session of the caller's space
//!   (ADR 0153).
//! - `session_rename`: `{"session": "ID or name", "name": "api-v2"}`, the session's new name
//!   (ADR 0155).
//! - `space_add_repo`: `{"path": "/abs/web"}`, a repository's main checkout for the caller's
//!   space (ADR 0161).
//! - `session_archive`: `{"session": "ID or name"}`, a session's row to archive (ADR 0179).
//! - `session_answer`: `{"session": "ID or name", "request": "r17", "tool": "Edit", "answer":
//!   "allow", "reason": "…"}`, a space's orchestrator's answer to the request a native worker
//!   of its space shows the person; `reason` is a deny's, and optional (ADR 0186).
//! - `space_close`: `{"space": "fix-login"}`, an open space to close, by the name the person
//!   sees or its slug, as `space_status` gives them (ADR 0219).
//! - `restart`: `{}`, a restart of oso as `oso-restart` runs it (ADR 0230).
//! - `space_new`: `{"description": "…", "repo": "/abs/web", "name": "Web fix"}`, a space to
//!   make over a repository's main checkout, the caller's own if `repo` is not given; `name`,
//!   the name the person sees, is optional (ADR 0265).
//! - `space_pull_add`: `{"repo": "api", "number": 12}`, a pull request of a repository of the
//!   caller's space, by its name, that the space waits on (ADR 0275).
//! - `space_finish`: `{"space": "fix-login"}`, an open space whose finish the person is asked
//!   for, by the name the person sees or its slug (ADR 0275).
//! - `session_wake`: `{"session": "ID or name", "wake": "failure"}`, the rule a worker of the
//!   caller's space wakes its orchestrator by (ADR 0302).
//! - `session_report`: `{"status": "done", "summary": "…", …}`, the caller's report of its work, whose fields the
//!   sessions module reads (ADR 0352).
//! - `session_report_read`: `{"session": "ID or name", "before": 41}`, a worker's report and the commands it ran, those
//!   before a number if `before` is given (ADR 0352).
//! - `session_message`: `{"session": "ID or name", "text": "…", "replace": false}`, one message to a worker on opencode
//!   (ADR 0370).
//! - `tell_person`: `{"text": "The dist is ready", "outcome": "done"}`, what the caller tells the person; `outcome` is
//!   `done` or `failed` (ADR 0393).

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Map, Value};

use super::{MAX_PATH, flag, only, short};

mod debug;
mod said;
mod start;

pub use start::{DRIVERS, WAKES};

/// The methods of this module, as the tools that call them are named.
pub const METHODS: [&str; 24] = [
    "session_list",
    "session_state",
    "worktree_list",
    "worktree_remove",
    "start_worktree_session",
    "session_start",
    "space_status",
    "draft_set",
    "move_to_space",
    "session_resume",
    "session_rename",
    "space_add_repo",
    "session_archive",
    "session_answer",
    "space_close",
    "restart",
    "space_new",
    "space_pull_add",
    "space_finish",
    "session_wake",
    "session_report",
    "session_report_read",
    "session_message",
    "tell_person",
];

/// The longest brief a session takes, in bytes, as the person's `*Brief*` (ADR 0121).
pub const MAX_BRIEF: usize = 64 * 1024;
/// The longest branch, base or session name taken, in bytes.
pub const MAX_NAME: usize = 255;
/// The longest draft taken, in bytes (ADR 0127, step 6a).
pub const MAX_DRAFT: usize = 16 * 1024;
/// The longest space name taken, in bytes, as a space's name is (ADR 0136).
pub const MAX_SPACE_NAME: usize = 48;
/// The longest name a space is called by taken, in bytes, as the person's name for one is
/// (ADR 0159).
pub const MAX_SPACE_LABEL: usize = 100;
/// The longest space description taken, in bytes, as a space keeps one (ADR 0159).
pub const MAX_SPACE_DESCRIPTION: usize = 1024;
/// The longest issue of a space taken, in bytes, as a space keeps one (ADR 0275).
pub const MAX_SPACE_ISSUE: usize = 200;
/// The largest pull request number taken (ADR 0275).
pub const MAX_PULL_NUMBER: u64 = 999_999_999;
/// The longest request id taken, in bytes.
const MAX_ID: usize = 64;
/// The most directories a call's `with_dirs` names.
pub const MAX_WITH_DIRS: usize = 8;
/// The longest deny's reason taken, in bytes: [`MAX_REASON_CHARS`] characters of four.
pub const MAX_REASON: usize = 4 * MAX_REASON_CHARS;
/// The most characters of a deny's reason, which the sessions' rules count (ADR 0186).
pub const MAX_REASON_CHARS: usize = 200;
/// The longest model taken, in bytes, as a native session's choice keeps one.
pub const MAX_MODEL: usize = 256;

/// How long the app lets a worktree listing or a removal run before it replies with what it
/// has: their jobs run git, and `gh` for a listing, each call bounded but a removal's own
/// `git worktree remove`, and may wait for a thread (ADR 0121).
pub const JOB_ANSWER_WITHIN: Duration = Duration::from_secs(60);
/// How long the server waits for that reply: the app's limit and a margin.
pub const JOB_REPLY_WITHIN: Duration = Duration::from_secs(JOB_ANSWER_WITHIN.as_secs() + 5);

/// How long a call that changes something with no question waits for the person to stop typing, and is
/// refused then (ADR 0085, as amended): the key that allowed it in opencode or in a native session counts
/// as typing.
pub const TYPING_WITHIN: Duration = Duration::from_secs(10);
/// How long the server waits for the reply of a call that may wait so and has no job.
const TYPING_REPLY_WITHIN: Duration = Duration::from_secs(TYPING_WITHIN.as_secs() + 10);
/// As [`JOB_REPLY_WITHIN`], for a job's call that may wait so.
const TYPING_JOB_REPLY_WITHIN: Duration =
    Duration::from_secs(TYPING_WITHIN.as_secs() + JOB_REPLY_WITHIN.as_secs());

/// A session method's call.
#[derive(Clone, PartialEq, Eq)]
pub enum Call {
    List {
        offset: usize,
    },
    State {
        session: String,
    },
    WorktreeList {
        repo: Option<String>,
    },
    WorktreeRemove {
        path: PathBuf,
    },
    StartWorktree {
        branch: String,
        base: Option<String>,
        brief: String,
        name: Option<String>,
        repo: Option<String>,
        with_dirs: Vec<PathBuf>,
        runs: StartsAs,
        /// What of its turn ends wake its orchestrator, one of [`WAKES`] (ADR 0302).
        wake: Option<&'static str>,
    },
    Start {
        directory: Option<PathBuf>,
        name: Option<String>,
        brief: Option<String>,
        repo: Option<String>,
        with_dirs: Vec<PathBuf>,
        runs: StartsAs,
        /// What of its turn ends wake its orchestrator, one of [`WAKES`] (ADR 0302).
        wake: Option<&'static str>,
    },
    SpaceStatus,
    /// The draft of a commit's message, for the request `id` (`kind` is always `commit`).
    DraftSet {
        id: String,
        text: String,
    },
    /// A session started outside oso asks to move into the open space named `space` (ADR
    /// 0151).
    MoveToSpace {
        space: String,
    },
    /// A stopped session to resume, by its id or its name (ADR 0153).
    Resume {
        session: String,
    },
    /// A session to rename, by its id or its name, and its new name (ADR 0155).
    Rename {
        session: String,
        name: String,
    },
    /// A repository's main checkout, by its absolute path, to add to the caller's space
    /// (ADR 0161).
    SpaceAddRepo {
        path: PathBuf,
    },
    /// A session to archive, by its id or its name (ADR 0179).
    Archive {
        session: String,
    },
    /// A space's orchestrator's answer to the request `request`, of `tool`, that session
    /// `session` shows the person: `allow` or `deny`, with a deny's `reason` (ADR 0186).
    Answer {
        session: String,
        request: String,
        tool: String,
        answer: String,
        reason: Option<String>,
    },
    /// An open space to close, by the name the person sees or its slug (ADR 0219).
    SpaceClose {
        space: String,
    },
    /// A restart of oso, as `oso-restart` runs it (ADR 0230).
    Restart,
    /// A space to make for `description` over the repository `repo`, the caller's if not
    /// given, called `name` if given (ADR 0265).
    SpaceNew {
        description: String,
        repo: Option<PathBuf>,
        name: Option<String>,
        /// The issue it is for, as typed (ADR 0275, section 8).
        issue: Option<String>,
        /// Whether a duplicate of another space is asked of the person, not refused.
        duplicate: bool,
    },
    /// A pull request of the caller's space's repository `repo`, by its name, that the space
    /// waits on, to add to its record (ADR 0275).
    SpacePullAdd {
        repo: String,
        number: u64,
    },
    /// An open space whose finish the person is asked for, by the name the person sees or its
    /// slug (ADR 0275).
    SpaceFinish {
        space: String,
    },
    /// A worker of the caller's space, by its id or its name, and the rule, one of [`WAKES`],
    /// its turn ends wake its orchestrator by (ADR 0302).
    Wake {
        session: String,
        wake: &'static str,
    },
    /// The caller's report, its fields as they came (ADR 0352).
    Report {
        fields: Map<String, Value>,
    },
    /// A worker's report, by its id or its name, with the commands before the number `before` (ADR 0352).
    ReportRead {
        session: String,
        before: Option<u64>,
    },
    /// A message to a worker, by its id or its name, in the place of the caller's own that waits if `replace` (ADR 0370).
    Message {
        session: String,
        text: String,
        replace: bool,
    },
    /// What the caller tells the person, and whether that is a failure (ADR 0393).
    Tell {
        text: String,
        failed: bool,
    },
}

/// How a session a tool starts runs (ADR 0121, "A start's mode, as amended").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    /// `claude -p`, shown in oso's own buffer (ADR 0165).
    Native,
    /// Claude Code's terminal UI, in a terminal buffer.
    Tui,
}

impl RunMode {
    /// How a call names it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Tui => "tui",
        }
    }
}

/// What a call says of how the session it starts runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartsAs {
    /// Its `--model`, which [`is_model`] took (ADR 0121, "A start's model, as amended").
    pub model: Option<String>,
    /// How it runs, if the call says; else as `[sessions] mode` says.
    pub mode: Option<RunMode>,
    /// What it runs on, one of [`DRIVERS`], if the call says; else what its caller runs on (ADR 0341).
    pub driver: Option<&'static str>,
}

/// How long the server holds a call's reply for the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// As any request.
    Usual,
    /// Up to this long: its job's calls are bounded.
    Job(Duration),
    /// As long as an outline may take (ADR 0350).
    Outline,
    /// As long as the person takes to answer its question, as the connection's question waits
    /// (ADR 0121, the author's choice): the client going ends it.
    Person,
}

impl Call {
    /// The tool's name, which is its method's.
    pub fn name(&self) -> &'static str {
        match self {
            Self::List { .. } => "session_list",
            Self::State { .. } => "session_state",
            Self::WorktreeList { .. } => "worktree_list",
            Self::WorktreeRemove { .. } => "worktree_remove",
            Self::StartWorktree { .. } => "start_worktree_session",
            Self::Start { .. } => "session_start",
            Self::SpaceStatus => "space_status",
            Self::DraftSet { .. } => "draft_set",
            Self::MoveToSpace { .. } => "move_to_space",
            Self::Resume { .. } => "session_resume",
            Self::Rename { .. } => "session_rename",
            Self::SpaceAddRepo { .. } => "space_add_repo",
            Self::Archive { .. } => "session_archive",
            Self::Answer { .. } => "session_answer",
            Self::SpaceClose { .. } => "space_close",
            Self::Restart => "restart",
            Self::SpaceNew { .. } => "space_new",
            Self::SpacePullAdd { .. } => "space_pull_add",
            Self::SpaceFinish { .. } => "space_finish",
            Self::Wake { .. } => "session_wake",
            Self::Report { .. } => "session_report",
            Self::ReportRead { .. } => "session_report_read",
            Self::Message { .. } => "session_message",
            Self::Tell { .. } => "tell_person",
        }
    }

    /// How long the server holds its reply.
    pub fn hold(&self) -> Hold {
        match self {
            // It waits for no typing: the person is told while they write (ADR 0393).
            Self::List { .. } | Self::State { .. } | Self::SpaceStatus | Self::Tell { .. } => {
                Hold::Usual
            }
            // Each may wait for the person to stop typing, and is dropped if its client goes meanwhile.
            // `space_close` waits at most for a short look at Claude Code's registry too (ADR 0219).
            Self::DraftSet { .. }
            | Self::Rename { .. }
            | Self::Wake { .. }
            | Self::Message { .. }
            | Self::Answer { .. }
            | Self::SpaceClose { .. } => Hold::Job(TYPING_REPLY_WITHIN),
            // An add waits for one `gh pr view` on the worktree jobs (ADR 0275).
            // A report waits for git on them (ADR 0352).
            Self::WorktreeList { .. } | Self::ReportRead { .. } => Hold::Job(JOB_REPLY_WITHIN),
            Self::WorktreeRemove { .. } | Self::SpacePullAdd { .. } | Self::Report { .. } => {
                Hold::Job(TYPING_JOB_REPLY_WITHIN)
            }
            // An archive that stops a session may ask (ADR 0179), and so may a restart (ADR
            // 0230); a finish waits for the person's answer, then for what it does (ADR 0275).
            Self::StartWorktree { .. }
            | Self::Start { .. }
            | Self::MoveToSpace { .. }
            | Self::Resume { .. }
            | Self::SpaceAddRepo { .. }
            | Self::Archive { .. }
            | Self::Restart
            | Self::SpaceNew { .. }
            | Self::SpaceFinish { .. } => Hold::Person,
        }
    }
}

/// The call of `method`, if it is a session method.
pub fn parse(method: &str, params: &Map<String, Value>) -> Option<Result<Call, String>> {
    Some(match method {
        "session_list" => parse_list(params),
        "session_state" => only(params, method, &["session"])
            .and_then(|()| text(params, method, "session", MAX_NAME))
            .map(|session| Call::State { session }),
        // A space's repository by name, or any trusted one by an absolute path (ADR 0222).
        "worktree_list" => only(params, method, &["repo"])
            .and_then(|()| optional(params, method, "repo", MAX_PATH))
            .map(|repo| Call::WorktreeList { repo }),
        "worktree_remove" => only(params, method, &["path"])
            .and_then(|()| path(params, method, "path"))
            .and_then(|path| path.ok_or_else(|| format!("{method} needs a \"path\"")))
            .map(|path| Call::WorktreeRemove { path }),
        "start_worktree_session" => start::parse_start_worktree(params),
        "session_start" => start::parse_start(params),
        "space_status" => only(params, method, &[]).map(|()| Call::SpaceStatus),
        "draft_set" => parse_draft(params),
        "move_to_space" => only(params, method, &["space"])
            .and_then(|()| text(params, method, "space", MAX_SPACE_NAME))
            .map(|space| Call::MoveToSpace { space }),
        "session_resume" => only(params, method, &["session"])
            .and_then(|()| text(params, method, "session", MAX_NAME))
            .map(|session| Call::Resume { session }),
        "session_rename" => only(params, method, &["session", "name"]).and_then(|()| {
            Ok(Call::Rename {
                session: text(params, method, "session", MAX_NAME)?,
                name: text(params, method, "name", MAX_NAME)?,
            })
        }),
        "space_add_repo" => only(params, method, &["path"])
            .and_then(|()| path(params, method, "path"))
            .and_then(|path| path.ok_or_else(|| format!("{method} needs a \"path\"")))
            .map(|path| Call::SpaceAddRepo { path }),
        "session_archive" => only(params, method, &["session"])
            .and_then(|()| text(params, method, "session", MAX_NAME))
            .map(|session| Call::Archive { session }),
        "session_answer" => parse_answer(params),
        "space_close" => only(params, method, &["space"])
            .and_then(|()| text(params, method, "space", MAX_SPACE_LABEL))
            .map(|space| Call::SpaceClose { space }),
        "restart" => only(params, method, &[]).map(|()| Call::Restart),
        "space_new" => {
            let names = ["description", "repo", "name", "issue", "duplicate"];
            only(params, method, &names).and_then(|()| {
                Ok(Call::SpaceNew {
                    description: text(params, method, "description", MAX_SPACE_DESCRIPTION)?,
                    repo: path(params, method, "repo")?,
                    name: optional(params, method, "name", MAX_SPACE_LABEL)?,
                    issue: optional(params, method, "issue", MAX_SPACE_ISSUE)?,
                    duplicate: flag(params, method, "duplicate")?,
                })
            })
        }
        "space_pull_add" => only(params, method, &["repo", "number"]).and_then(|()| {
            let number = (params.get("number").and_then(Value::as_u64))
                .filter(|n| (1..=MAX_PULL_NUMBER).contains(n))
                .ok_or("space_pull_add's \"number\" is a pull request's number, from 1")?;
            Ok(Call::SpacePullAdd {
                repo: text(params, method, "repo", MAX_PATH)?,
                number,
            })
        }),
        "space_finish" => only(params, method, &["space"])
            .and_then(|()| text(params, method, "space", MAX_SPACE_LABEL))
            .map(|space| Call::SpaceFinish { space }),
        "session_wake" => start::parse_wake(params),
        "session_message" => said::parse_message(params),
        "tell_person" => said::parse_tell(params),
        "session_report" => Ok(Call::Report {
            fields: params.clone(),
        }),
        "session_report_read" => said::parse_report_read(params),
        _ => return None,
    })
}

fn parse_list(params: &Map<String, Value>) -> Result<Call, String> {
    only(params, "session_list", &["offset"])?;
    let offset = match params.get("offset") {
        None | Some(Value::Null) => 0,
        Some(offset) => offset
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or("session_list's \"offset\" must be a whole number")?,
    };
    Ok(Call::List { offset })
}

fn parse_answer(params: &Map<String, Value>) -> Result<Call, String> {
    let method = "session_answer";
    only(
        params,
        method,
        &["session", "request", "tool", "answer", "reason"],
    )?;
    let answer = text(params, method, "answer", MAX_NAME)?;
    if answer != "allow" && answer != "deny" {
        return Err("session_answer's \"answer\" is \"allow\" or \"deny\"".to_owned());
    }
    Ok(Call::Answer {
        session: text(params, method, "session", MAX_NAME)?,
        request: text(params, method, "request", MAX_ID)?,
        tool: text(params, method, "tool", super::permission::MAX_TOOL_NAME)?,
        answer,
        reason: optional(params, method, "reason", MAX_REASON)?,
    })
}

fn parse_draft(params: &Map<String, Value>) -> Result<Call, String> {
    let method = "draft_set";
    only(params, method, &["kind", "id", "text"])?;
    if text(params, method, "kind", MAX_NAME)? != "commit" {
        return Err("draft_set's \"kind\" is \"commit\", the one kind oso asks for".to_owned());
    }
    Ok(Call::DraftSet {
        id: text(params, method, "id", MAX_ID)?,
        text: text(params, method, "text", MAX_DRAFT)?,
    })
}

/// Whether `text` can be a session's `--model`: not empty, at most [`MAX_MODEL`] bytes, only
/// ASCII letters, digits and `._:/@[]-`, and no `-` first. An alias (`sonnet`, `opus`), an id
/// (`claude-opus-5-5[1m]`) or a provider's (`us.anthropic.…-v1:0`, an ARN) reads so; no space,
/// quote, `=`, control, invisible or look-alike character does. It goes on the line as one
/// argument, `--model=TEXT`, so it can never be taken for an option either way.
pub fn is_model(text: &str) -> bool {
    let fits = |b: u8| b.is_ascii_alphanumeric() || b"._:/@[]-".contains(&b);
    !text.is_empty() && text.len() <= MAX_MODEL && !text.starts_with('-') && text.bytes().all(fits)
}

/// The string `name` of `method`, of at most `max` bytes and not empty.
fn text(
    params: &Map<String, Value>,
    method: &str,
    name: &str,
    max: usize,
) -> Result<String, String> {
    optional(params, method, name, max)?
        .ok_or_else(|| format!("{method} needs a string {:?}", short(name)))
}

/// The string `name` of `method`, if given: at most `max` bytes, and not empty.
fn optional(
    params: &Map<String, Value>,
    method: &str,
    name: &str,
    max: usize,
) -> Result<Option<String>, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.is_empty() => {
            Err(format!("{method}'s {name:?} is empty"))
        }
        Some(Value::String(text)) if text.len() > max => {
            Err(format!("{method}'s {name:?} is at most {max} bytes"))
        }
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{method}'s {name:?} must be a string")),
    }
}

/// The brief, if given: at most [`MAX_BRIEF`] bytes, and more than blank.
fn brief(params: &Map<String, Value>, method: &str) -> Result<Option<String>, String> {
    let brief = optional(params, method, "brief", MAX_BRIEF)?;
    if brief.as_deref().is_some_and(|text| text.trim().is_empty()) {
        return Err(format!("{method}'s \"brief\" is blank"));
    }
    Ok(brief)
}

/// The absolute path `name` of `method`, if given.
fn path(params: &Map<String, Value>, method: &str, name: &str) -> Result<Option<PathBuf>, String> {
    let Some(text) = optional(params, method, name, MAX_PATH)? else {
        return Ok(None);
    };
    let path = PathBuf::from(text);
    if !path.is_absolute() {
        return Err(format!("{method}'s {name:?} must be an absolute path"));
    }
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::{Call, Hold, MAX_BRIEF, MAX_NAME, METHODS, RunMode, TYPING_REPLY_WITHIN, parse};

    fn params(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => panic!("not an object"),
        }
    }

    fn call(method: &str, value: Value) -> Result<Call, String> {
        parse(method, &params(value)).expect("a session method")
    }

    #[test]
    fn each_method_parses_and_names_itself() {
        let calls = [
            call("session_list", json!({})),
            call("session_state", json!({ "session": "api" })),
            call("worktree_list", json!({})),
            // Absolute on every OS: `/r` is not on Windows.
            call(
                "worktree_remove",
                json!({ "path": std::env::temp_dir().join("x").display().to_string() }),
            ),
            call(
                "start_worktree_session",
                json!({ "branch": "x", "brief": "do it" }),
            ),
            call("session_start", json!({})),
            call("space_status", json!({})),
            call(
                "draft_set",
                json!({ "kind": "commit", "id": "1a2b3c4d", "text": "Fix it" }),
            ),
            call("move_to_space", json!({ "space": "fix-login" })),
            call("session_resume", json!({ "session": "api" })),
            call(
                "session_rename",
                json!({ "session": "api", "name": "api-v2" }),
            ),
            call(
                "space_add_repo",
                json!({ "path": std::env::temp_dir().join("web").display().to_string() }),
            ),
            call("session_archive", json!({ "session": "api" })),
            call(
                "session_answer",
                json!({ "session": "api", "request": "r1", "tool": "Edit", "answer": "allow" }),
            ),
            call("space_close", json!({ "space": "fix-login" })),
            call("restart", json!({})),
            call("space_new", json!({ "description": "Fix the login" })),
            call("space_pull_add", json!({ "repo": "api", "number": 12 })),
            call("space_finish", json!({ "space": "fix-login" })),
            call("session_wake", json!({ "session": "api", "wake": "end" })),
            call("session_report", json!({ "status": "done" })),
            call("session_report_read", json!({ "session": "api" })),
            call(
                "session_message",
                json!({ "session": "api", "text": "Fix it" }),
            ),
            call(
                "tell_person",
                json!({ "text": "The dist is ready", "outcome": "done" }),
            ),
        ];
        assert_eq!(calls.len(), METHODS.len());
        for (call, method) in calls.into_iter().zip(METHODS) {
            assert_eq!(call.unwrap().name(), method);
        }
        assert!(parse("state", &Map::new()).is_none());
    }

    #[test]
    fn what_a_session_tells_says_how_it_ended_and_nothing_else() {
        let of = |value| call("tell_person", value);
        for (outcome, failed) in [("done", false), ("failed", true)] {
            let told = of(json!({ "text": "The dist", "outcome": outcome })).unwrap();
            assert!(matches!(told, Call::Tell { failed: said, .. } if said == failed));
            assert_eq!(told.hold(), Hold::Usual);
        }
        for refused in [
            json!({ "text": "The dist" }),
            json!({ "text": "The dist", "outcome": "asks" }),
            json!({ "outcome": "done" }),
            json!({ "text": 3, "outcome": "done" }),
            json!({ "text": "The dist", "outcome": "done", "key": "y" }),
        ] {
            assert!(of(refused.clone()).is_err(), "{refused}");
        }
    }

    /// A space is named by the name the person sees, up to its 100 bytes, or by its slug, and
    /// by nothing else (ADR 0219).
    #[test]
    fn a_close_names_one_space_within_a_label_s_bytes() {
        let close = call("space_close", json!({ "space": "ログイン 🔧" })).unwrap();
        assert!(matches!(close, Call::SpaceClose { space } if space == "ログイン 🔧"));
        let long = "a".repeat(super::MAX_SPACE_LABEL + 1);
        assert!(call("space_close", json!({ "space": long })).is_err());
        assert!(call("space_close", json!({})).is_err());
        assert!(call("space_close", json!({ "space": "x", "force": true })).is_err());
        // A finish names its space the same way, and waits for the person (ADR 0275).
        let finish = call("space_finish", json!({ "space": "ログイン 🔧" })).unwrap();
        assert_eq!(finish.hold(), Hold::Person);
        assert!(
            call(
                "space_finish",
                json!({ "space": "a".repeat(super::MAX_SPACE_LABEL + 1) })
            )
            .is_err()
        );
        assert!(call("space_finish", json!({ "space": "x", "marks": [] })).is_err());
        // A restart takes nothing: the question says only what oso knows (ADR 0230).
        assert!(matches!(call("restart", json!({})), Ok(Call::Restart)));
        assert!(call("restart", json!({ "why": "an install" })).is_err());
    }

    #[test]
    fn an_answer_names_its_session_request_and_tool_and_allows_or_denies() {
        let answer = |value: Value| call("session_answer", value);
        let deny = answer(json!({
            "session": "api", "request": "r7", "tool": "Bash", "answer": "deny",
            "reason": "secret plans"
        }))
        .unwrap();
        assert_eq!(
            deny,
            Call::Answer {
                session: "api".into(),
                request: "r7".into(),
                tool: "Bash".into(),
                answer: "deny".into(),
                reason: Some("secret plans".into()),
            }
        );
        assert_eq!(deny.hold(), Hold::Job(TYPING_REPLY_WITHIN));
        // Its reason is the agent's text, never logged.
        assert!(!format!("{deny:?}").contains("secret plans"));
        let whole = json!({ "session": "api", "request": "r7", "tool": "Bash", "answer": "allow" });
        assert!(answer(whole.clone()).is_ok());
        for missing in ["session", "request", "tool", "answer"] {
            let mut part = whole.clone();
            part.as_object_mut().unwrap().remove(missing);
            assert!(answer(part).is_err(), "{missing}");
        }
        for bad in ["yes", "Allow", ""] {
            let mut wrong = whole.clone();
            wrong["answer"] = json!(bad);
            assert!(answer(wrong).is_err(), "{bad:?}");
        }
        let mut extra = whole.clone();
        extra["mode"] = json!("auto");
        assert!(answer(extra).is_err());
        let mut long = whole;
        long["reason"] = json!("x".repeat(super::MAX_REASON + 1));
        assert!(answer(long).is_err());
    }

    #[test]
    fn a_draft_is_a_commit_message_of_at_most_16_kib_with_its_id() {
        let draft = |value: Value| call("draft_set", value);
        let set = draft(json!({ "kind": "commit", "id": "ab", "text": "Fix it" })).unwrap();
        assert_eq!(
            set,
            Call::DraftSet {
                id: "ab".into(),
                text: "Fix it".into()
            }
        );
        assert_eq!(set.hold(), Hold::Job(TYPING_REPLY_WITHIN));
        // Its text is never logged.
        assert!(!format!("{set:?}").contains("Fix it"));
        assert!(draft(json!({ "kind": "pr", "id": "ab", "text": "x" })).is_err());
        assert!(draft(json!({ "id": "ab", "text": "x" })).is_err());
        assert!(draft(json!({ "kind": "commit", "text": "x" })).is_err());
        assert!(draft(json!({ "kind": "commit", "id": "ab", "text": "" })).is_err());
        assert!(draft(json!({ "kind": "commit", "id": "ab", "text": "x", "y": 1 })).is_err());
        let long = "x".repeat(super::MAX_DRAFT + 1);
        assert!(draft(json!({ "kind": "commit", "id": "ab", "text": long })).is_err());
        let full = "x".repeat(super::MAX_DRAFT);
        assert!(draft(json!({ "kind": "commit", "id": "ab", "text": full })).is_ok());
    }

    #[test]
    fn a_repository_of_a_space_is_named_by_repo() {
        let repo = |call: Call| match call {
            Call::WorktreeList { repo }
            | Call::StartWorktree { repo, .. }
            | Call::Start { repo, .. } => repo,
            _ => None,
        };
        let named = |method: &str, mut value: Value| {
            value["repo"] = json!("api");
            repo(call(method, value).unwrap())
        };
        assert_eq!(named("worktree_list", json!({})).as_deref(), Some("api"));
        let start = json!({ "branch": "x", "brief": "b" });
        assert_eq!(
            named("start_worktree_session", start).as_deref(),
            Some("api")
        );
        assert_eq!(named("session_start", json!({})).as_deref(), Some("api"));
        assert_eq!(repo(call("session_start", json!({})).unwrap()), None);
        assert!(call("worktree_list", json!({ "repo": "" })).is_err());
        let long = "r".repeat(MAX_NAME + 1);
        let start = json!({ "branch": "x", "brief": "b", "repo": long });
        assert!(call("start_worktree_session", start).is_err());
        // `worktree_list`'s may be a path (ADR 0222), as long as any other path.
        let path = format!("/{}", "r".repeat(MAX_NAME));
        assert!(call("worktree_list", json!({ "repo": path })).is_ok());
        let long = "r".repeat(super::MAX_PATH + 1);
        assert!(call("worktree_list", json!({ "repo": long })).is_err());
        assert!(call("space_status", json!({ "repo": "api" })).is_err());
        assert_eq!(call("space_status", json!({})).unwrap().hold(), Hold::Usual);
    }

    #[test]
    fn with_dirs_names_at_most_eight_absolute_directories() {
        let dirs = |call: Call| match call {
            Call::StartWorktree { with_dirs, .. } | Call::Start { with_dirs, .. } => with_dirs,
            _ => Vec::new(),
        };
        let abs = |name: &str| std::env::temp_dir().join(name).display().to_string();
        let start = |with: Value| call("session_start", json!({ "with_dirs": with }));
        assert_eq!(
            dirs(call("session_start", json!({})).unwrap()),
            Vec::<std::path::PathBuf>::new()
        );
        let two = dirs(start(json!([abs("a"), abs("b"), abs("a")])).unwrap());
        assert_eq!(two.len(), 2, "a path named twice is one");
        let worktree = json!({ "branch": "x", "brief": "b", "with_dirs": [abs("a")] });
        assert_eq!(
            dirs(call("start_worktree_session", worktree).unwrap()).len(),
            1
        );
        let nine: Vec<String> = (0..9).map(|n| abs(&n.to_string())).collect();
        assert!(start(json!(nine)).is_err());
        assert!(start(json!(["relative"])).is_err());
        assert!(start(json!([""])).is_err());
        assert!(start(json!("not a list")).is_err());
        assert!(start(json!([1])).is_err());
    }

    #[test]
    fn a_model_is_one_word_of_a_models_characters_within_bounds() {
        let model = |call: Call| match call {
            Call::StartWorktree { runs, .. } | Call::Start { runs, .. } => runs.model,
            _ => None,
        };
        let start = |value: Value| call("session_start", json!({ "model": value }));
        let worktree = |value: Value| {
            call(
                "start_worktree_session",
                json!({ "branch": "x", "brief": "b", "model": value }),
            )
        };
        assert_eq!(model(call("session_start", json!({})).unwrap()), None);
        for good in [
            "sonnet",
            "opus",
            "haiku",
            "fable",
            "claude-opus-5-5",
            "claude-opus-5-5[1m]",
            "us.anthropic.claude-sonnet-5-5-v1:0",
            "arn:aws:bedrock:us-east-1:1:inference-profile/x",
            "claude@2026",
        ] {
            assert_eq!(model(start(json!(good)).unwrap()).as_deref(), Some(good));
            assert_eq!(model(worktree(json!(good)).unwrap()).as_deref(), Some(good));
        }
        let longest = "m".repeat(super::MAX_MODEL);
        assert!(start(json!(longest)).is_ok());
        let over = "m".repeat(super::MAX_MODEL + 1);
        for bad in [
            json!(""),
            json!(over),
            json!("-p"),
            json!("--dangerously-skip-permissions"),
            json!("sonnet opus"),
            json!("sonnet\n"),
            json!("so;rm"),
            json!("$(x)"),
            json!("a=b"),
            json!("o\u{2064}pus"),
            json!("ｏｐｕｓ"),
            json!(3),
            json!(["opus"]),
        ] {
            assert!(start(bad.clone()).is_err(), "{bad}");
            assert!(worktree(bad.clone()).is_err(), "{bad}");
        }
        let why = start(json!("-p")).unwrap_err();
        assert!(why.contains("\"model\""), "{why}");
    }

    #[test]
    fn a_mode_is_native_or_tui_and_none_when_not_given() {
        let mode = |call: Call| match call {
            Call::StartWorktree { runs, .. } | Call::Start { runs, .. } => runs.mode,
            _ => None,
        };
        let start = |value: Value| call("session_start", json!({ "mode": value }));
        let worktree = |value: Value| {
            call(
                "start_worktree_session",
                json!({ "branch": "x", "brief": "b", "mode": value }),
            )
        };
        assert_eq!(mode(call("session_start", json!({})).unwrap()), None);
        for (said, run) in [("native", RunMode::Native), ("tui", RunMode::Tui)] {
            assert_eq!(mode(start(json!(said)).unwrap()), Some(run));
            assert_eq!(mode(worktree(json!(said)).unwrap()), Some(run));
            assert_eq!(run.name(), said);
        }
        for bad in [
            json!(""),
            json!("Native"),
            json!("TUI"),
            json!("terminal"),
            json!(1),
            json!(true),
        ] {
            assert!(start(bad.clone()).is_err(), "{bad}");
            assert!(worktree(bad.clone()).is_err(), "{bad}");
        }
        let why = start(json!("auto")).unwrap_err();
        assert!(why.contains("\"mode\""), "{why}");
    }

    #[test]
    fn a_rename_names_a_session_and_a_name_each_within_bounds() {
        let rename = |value: Value| call("session_rename", value);
        let name = "n".repeat(MAX_NAME);
        let long = "n".repeat(MAX_NAME + 1);
        assert!(rename(json!({ "session": "x", "name": name })).is_ok());
        assert!(rename(json!({ "session": "x", "name": long })).is_err());
        assert!(rename(json!({ "session": long, "name": "y" })).is_err());
        assert!(rename(json!({ "session": "x" })).is_err());
        assert!(rename(json!({ "name": "y" })).is_err());
        assert!(rename(json!({ "session": "x", "name": "" })).is_err());
        assert!(rename(json!({ "session": "x", "name": "y", "z": 1 })).is_err());
    }

    #[test]
    fn an_archive_names_one_session_within_bounds() {
        let archive = |value: Value| call("session_archive", value);
        assert!(archive(json!({ "session": "n".repeat(MAX_NAME) })).is_ok());
        assert!(archive(json!({ "session": "n".repeat(MAX_NAME + 1) })).is_err());
        assert!(archive(json!({})).is_err());
        assert!(archive(json!({ "session": "" })).is_err());
        assert!(archive(json!({ "session": "x", "stop": true })).is_err());
    }

    #[test]
    fn arguments_are_checked_at_their_bounds() {
        let long = "b".repeat(MAX_NAME + 1);
        assert!(call("session_state", json!({ "session": long })).is_err());
        assert!(call("session_state", json!({})).is_err());
        assert!(call("session_state", json!({ "session": "" })).is_err());
        let long = "b".repeat(MAX_NAME + 1);
        assert!(call("session_resume", json!({ "session": long })).is_err());
        assert!(call("session_resume", json!({})).is_err());
        assert!(call("session_resume", json!({ "session": "x", "brief": "y" })).is_err());
        assert!(call("session_list", json!({ "offset": -1 })).is_err());
        assert!(call("worktree_list", json!({ "x": 1 })).is_err());
        assert!(call("worktree_remove", json!({ "path": "relative" })).is_err());
        assert!(call("worktree_remove", json!({})).is_err());
        let brief = "a".repeat(MAX_BRIEF);
        assert!(
            call(
                "start_worktree_session",
                json!({ "branch": "x", "brief": brief })
            )
            .is_ok()
        );
        let over = "a".repeat(MAX_BRIEF + 1);
        assert!(
            call(
                "start_worktree_session",
                json!({ "branch": "x", "brief": over })
            )
            .is_err()
        );
        assert!(call("start_worktree_session", json!({ "branch": "x" })).is_err());
        assert!(
            call(
                "start_worktree_session",
                json!({ "branch": "x", "brief": " \n" })
            )
            .is_err()
        );
        assert!(call("session_start", json!({ "directory": "r" })).is_err());
        assert!(call("session_start", json!({ "brief": 3 })).is_err());
        let space = "s".repeat(super::MAX_SPACE_NAME);
        assert!(call("move_to_space", json!({ "space": space })).is_ok());
        let over = "s".repeat(super::MAX_SPACE_NAME + 1);
        assert!(call("move_to_space", json!({ "space": over })).is_err());
        assert!(call("move_to_space", json!({})).is_err());
        assert!(call("move_to_space", json!({ "space": "" })).is_err());
        assert!(call("move_to_space", json!({ "space": "x", "pid": 1 })).is_err());
    }

    /// A new space takes a description within a space's bytes, an absolute repository and a
    /// name within a label's, and nothing else (ADR 0265).
    #[test]
    fn a_new_space_is_a_description_an_absolute_repository_and_a_name() {
        let abs = std::env::temp_dir().join("web").display().to_string();
        let made = call(
            "space_new",
            json!({ "description": "Fix it", "repo": abs, "name": "ログイン" }),
        )
        .unwrap();
        let Call::SpaceNew {
            description,
            repo,
            name,
            issue,
            ..
        } = &made
        else {
            panic!("not a space_new: {made:?}");
        };
        assert_eq!(description, "Fix it");
        assert!(repo.is_some());
        assert_eq!(name.as_deref(), Some("ログイン"));
        assert_eq!(issue, &None);
        assert_eq!(made.hold(), Hold::Person, "it may ask");
        assert_eq!(format!("{made:?}"), "space_new", "its text is never logged");
        let alone = call("space_new", json!({ "description": "Fix it" })).unwrap();
        assert!(matches!(
            alone,
            Call::SpaceNew {
                repo: None,
                name: None,
                ..
            }
        ));
        assert!(call("space_new", json!({})).is_err());
        assert!(call("space_new", json!({ "description": "" })).is_err());
        let long = "d".repeat(super::MAX_SPACE_DESCRIPTION + 1);
        assert!(call("space_new", json!({ "description": long })).is_err());
        let relative = json!({ "description": "x", "repo": "web" });
        assert!(call("space_new", relative).is_err());
        let name = "n".repeat(super::MAX_SPACE_LABEL + 1);
        assert!(call("space_new", json!({ "description": "x", "name": name })).is_err());
        let linked = call("space_new", json!({ "description": "x", "issue": "#12" })).unwrap();
        assert!(matches!(linked, Call::SpaceNew { issue: Some(ref i), .. } if i == "#12"));
        let twin = json!({ "description": "x", "duplicate": true });
        let twin = call("space_new", twin).unwrap();
        assert!(matches!(
            twin,
            Call::SpaceNew {
                duplicate: true,
                ..
            }
        ));
        assert!(
            call(
                "space_new",
                json!({ "description": "x", "duplicate": "yes" })
            )
            .is_err()
        );
        let issue = "i".repeat(super::MAX_SPACE_ISSUE + 1);
        assert!(call("space_new", json!({ "description": "x", "issue": issue })).is_err());
        let slug = json!({ "description": "x", "slug": "x" });
        assert!(call("space_new", slug).is_err());
    }

    #[test]
    fn an_added_repository_is_one_absolute_path_within_bounds() {
        let abs = std::env::temp_dir().join("web").display().to_string();
        assert!(call("space_add_repo", json!({ "path": abs })).is_ok());
        assert!(call("space_add_repo", json!({ "path": "web" })).is_err());
        assert!(call("space_add_repo", json!({})).is_err());
        assert!(call("space_add_repo", json!({ "path": "" })).is_err());
        assert!(call("space_add_repo", json!({ "path": abs, "repo": "x" })).is_err());
        let long = format!("/{}", "p".repeat(super::MAX_PATH));
        assert!(call("space_add_repo", json!({ "path": long })).is_err());
    }

    #[test]
    fn only_asking_calls_wait_for_the_person_and_briefs_never_show() {
        let start = call(
            "start_worktree_session",
            json!({ "branch": "x", "brief": "secret plan" }),
        )
        .unwrap();
        assert_eq!(start.hold(), Hold::Person);
        assert!(!format!("{start:?}").contains("secret"));
        let resume = call("session_resume", json!({ "session": "api" })).unwrap();
        assert_eq!(resume.hold(), Hold::Person);
        assert_eq!(call("session_list", json!({})).unwrap().hold(), Hold::Usual);
        let rename = call("session_rename", json!({ "session": "a", "name": "b" })).unwrap();
        assert_eq!(
            rename.hold(),
            Hold::Job(TYPING_REPLY_WITHIN),
            "it asks nothing"
        );
        let archive = call("session_archive", json!({ "session": "a" })).unwrap();
        assert_eq!(archive.hold(), Hold::Person, "it may ask");
        let moving = call("move_to_space", json!({ "space": "x" })).unwrap();
        assert_eq!(moving.hold(), Hold::Person);
        let abs = std::env::temp_dir().join("web").display().to_string();
        let adding = call("space_add_repo", json!({ "path": abs })).unwrap();
        assert_eq!(adding.hold(), Hold::Person, "it may ask");
        let close = call("space_close", json!({ "space": "fix-login" })).unwrap();
        assert_eq!(
            close.hold(),
            Hold::Job(TYPING_REPLY_WITHIN),
            "it asks nothing"
        );
        let restart = call("restart", json!({})).unwrap();
        assert_eq!(restart.hold(), Hold::Person, "it may ask");
        assert_eq!(format!("{restart:?}"), "restart");
        assert!(matches!(
            call("worktree_list", json!({})).unwrap().hold(),
            Hold::Job(_)
        ));
    }

    /// An add names a repository and a whole number from 1, and nothing more (ADR 0275).
    #[test]
    fn a_pull_add_names_a_repository_and_a_number() {
        let add = call("space_pull_add", json!({ "repo": "api", "number": 12 })).unwrap();
        assert_eq!(
            add,
            Call::SpacePullAdd {
                repo: "api".into(),
                number: 12
            }
        );
        assert!(matches!(add.hold(), Hold::Job(_)), "it waits for gh");
        for bad in [
            json!({ "repo": "api" }),
            json!({ "number": 12 }),
            json!({ "repo": "api", "number": 0 }),
            json!({ "repo": "api", "number": -3 }),
            json!({ "repo": "api", "number": 1.5 }),
            json!({ "repo": "api", "number": "12" }),
            json!({ "repo": "api", "number": super::MAX_PULL_NUMBER + 1 }),
            json!({ "repo": "api", "number": 12, "title": "x" }),
        ] {
            assert!(call("space_pull_add", bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_report_is_handed_on_as_it_came_and_a_read_names_its_session() {
        let fields = json!({ "status": "done", "more": [1] });
        let Ok(Call::Report { fields: given }) = call("session_report", fields.clone()) else {
            panic!("no report");
        };
        assert_eq!(Value::Object(given), fields);
        let read = |params| call("session_report_read", params);
        assert!(matches!(
            read(json!({ "session": "api" })),
            Ok(Call::ReportRead { before: None, .. })
        ));
        assert!(matches!(
            read(json!({ "session": "api", "before": 41 })),
            Ok(Call::ReportRead {
                before: Some(41),
                ..
            })
        ));
        for wrong in [
            json!({}),
            json!({ "session": "api", "before": "41" }),
            json!({ "session": "api", "after": 1 }),
        ] {
            assert!(read(wrong).is_err());
        }
    }
}
