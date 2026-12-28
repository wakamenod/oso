//! A session's own `--settings` (ADR 0121, Q15; ADR 0165): the JSON of the parts oso turns on
//! for one session, the hook that steers Claude away from its worktree tools
//! (`worktree::steer`), the hooks that tell oso of a worker's commands (`ran::hook`, ADR 0352), Remote Control turned off, and a native session's thoughts sent with
//! their summaries' text. Nothing is written into Claude Code's settings files.
//!
//! Must not depend on: `app`, `dispatch`, the file system or sockets; plain functions over
//! values.

use std::fmt;
use std::path::Path;

use serde_json::{Map, Value, json};

use super::driver::hooks::{BEGINS, ENDS};
use super::ran::hook as ran;
use super::worktree::steer::{HOOK, MATCHER};

/// The setting that turns Remote Control off: the CLI then refuses a request to connect the
/// session to claude.ai. No project's setting turns it back on. It is no boundary (ADR 0165).
const DISABLE_REMOTE_CONTROL: &str = "disableRemoteControl";

/// The person's setting that connects each session as it starts.
const AT_STARTUP: &str = "remoteControlAtStartup";

/// The documented setting that has the CLI send a summary of each thought, whose first line a
/// folded thought's row shows (ADR 0327, as amended 2026-12-21). Without it a thought comes
/// with no text. Its summary costs nothing more: the thinking is billed alike, shown or not.
const THOUGHT_SUMMARIES: &str = "showThinkingSummaries";

/// The one tool of oso's that a worker calls with no question, as Claude Code names it. In plan mode it asks all the
/// same.
const REPORT: &str = "mcp__oso__session_report";

/// How long Claude Code gives a hook that tells of a command, in seconds; it gives up sooner itself.
const TELLS_WITHIN: u32 = 10;

/// What a session's `--settings` says of Remote Control.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RemoteControl {
    /// Nothing: a terminal's, where the person's own settings decide (ADR 0165).
    #[default]
    Own,
    /// It is off: every native session's, and every one-shot run's.
    Off,
    /// It is not off, and only oso's request connects it (ADR 0181): the person's setting that
    /// connects each session as it starts is off there. Not measured with a connection.
    Asked,
}

/// What a session's `--settings` holds, built from parts so that later parts (a status line,
/// ADR 0126) join the same object: a line has one `--settings`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Parts {
    /// `[sessions] steer_worktrees`: install the hook.
    pub steer_worktrees: bool,
    /// The process id of the oso that hears of the session's commands (ADR 0352): install those hooks.
    pub tells: Option<u32>,
    /// Another session started it: its tool that files a report runs unasked (ADR 0352, section 8).
    pub reports: bool,
    pub remote_control: RemoteControl,
    /// A native session's: its thoughts come with their summaries' text.
    pub thought_summaries: bool,
}

/// Why no `--settings` can be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsError {
    /// oso's own path is not UTF-8, and JSON holds only text.
    NotUtf8,
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotUtf8 => f.write_str("oso's own path is not UTF-8, so a hook cannot name it"),
        }
    }
}

impl std::error::Error for SettingsError {}

/// The `--settings` JSON for `parts`, `None` when no part is on. With `steer_worktrees`, a
/// `PreToolUse` hook for `EnterWorktree` and `Bash` that runs `oso` (quoted for a POSIX shell)
/// with [`HOOK`]. With `tells`, hooks in the background around `Bash`, and after an edit, that
/// run `oso` with [`ran::HOOK`] and tell that oso. With `reports`, one rule that allows [`REPORT`]. With Remote Control off, `disableRemoteControl` is
/// true. With `thought_summaries`, `showThinkingSummaries` is true.
///
/// # Errors
///
/// [`SettingsError::NotUtf8`] when a part needs `oso` and its path is not UTF-8.
pub fn settings(oso: &Path, parts: &Parts) -> Result<Option<String>, SettingsError> {
    let mut settings = Map::new();
    let mut hooks = Map::new();
    if parts.steer_worktrees {
        let command = hook(oso, &HOOK.join(" "))?;
        let steers = json!({
            "matcher": MATCHER,
            "hooks": [{"type": "command", "command": command}],
        });
        add(&mut hooks, "PreToolUse", steers);
    }
    if let Some(pid) = parts.tells {
        let command = hook(oso, &format!("{} {pid}", ran::HOOK.join(" ")))?;
        for (event, matcher) in [
            ("PreToolUse", BEGINS),
            ("PostToolUse", ENDS),
            ("PostToolUseFailure", ENDS),
        ] {
            let tells = json!({
                "matcher": matcher,
                "hooks": [{"type": "command", "command": command, "async": true, "timeout": TELLS_WITHIN}],
            });
            add(&mut hooks, event, tells);
        }
    }
    if !hooks.is_empty() {
        settings.insert("hooks".to_owned(), Value::Object(hooks));
    }
    if parts.reports {
        settings.insert("permissions".to_owned(), json!({ "allow": [REPORT] }));
    }
    match parts.remote_control {
        RemoteControl::Own => None,
        RemoteControl::Off => settings.insert(DISABLE_REMOTE_CONTROL.to_owned(), Value::Bool(true)),
        RemoteControl::Asked => settings.insert(AT_STARTUP.to_owned(), Value::Bool(false)),
    };
    if parts.thought_summaries {
        settings.insert(THOUGHT_SUMMARIES.to_owned(), Value::Bool(true));
    }
    Ok((!settings.is_empty()).then(|| Value::Object(settings).to_string()))
}

/// The hook `arguments` of `oso`, as a shell runs it.
fn hook(oso: &Path, arguments: &str) -> Result<String, SettingsError> {
    let oso = oso.to_str().ok_or(SettingsError::NotUtf8)?;
    Ok(format!("{} {arguments}", shell_quote(oso)))
}

fn add(hooks: &mut Map<String, Value>, event: &str, entry: Value) {
    let of = hooks.entry(event).or_insert_with(|| json!([]));
    if let Some(of) = of.as_array_mut() {
        of.push(entry);
    }
}

/// The `--settings` that turn Remote Control off alone, for a run that is no session.
pub fn remote_control_off() -> String {
    json!({ DISABLE_REMOTE_CONTROL: true }).to_string()
}

/// `text` single-quoted for a POSIX shell: each `'` becomes `'\''`.
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests;
