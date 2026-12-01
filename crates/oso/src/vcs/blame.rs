//! A file's lines, each with the commit that last changed it (ADR 0209), as Emacs's
//! `vc-annotate` shows them: what `git blame --porcelain` gives, read into lines and commits,
//! each commit's age among the file's, and the arguments that read it.
//!
//! Must not depend on: `app`, `dispatch`, git or the file system; these are pure functions of a
//! child's output, which is untrusted: a record that does not parse is skipped, and nothing
//! here panics or grows past its input.
//!
//! - The ages are Emacs's eighteen steps, spread evenly from the newest of the file's commits
//!   to the oldest (its `fullscale`); a line no commit has takes none of them.
//! - A commit's author is cut to [`MAX_AUTHOR`] characters as it is read.
//! - A file's history, the commits that changed it newest first with its name in each,
//!   following its renames, is what `n` and `p` step through (step 2).
//! - Each line keeps its line in its commit's file, where `f` shows it (step 3).

pub(crate) mod work;
pub(crate) mod write;

use std::collections::HashMap;

/// The most lines an annotation reads: a longer file is not annotated.
pub(crate) const MAX_LINES: usize = 100_000;
/// The most bytes of a file's text given to git.
pub(crate) const MAX_INPUT: usize = 32 * 1024 * 1024;
/// The most bytes of git's output read: past it, nothing is shown.
pub(crate) const MAX_OUTPUT: usize = 64 * 1024 * 1024;
/// How many ages the colours tell apart, as Emacs's `vc-annotate` does.
pub(crate) const AGES: usize = 18;
/// The most characters of an author's name kept.
const MAX_AUTHOR: usize = 64;
/// The most bytes of a file's name kept, as git names it.
const MAX_NAME: usize = 4096;
/// The most commits of a file's history read.
pub(crate) const MAX_HISTORY: usize = 10_000;
/// The most bytes of a file's history read.
pub(crate) const MAX_HISTORY_BYTES: usize = 4 * 1024 * 1024;

/// What an annotation reads: the buffer's text, given to git, or the file in a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// The text given on standard input, annotated from `HEAD`.
    Text,
    /// The commit with the full id given.
    Commit(String),
}

/// `git blame`'s arguments for the file git names `path`, from `source`.
pub(crate) fn args(path: &[u8], source: &Source) -> Vec<Vec<u8>> {
    let mut words: Vec<Vec<u8>> = ["blame", "--porcelain", "--no-textconv"]
        .map(|word| word.as_bytes().to_vec())
        .to_vec();
    match source {
        Source::Text => words.extend([b"--contents".to_vec(), b"-".to_vec()]),
        Source::Commit(id) => words.push(id.as_bytes().to_vec()),
    }
    words.push(b"--".to_vec());
    words.push(path.to_vec());
    words
}

/// A commit as an annotation's lines show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Commit {
    /// Its full id, as hex.
    pub(crate) id: String,
    /// Its author's name as git wrote it, which may be any bytes, cut.
    pub(crate) author: Vec<u8>,
    /// The author's time, in seconds since 1970.
    pub(crate) time: i64,
    /// Whether no commit has the line: git's id of all zeros.
    pub(crate) uncommitted: bool,
    /// The commit before it that held its lines, and the file's name there: what `a`
    /// annotates (step 2). None for a commit with none, such as the first.
    pub(crate) previous: Option<(String, Vec<u8>)>,
}

/// A line of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    /// Its commit, in [`Blame::commits`].
    pub(crate) commit: usize,
    /// Its file's name in that commit, in [`Blame::names`].
    pub(crate) name: usize,
    /// Its line in that commit's file, from 1, where `f` puts point (step 3).
    pub(crate) orig: u32,
    /// Its text, without its line break.
    pub(crate) text: Vec<u8>,
}

/// A file's annotation, as git wrote it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Blame {
    pub(crate) commits: Vec<Commit>,
    /// The file's names the lines came from, as git names them.
    pub(crate) names: Vec<Vec<u8>>,
    pub(crate) lines: Vec<Line>,
    /// Whether git wrote more lines than were kept.
    pub(crate) cut: bool,
}

