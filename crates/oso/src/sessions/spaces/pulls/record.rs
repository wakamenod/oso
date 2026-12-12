//! The spaces' pull requests kept (ADR 0243): `oso/space-pulls-2` in the per-user state
//! directory, beside `spaces`, its version's line first, then one JSON object a line. Reading
//! it starts nothing.
//!
//! Must not depend on: threads, the UI or `app`; the sessions worker reads and writes it,
//! never the UI thread.
//!
//! - It is read as `spaces` is: only if the directory is private and the file a regular one of
//!   this user's with one name, at most [`MAX_BYTES`] and [`MAX_ALL`] lines. A line that does
//!   not hold a whole, valid pull request is left out, and only how many were is logged.
//! - A write replaces the file whole, through a `.part`, or leaves it as it was. It keeps the
//!   lines of spaces this instance does not know, so that two instances do not drop each
//!   other's.
//! - **Version 2** (ADR 0275, Q1) adds a merged pull request's base, head and merge commit, the
//!   state `landed`, and when it was judged. Version 1, `space-pulls`, had no version line, and a
//!   build that reads it drops a line of a state it does not know, then writes the file without
//!   it: so version 2 has a file of its own, and an older build keeps reading and writing
//!   version 1's, which this one reads only while its own is missing. A file of another version
//!   is not read, nor replaced.
//! - **`"added": "hand"`** marks one added by hand (ADR 0275, step 6a), with no new version: a
//!   build before it ignores the key, shows the pull request as found in its repository's root,
//!   and drops only the mark when it writes the file.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use oso_platform::privacy::PrivateDir;
use serde_json::{Map, Value, json};

use super::{MAX_ALL, MAX_BRANCH, MAX_SESSION_NAME, MAX_SESSIONS, MAX_TITLE, PullState, SpacePull};
use crate::sessions::identity::SessionId;
use crate::sessions::record::{read_file, replace_file};
use crate::sessions::spaces::stored::SpaceId;

/// The file's name in its directory.
const FILE: &str = "space-pulls-2";
/// Where a write goes first, so that the file is whole or not there.
const PART: &str = "space-pulls-2.part";
/// Version 1's file, read while [`FILE`] is missing.
const FIRST: &str = "space-pulls";
/// The version [`FILE`] holds, on its first line.
const VERSION: u64 = 2;
/// The longest commit id kept, in hex digits.
const ID: usize = 40;
/// The most bytes read or written of the file.
pub const MAX_BYTES: u64 = 256 * 1024;
/// The longest path kept, in bytes.
const MAX_PATH: usize = 4096;
/// The longest repository kept, `HOST/OWNER/NAME`, in bytes.
const MAX_REPO: usize = 300;

/// The pull requests the file in `state_dir` holds: none if there is no file, or one that may
/// not be read, which is logged.
pub fn read(state_dir: &Path) -> Vec<SpacePull> {
    match read_checked(state_dir) {
        Ok(pulls) => pulls.unwrap_or_default(),
        Err(e) => {
            log::warn!("not reading the spaces' pull requests: {e}");
            Vec::new()
        }
    }
}

/// What the file holds, else version 1's while it is missing.
fn read_checked(state_dir: &Path) -> io::Result<Option<Vec<SpacePull>>> {
    match read_own(state_dir)? {
        Some(pulls) => Ok(Some(pulls)),
        None => Ok(read_file(state_dir, FIRST, MAX_BYTES)?.map(|bytes| parse(&bytes))),
    }
}

