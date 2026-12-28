//! The text of a report's file, written and read (ADR 0352, section 11).
//!
//! Must not depend on: files, git's runs, threads, the UI or the app; plain values in and out.
//!
//! - It is never longer than what is read again: the list of files goes first, then a TUI worker's commands.
//! - What is read is another program's word: a report passes the checks of a call, a time and a commit are what they
//!   are named, and a part that does not pass is left out.

use serde_json::{Map, Value, json};

use super::{Filed, Kept, MAX_BYTES};
use crate::git::Id;
use crate::sessions::report::reply::{Changed, MAX_FILES, Tree};
use crate::sessions::report::{self, Report, Words};
use crate::sessions::worktree::seen::Files;

/// What the file is written as.
const VERSION: u64 = 1;

/// The longest time, branch and path taken, in bytes.
const MAX_TIME: usize = 64;
const MAX_NAME: usize = 4096;

const NOT_READ: &str = "oso could not read it as the report was filed";

/// `kept` as the text of its file, of at most [`MAX_BYTES`].
pub(super) fn write(kept: &Kept) -> String {
    let text = |list, commands| {
        json!({
            "version": VERSION,
            "filed": kept.filed.as_ref().map(|filed| filed_value(filed, list)),
            "commands": kept.commands.as_ref().filter(|_| commands),
        })
        .to_string()
    };
    let all = text(true, true);
    if all.len() <= MAX_BYTES {
        return all;
    }
    let shorter = text(false, true);
    if shorter.len() <= MAX_BYTES {
        return shorter;
    }
    text(false, false)
}

/// What `bytes` hold; `None` if they are none of [`write`]'s.
pub(super) fn read(bytes: &[u8]) -> Option<Kept> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    if value.get("version")?.as_u64()? != VERSION {
        return None;
    }
    Some(Kept {
        filed: value.get("filed").and_then(filed_of),
        commands: (value.get("commands"))
            .filter(|commands| commands.is_object())
            .cloned(),
    })
}

fn filed_value(filed: &Filed, list: bool) -> Value {
    let Report {
        number,
        filed: time,
        read,
        words,
    } = &filed.report;
    json!({
        "number": number,
        "time": time,
        "read": read,
        "told": filed.told,
        "seen": filed.seen,
        "words": words_value(words),
        "tree": filed.tree.as_ref().ok().map(tree_value),
        "files": filed.files.as_ref().map(|files| files.kept(list)),
    })
}

fn filed_of(value: &Value) -> Option<Filed> {
    let time = value.get("time")?.as_str()?;
    let plain = time.len() <= MAX_TIME && time.bytes().all(|b| b.is_ascii_graphic());
    let words = report::read(value.get("words")?.as_object()?).ok()?;
    Some(Filed {
        report: Report {
            number: value.get("number")?.as_u64()?,
            filed: plain.then(|| time.to_owned())?,
            read: value.get("read")?.as_bool()?,
            words,
        },
        tree: value.get("tree").and_then(tree_of).ok_or(NOT_READ),
        files: value.get("files").and_then(Files::again),
        // Older files have neither.
        told: value.get("told").and_then(Value::as_bool).unwrap_or(false),
        seen: value.get("seen").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// `words` as the arguments of a call that files them.
fn words_value(words: &Words) -> Value {
    let claims = words.commands.iter().map(|claim| {
        json!({ "command": claim.command, "outcome": claim.outcome.name(), "note": claim.note })
    });
    json!({
        "status": words.status.name(),
        "summary": words.summary,
        "commands": claims.collect::<Vec<_>>(),
        "left": words.left,
        "stopped": words.stopped,
    })
}

fn tree_value(tree: &Tree) -> Value {
    let files = tree.files.iter().map(|file| match file.lines {
        None => json!({ "path": file.path }),
        Some((added, removed)) => {
            json!({ "path": file.path, "added": added, "removed": removed })
        }
    });
    json!({
        "commit": tree.commit,
        "branch": tree.branch,
        "compared_with": tree.compared_with,
        "files": files.collect::<Vec<_>>(),
        "more_files": tree.more_files,
        "uncommitted": tree.uncommitted,
        "secret": tree.secret,
        "not_looked_at": tree.not_looked_at,
    })
}

fn tree_of(value: &Value) -> Option<Tree> {
    let fields = value.as_object()?;
    let files = fields.get("files")?.as_array()?;
    if files.len() > MAX_FILES {
        return None;
    }
    Some(Tree {
        commit: Id::parse(fields.get("commit")?.as_str()?.as_bytes())?
            .as_str()
            .to_owned(),
        branch: match fields.get("branch")? {
            Value::Null => None,
            branch => Some(name(branch)?),
        },
        compared_with: name(fields.get("compared_with")?)?,
        files: files.iter().map(changed_of).collect::<Option<_>>()?,
        more_files: count(fields, "more_files")?,
        uncommitted: count(fields, "uncommitted")?,
        secret: count(fields, "secret")?,
        not_looked_at: count(fields, "not_looked_at")?,
    })
}

fn changed_of(value: &Value) -> Option<Changed> {
    let fields = value.as_object()?;
    Some(Changed {
        path: name(fields.get("path")?)?,
        lines: match fields.get("added") {
            None => None,
            Some(_) => Some((count(fields, "added")?, count(fields, "removed")?)),
        },
    })
}

fn name(value: &Value) -> Option<String> {
    (value.as_str())
        .filter(|name| name.len() <= MAX_NAME)
        .map(str::to_owned)
}

fn count(fields: &Map<String, Value>, key: &str) -> Option<usize> {
    usize::try_from(fields.get(key)?.as_u64()?).ok()
}