impl Blame {
    /// The age of each commit, 0 the newest to `AGES - 1` the oldest, or `None` for one no
    /// commit has: Emacs's steps over the span from the oldest committed line to the newest.
    pub(crate) fn ages(&self) -> Vec<Option<usize>> {
        let times = || {
            (self.commits.iter())
                .filter(|c| !c.uncommitted)
                .map(|c| c.time)
        };
        let (Some(oldest), Some(newest)) = (times().min(), times().max()) else {
            return vec![None; self.commits.len()];
        };
        let span = i128::from(newest) - i128::from(oldest);
        let steps = i128::try_from(AGES).unwrap_or(18);
        (self.commits.iter())
            .map(|commit| {
                if commit.uncommitted {
                    return None;
                }
                if span <= 0 {
                    return Some(0);
                }
                // The first step whose bound reaches the commit's distance from the newest.
                let away = i128::from(newest) - i128::from(commit.time);
                let step = ((away * steps + span - 1) / span - 1).clamp(0, steps - 1);
                Some(usize::try_from(step).unwrap_or(AGES - 1))
            })
            .collect()
    }
}

/// Reads `git blame --porcelain` output, keeping at most `keep` lines.
pub(crate) fn parse(bytes: &[u8], keep: usize) -> Blame {
    let mut blame = Blame::default();
    let mut ids: HashMap<Vec<u8>, usize> = HashMap::new();
    let mut names: HashMap<Vec<u8>, usize> = HashMap::new();
    // The commit, the name and the line in the commit of the line whose header was read last.
    let mut current: Option<(usize, usize, u32)> = None;
    // Each commit's name, which a group's header that names none goes on with.
    let mut last_names: Vec<usize> = Vec::new();
    let mut name_of = |blame: &mut Blame, name: &[u8]| -> usize {
        let name = &name[..name.len().min(MAX_NAME)];
        if let Some(at) = names.get(name) {
            return *at;
        }
        blame.names.push(name.to_vec());
        names.insert(name.to_vec(), blame.names.len() - 1);
        blame.names.len() - 1
    };
    let none = name_of(&mut blame, b"");
    for line in bytes.split(|&byte| byte == b'\n') {
        if let Some(text) = line.strip_prefix(b"\t") {
            let Some((commit, name, orig)) = current.take() else {
                continue;
            };
            if blame.lines.len() == keep {
                blame.cut = true;
                break;
            }
            let text = text.strip_suffix(b"\r").unwrap_or(text);
            blame.lines.push(Line {
                commit,
                name,
                orig,
                text: text.to_vec(),
            });
            continue;
        }
        let (word, rest) = match line.iter().position(|&byte| byte == b' ') {
            Some(at) => (&line[..at], &line[at + 1..]),
            None => (line, &[][..]),
        };
        if let Some(orig) = header(rest).filter(|_| is_id(word)) {
            let next = blame.commits.len();
            let commit = *ids.entry(word.to_vec()).or_insert(next);
            if commit == next {
                blame.commits.push(Commit {
                    id: String::from_utf8_lossy(word).into_owned(),
                    author: Vec::new(),
                    time: 0,
                    uncommitted: word.iter().all(|&byte| byte == b'0'),
                    previous: None,
                });
                last_names.push(none);
            }
            current = Some((commit, last_names[commit], orig));
            continue;
        }
        let Some((commit, _, orig)) = current else {
            continue;
        };
        if word == b"filename" {
            let name = name_of(&mut blame, rest);
            last_names[commit] = name;
            current = Some((commit, name, orig));
        } else {
            field(&mut blame.commits[commit], word, rest);
        }
    }
    blame
}

/// Reads the header line `word rest` of a commit into `commit`: its author, its time, or the
/// commit before it that held its lines. Another is left out.
fn field(commit: &mut Commit, word: &[u8], rest: &[u8]) {
    match word {
        b"author" => {
            let author: String = String::from_utf8_lossy(rest)
                .chars()
                .take(MAX_AUTHOR)
                .collect();
            commit.author = author.into_bytes();
        }
        b"author-time" => {
            let time = std::str::from_utf8(rest)
                .ok()
                .and_then(|t| t.trim().parse().ok());
            commit.time = time.unwrap_or(0);
        }
        b"previous" => {
            let previous = rest
                .iter()
                .position(|&byte| byte == b' ')
                .map(|at| (&rest[..at], &rest[at + 1..]))
                .filter(|(id, name)| is_id(id) && !name.is_empty() && name.len() <= MAX_NAME);
            commit.previous = previous
                .map(|(id, name)| (String::from_utf8_lossy(id).into_owned(), name.to_vec()));
        }
        _ => {}
    }
}