/// What [`FILE`] holds: `None` if there is none, and an error if there is one that may not be
/// read or is of another version, which a write must then not replace.
fn read_own(state_dir: &Path) -> io::Result<Option<Vec<SpacePull>>> {
    let Some(bytes) = read_file(state_dir, FILE, MAX_BYTES)? else {
        return Ok(None);
    };
    let end = bytes
        .iter()
        .position(|&b| b == b'\n')
        .unwrap_or(bytes.len());
    let (first, rest) = (&bytes[..end], bytes.get(end + 1..).unwrap_or_default());
    let version = serde_json::from_slice::<Value>(first)
        .ok()
        .and_then(|head| head.get("version")?.as_u64());
    if version != Some(VERSION) {
        return Err(io::Error::other("it is another version's"));
    }
    Ok(Some(parse(rest)))
}

/// The pull requests in the file's bytes, the last of a repository's number kept, at most
/// [`MAX_ALL`].
fn parse(bytes: &[u8]) -> Vec<SpacePull> {
    let mut pulls: Vec<SpacePull> = Vec::new();
    let mut bad = 0;
    for line in bytes.split(|&b| b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Some(pull) = parse_line(line) else {
            bad += 1;
            continue;
        };
        match (pulls.iter_mut()).find(|p| p.repo == pull.repo && p.number == pull.number) {
            Some(kept) => *kept = pull,
            None => pulls.push(pull),
        }
    }
    if bad > 0 {
        log::warn!("left out {bad} lines of the spaces' pull requests that hold none");
    }
    pulls.truncate(MAX_ALL);
    pulls
}

/// One line's pull request, if it is whole and valid.
fn parse_line(line: &[u8]) -> Option<SpacePull> {
    let value: Value = serde_json::from_slice(line).ok()?;
    let object = value.as_object()?;
    let text = |key: &str, most: usize| match object.get(key)? {
        Value::String(text) if text.len() <= most => Some(text.clone()),
        _ => None,
    };
    let time = |key: &str| match object.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => value.as_u64().map(Some),
    };
    let sessions = match object.get("sessions") {
        None => Vec::new(),
        Some(Value::Array(items)) if items.len() <= MAX_SESSIONS => {
            items.iter().map(session).collect::<Option<Vec<_>>>()?
        }
        Some(_) => return None,
    };
    let title = text("title", 4 * MAX_TITLE)?;
    let branch = text("branch", MAX_BRANCH)?;
    let repo = text("repo", MAX_REPO)?;
    (plain_branch(&branch) && plain_repo(&repo)).then_some(())?;
    let maybe = |key: &str, most: usize, plain: fn(&str) -> bool| match object.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) if text.len() <= most && plain(text) => Some(Some(text.clone())),
        Some(_) => None,
    };
    let base = maybe("base", MAX_BRANCH, crate::git::plain_branch)?;
    let head = maybe("head", ID, full_id)?;
    let merge = maybe("merge", ID, full_id)?;
    let word = object.get("state")?.as_str()?;
    let (state, landed) = match word {
        "landed" => (PullState::Merged, Some(time("landed")??)),
        word => (PullState::from_word(word)?, None),
    };
    Some(SpacePull {
        space: SpaceId::parse(object.get("space")?.as_str()?)?,
        repo,
        root: path(object.get("root")?.as_str()?)?,
        number: object.get("number")?.as_u64().filter(|n| *n > 0)?,
        branch,
        title: super::cut_title(&title),
        state,
        created: time("created")?,
        ended: time("ended")?,
        worktree: path(object.get("worktree")?.as_str()?)?,
        sessions,
        read: object.get("read")?.as_u64()?,
        base,
        head,
        merge,
        landed,
        judged: time("judged")?,
        by_hand: match object.get("added") {
            None | Some(Value::Null) => false,
            Some(Value::String(added)) if added == "hand" => true,
            Some(_) => return None,
        },
    })
}

