//! `.je-meta.json`, the contest `je prepare` wrote (ADR 0191): found from a directory up, read
//! within [`MAX_META`], and the problem's page chosen from it. It names no program and nothing
//! in it runs: only its addresses are read, and only a judge's `https` page opens.
//!
//! Must not depend on: the editor or the UI thread; [`find`] reads the disk, so it runs on
//! jejeje's thread.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use oso_platform::file_meta::open_regular_here;
use oso_platform::privacy;
use serde_json::Value;

/// The file's name.
pub(super) const META: &str = ".je-meta.json";
/// The most bytes of it read: a contest's tasks take a few KiB.
pub(super) const MAX_META: u64 = 256 * 1024;
/// The longest address opened, as the system's opener takes it.
const MAX_LINK: usize = 2048;
/// The judges whose pages open: AtCoder, Codeforces, yukicoder and AOJ, as `je` knows them.
pub(super) const JUDGES: [&str; 4] = [
    "atcoder.jp",
    "codeforces.com",
    "yukicoder.me",
    "onlinejudge.u-aizu.ac.jp",
];

/// What jejeje reads of the file: the contest's address and each task's id and address. Any
/// other field, and any of these that is not a string, is left out.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Meta {
    pub(super) url: Option<String>,
    pub(super) tasks: Vec<(String, String)>,
}

/// The page chosen: the task's, or the contest's when no task has the directory's name.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Page {
    pub(super) url: String,
    pub(super) task: bool,
}

/// The nearest `.je-meta.json` from `start` up, with its bytes: `None` if no directory on the
/// way holds one. Only a regular file of this user's is read: a link of that name, which could
/// lead out of the project, a directory, a pipe or a device is passed, never opened, as is a
/// file another user planted in a shared directory above, and a file larger than
/// [`MAX_META`] is refused.
pub(super) fn find(start: &Path) -> Result<Option<(PathBuf, Vec<u8>)>, String> {
    for directory in start.ancestors() {
        let path = directory.join(META);
        let opened = match open_regular_here(&path) {
            Ok(Some((file, metadata))) if privacy::is_this_users(&metadata) => file,
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            // A directory that cannot be looked into is passed too, as jejeje.el passes a file
            // it cannot read.
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => continue,
            Err(e) => return Err(format!("{META} cannot be read: {e}")),
        };
        let mut bytes = Vec::new();
        opened
            .take(MAX_META + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("{META} cannot be read: {e}"))?;
        if bytes.len() as u64 > MAX_META {
            return Err(format!("{META} is larger than {} KiB", MAX_META / 1024));
        }
        return Ok(Some((path, bytes)));
    }
    Ok(None)
}

/// The contest's and the tasks' addresses in `text`, a JSON object.
pub(super) fn parse(text: &[u8]) -> Result<Meta, String> {
    let value: Value =
        serde_json::from_slice(text).map_err(|_| format!("{META} is not valid JSON"))?;
    let Value::Object(fields) = value else {
        return Err(format!("{META} is not a JSON object"));
    };
    let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_owned);
    let tasks = match fields.get("tasks") {
        Some(Value::Array(tasks)) => tasks
            .iter()
            .filter_map(|task| Some((text(task.get("id"))?, text(task.get("url"))?)))
            .collect(),
        _ => Vec::new(),
    };
    Ok(Meta {
        url: text(fields.get("url")),
        tasks,
    })
}

/// The task a directory is of: its own name, in lower case, as jejeje.el takes it.
pub(super) fn task_id(directory: &Path) -> Option<String> {
    Some(directory.file_name()?.to_string_lossy().to_lowercase())
}

/// The page of `task`, told apart from case, else the contest's.
pub(super) fn page(meta: &Meta, task: &str) -> Option<Page> {
    let found = (meta.tasks.iter()).find(|(id, _)| id.to_lowercase() == task);
    match found {
        Some((_, url)) => Some(Page {
            url: url.clone(),
            task: true,
        }),
        None => meta.url.clone().map(|url| Page { url, task: false }),
    }
}

/// Whether `url` is a page of one of the four judges, to open with the system's opener:
/// `https://`, a host of [`JUDGES`] as written, with no user part and no port, then a path, a
/// query or a fragment of plain characters only, as `open_link` takes them.
pub(super) fn judge_page(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    url.len() <= MAX_LINK && JUDGES.contains(&&rest[..end]) && rest.bytes().all(plain)
}

/// Whether `url`, an address not opened, is put in the kill ring: `http://` or `https://`, a
/// host, at most [`MAX_LINK`] bytes, and only [`plain`] characters, so that what is pasted from
/// it is an address and never a command. Anything else is only shown.
pub(super) fn copied_address(url: &str) -> bool {
    let rest = (url.strip_prefix("https://")).or_else(|| url.strip_prefix("http://"));
    rest.is_some_and(|rest| {
        url.len() <= MAX_LINK
            && !rest.is_empty()
            && !rest.starts_with('/')
            && rest.bytes().all(plain)
    })
}

/// The characters an address opened or copied may hold: letters, digits and `-._~:/?#=%&`,
/// none of which an opener or a shell takes apart; `@` is left out, so no user part either.
fn plain(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~:/?#=%&".contains(&b)
}

#[cfg(test)]
#[path = "meta_tests.rs"]
mod tests;