/// `git log`'s arguments for the history of the file git names `path` at `HEAD`: each commit
/// that changed it, newest first, with its name there, following its renames.
pub(crate) fn history_args(path: &[u8]) -> Vec<Vec<u8>> {
    let mut words: Vec<Vec<u8>> = [
        "log",
        "--follow",
        "-z",
        "--no-show-signature",
        "--no-color",
        "--format=%H",
        "--name-only",
    ]
    .map(|word| word.as_bytes().to_vec())
    .to_vec();
    words.push(format!("--max-count={MAX_HISTORY}").into_bytes());
    words.extend([b"HEAD".to_vec(), b"--".to_vec(), path.to_vec()]);
    words
}

/// Reads [`history_args`]' output: each commit's id and the file's name in it, newest first,
/// at most `keep`. A commit that names no file, as a merge, keeps the newer one's name, or
/// `path` for the newest.
pub(crate) fn parse_history(bytes: &[u8], path: &[u8], keep: usize) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    // Whether the last commit read has its name yet.
    let mut named = true;
    for token in bytes.split(|&byte| byte == 0) {
        let token = trim_breaks(token);
        if token.is_empty() {
            continue;
        }
        // An id, then perhaps its name after line breaks, or the name of the id before.
        let (head, name) = match token.iter().position(|&byte| byte == b'\n') {
            Some(at) => (&token[..at], Some(trim_breaks(&token[at + 1..]))),
            None => (token, None),
        };
        if is_id(head) {
            if out.len() == keep {
                break;
            }
            let carried = out
                .last()
                .map_or_else(|| path.to_vec(), |(_, name)| name.clone());
            out.push((String::from_utf8_lossy(head).into_owned(), carried));
            named = false;
            if let Some(name) = name.filter(|name| !name.is_empty()) {
                set_name(&mut out, name);
                named = true;
            }
        } else if !named {
            set_name(&mut out, token);
            named = true;
        }
    }
    out
}

/// `bytes` without the line breaks before it.
fn trim_breaks(mut bytes: &[u8]) -> &[u8] {
    while let Some(rest) = bytes.strip_prefix(b"\n") {
        bytes = rest;
    }
    bytes
}

/// Names the last commit read `name`, kept to [`MAX_NAME`] bytes.
fn set_name(out: &mut [(String, Vec<u8>)], name: &[u8]) {
    if let Some((_, last)) = out.last_mut() {
        *last = name[..name.len().min(MAX_NAME)].to_vec();
    }
}

/// `git cat-file`'s arguments for the file git names `name` in the commit `id`, whole hex.
pub(crate) fn blob_args(id: &str, name: &[u8]) -> Vec<Vec<u8>> {
    let mut object = format!("{id}:").into_bytes();
    object.extend_from_slice(name);
    vec![b"cat-file".to_vec(), b"blob".to_vec(), object]
}

/// Whether `word` is a commit's id: 40 or 64 hex digits.
fn is_id(word: &[u8]) -> bool {
    matches!(word.len(), 40 | 64) && word.iter().all(u8::is_ascii_hexdigit)
}

/// The line in the commit, if `rest`, after an id, is a line's header: its line in the commit,
/// in the file, and for a group's first line the group's length, all numbers.
fn header(rest: &[u8]) -> Option<u32> {
    let mut first = None;
    let mut count = 0;
    for number in rest.split(|&byte| byte == b' ') {
        if number.is_empty() || !number.iter().all(u8::is_ascii_digit) {
            return None;
        }
        if first.is_none() {
            first = Some(
                std::str::from_utf8(number)
                    .ok()?
                    .parse()
                    .unwrap_or(u32::MAX),
            );
        }
        count += 1;
    }
    first.filter(|_| matches!(count, 2 | 3))
}

#[cfg(test)]
mod tests;