/// Whether `id` is a full commit id.
fn full_id(id: &str) -> bool {
    id.len() == ID && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A session as `[id, name]`.
fn session(item: &Value) -> Option<(SessionId, String)> {
    let [id, name] = item.as_array()?.as_slice() else {
        return None;
    };
    let name = name
        .as_str()
        .filter(|name| name.len() <= MAX_SESSION_NAME)?;
    Some((SessionId::parse(id.as_str()?)?, name.to_owned()))
}

/// An absolute path of at most [`MAX_PATH`] bytes.
fn path(text: &str) -> Option<PathBuf> {
    let path = PathBuf::from(text);
    (text.len() <= MAX_PATH && path.is_absolute() && !text.contains('\0')).then_some(path)
}

/// Whether `branch` is one git could name: not empty, no control character or space.
fn plain_branch(branch: &str) -> bool {
    !branch.is_empty() && !branch.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Whether `repo` is `HOST/OWNER/NAME`, each part of the characters a host, a login and a
/// repository's name have, so that the address built from it is a plain one.
fn plain_repo(repo: &str) -> bool {
    let parts: Vec<&str> = repo.split('/').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
}

/// One pull request as its line. A path that is not UTF-8 cannot be written, and its pull
/// request is not kept.
fn line(pull: &SpacePull) -> Option<String> {
    let sessions: Vec<Value> = (pull.sessions.iter())
        .map(|(id, name)| json!([id.as_str(), name]))
        .collect();
    let mut object = Map::new();
    object.insert("space".into(), json!(pull.space.as_str()));
    object.insert("repo".into(), json!(pull.repo));
    object.insert("root".into(), json!(pull.root.to_str()?));
    object.insert("number".into(), json!(pull.number));
    object.insert("branch".into(), json!(pull.branch));
    object.insert("title".into(), json!(pull.title));
    object.insert("state".into(), json!(pull.word()));
    object.insert("created".into(), json!(pull.created));
    object.insert("ended".into(), json!(pull.ended));
    object.insert("worktree".into(), json!(pull.worktree.to_str()?));
    object.insert("sessions".into(), Value::Array(sessions));
    object.insert("read".into(), json!(pull.read));
    for (key, value) in [
        ("base", &pull.base),
        ("head", &pull.head),
        ("merge", &pull.merge),
    ] {
        if let Some(value) = value {
            object.insert(key.into(), json!(value));
        }
    }
    for (key, value) in [("landed", pull.landed), ("judged", pull.judged)] {
        if let Some(value) = value {
            object.insert(key.into(), json!(value));
        }
    }
    if pull.by_hand {
        object.insert("added".into(), json!("hand"));
    }
    Some(Value::Object(object).to_string())
}

/// Writes `space-pulls-2` in `state_dir`, which is made private if it is missing, under its
/// version's line, with the lines already there whose spaces are not in `known`: another
/// instance's. Version 1's file is left as it is, for an older build. At most [`MAX_ALL`] and
/// [`MAX_BYTES`] in all, ours first, a line too large to fit left out, so that the file can
/// always be read back. A file there that may not be read is not replaced.
pub fn write(state_dir: &Path, pulls: &[SpacePull], known: &HashSet<SpaceId>) -> io::Result<()> {
    let theirs = read_own(state_dir)?.unwrap_or_default();
    let directory = PrivateDir::open(state_dir)?;
    let kept = theirs.iter().filter(|pull| !known.contains(&pull.space));
    let mut text = json!({ "version": VERSION }).to_string();
    text.push('\n');
    let most = usize::try_from(MAX_BYTES).unwrap_or(usize::MAX);
    for line in pulls.iter().chain(kept).filter_map(line).take(MAX_ALL) {
        if text.len() + line.len() + 1 > most {
            continue;
        }
        text.push_str(&line);
        text.push('\n');
    }
    replace_file(&directory, FILE, PART, &text)
}

/// [`write`]s, saying in the log when it could not.
pub fn keep(state_dir: &Path, pulls: &[SpacePull], known: &HashSet<SpaceId>) {
    if let Err(e) = write(state_dir, pulls, known) {
        log::warn!("could not keep the spaces' pull requests: {e}");
    }
}

#[cfg(all(test, unix))]
mod tests;
