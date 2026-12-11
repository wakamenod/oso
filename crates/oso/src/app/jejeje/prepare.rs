//! `jejeje-prepare`'s jobs on jejeje's thread (ADR 0191): `je contests` for the contest
//! prompt, and `je prepare` with the contest picked or the text typed.
//!
//! Must not depend on: the editor or the UI thread; a job is what the UI read of the buffer
//! and the configuration, and what it finds goes back as a [`Done`].
//!
//! - `je contests` runs from the home directory, as J1's runs do: it reads nothing of a
//!   project. Its output is cleaned as `*jejeje*` cleans a run's ([`Lines`]), capped at
//!   [`MAX_CONTESTS_SHOWN`] rather than a run's 1 MiB, and read as `<id> — <name> (<url>)`
//!   lines; any other line is left out.
//! - A contest goes to `je prepare` by its address if that is a judge's `https` page, else by
//!   its id; typed text only as one line of printable characters. Either comes after `--`, so
//!   that it is never read as an option.
//! - `je prepare` runs in the buffer's directory, where it makes the contest's, as jejeje.el
//!   runs it. Its output is kept, within [`MAX_FAILURE_SHOWN`], only to show a failure.
//! - The rows of the contest prompt are made here, `NAME  [ID]` as jejeje.el shows them, the
//!   name cut at [`MAX_NAME`] characters, so that the UI thread only hands them on.
//! - Each run is in a session of its own and ends with its whole group past its limit or at
//!   oso's exit ([`super::stream`]).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use oso_core::complete::Candidate;

use super::results::{Chunk, Lines};
use super::stream::collect;
use super::testing::{Stop, detail, said_of};
use super::{Done, je, meta};
use crate::git::printable;

/// How long `je contests` may take.
pub(super) const CONTESTS_LIMIT: Duration = Duration::from_secs(30);
/// How long `je prepare` may take: it fetches each task's samples in turn.
pub(super) const PREPARE_LIMIT: Duration = Duration::from_secs(120);
/// The most contests listed, as `--limit` asks `je` and as the prompt takes.
pub(super) const MAX_CONTESTS: usize = 20_000;
/// The most bytes of `je contests`' output kept, shown bytes as [`Lines`] counts them: room for
/// [`MAX_CONTESTS`] lines of about 210 bytes, where AtCoder's are about 118 on average.
pub(super) const MAX_CONTESTS_SHOWN: usize = 4 * 1024 * 1024;
/// The most characters of typed text given to `je prepare`.
pub(super) const MAX_QUERY: usize = 2048;
/// The most bytes of a failed `je prepare`'s output shown, so that the float takes it at once.
pub(super) const MAX_FAILURE_SHOWN: usize = 64 * 1024;
/// The most characters of a query said in the echo area.
const MAX_SAID: usize = 200;
/// The most characters of a contest's name in its row: what completion matches each key over.
pub(super) const MAX_NAME: usize = 100;

/// A contest `je contests` listed, cleaned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Contest {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) url: String,
}

impl Contest {
    /// What `je prepare` is given for it: its address if that is a judge's `https` page, else
    /// its id.
    pub(super) fn query(&self) -> &str {
        if meta::judge_page(&self.url) {
            &self.url
        } else {
            &self.id
        }
    }
}

/// The contests a fetch listed, as the contest prompt completes over them: built on the
/// thread, so that the UI only hands the rows on.
#[derive(Clone, Debug)]
pub(crate) struct Listed {
    /// `NAME  [ID]`, as jejeje.el shows a contest, so that a word of either picks it.
    pub(super) rows: Arc<[Candidate]>,
    /// Each row's text, and what `je prepare` is given for it.
    pub(super) queries: Vec<(String, String)>,
}

impl Listed {
    /// The rows and queries of `contests`.
    pub(super) fn of(contests: &[Contest]) -> Self {
        let queries: Vec<(String, String)> = (contests.iter())
            .map(|contest| (row(contest), contest.query().to_owned()))
            .collect();
        let rows = (queries.iter())
            .map(|(row, _)| Candidate::new(row.as_str(), "", ""))
            .collect();
        Self { rows, queries }
    }

    /// What `je prepare` is given for the row `text`, if it is one of them.
    pub(super) fn query(&self, text: &str) -> Option<&str> {
        (self.queries.iter())
            .find(|(row, _)| row == text)
            .map(|(_, query)| query.as_str())
    }
}

/// `contest`'s row: its name, at most [`MAX_NAME`] characters, and its id in brackets.
fn row(contest: &Contest) -> String {
    let mut name: String = contest.name.chars().take(MAX_NAME).collect();
    if name.len() < contest.name.len() {
        name.push('…');
    }
    format!("{name}  [{}]", contest.id)
}

/// The contests `text`, `je contests`' output as [`Lines`] cleaned it, lists: its
/// `<id> — <name> (<url>)` lines, each id once, at most [`MAX_CONTESTS`].
pub(super) fn parse_contests(text: &str) -> Vec<Contest> {
    let mut seen = HashSet::new();
    (text.lines())
        .filter_map(contest)
        .filter(|contest| seen.insert(contest.id.clone()))
        .take(MAX_CONTESTS)
        .collect()
}

/// The contest `line` names: an id of ASCII letters, digits, `_`, `-` and `.` with no `..`, ` — `, a name, and an `http(s)` address in
/// brackets at its end; the last such bracket, as a name may hold brackets of its own.
fn contest(line: &str) -> Option<Contest> {
    let line = line.trim_end();
    let (id, rest) = line.split_once(" \u{2014} ")?;
    // As the four judges' ids are; `je prepare` may make a directory of one.
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.');
    if id.is_empty() || !id.chars().all(plain) || id.contains("..") {
        return None;
    }
    let rest = rest.strip_suffix(')')?;
    let at = rest.rfind(" (http")?;
    let (name, url) = (rest[..at].trim(), &rest[at + 2..]);
    let scheme = url.starts_with("https://") || url.starts_with("http://");
    if name.is_empty() || !scheme || url.contains([')', ' ']) {
        return None;
    }
    Some(Contest {
        id: id.to_owned(),
        name: name.to_owned(),
        url: url.to_owned(),
    })
}

/// What typed `text` gives `je prepare`: trimmed, one line of printable characters, at most
/// [`MAX_QUERY`]; else why not.
pub(super) fn typed_query(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Nothing to prepare was named".to_owned());
    }
    if text.chars().count() > MAX_QUERY {
        return Err(format!(
            "That is longer than the {MAX_QUERY} characters je prepare is given"
        ));
    }
    if printable(text, usize::MAX) != text || text.contains(['\t', '\n']) {
        return Err(format!(
            "That holds a character oso does not give je: {}",
            printable(text, MAX_SAID)
        ));
    }
    Ok(text.to_owned())
}

/// `je contests`, as the UI read it.
#[derive(Debug)]
pub(super) struct ContestsJob {
    /// The number of the fetch, which the UI drops the answer of once a newer one was asked.
    pub(super) number: u64,
    /// `[jejeje] je`.
    pub(super) configured: Option<PathBuf>,
    /// The buffer's project, left out of `PATH`.
    pub(super) project: Option<PathBuf>,
    /// One of the four judges.
    pub(super) judge: &'static str,
    pub(super) limit: Duration,
    pub(super) stop: Arc<Stop>,
}

/// `je prepare`, as the UI read it.
#[derive(Debug)]
pub(super) struct PrepareJob {
    pub(super) configured: Option<PathBuf>,
    pub(super) project: Option<PathBuf>,
    /// The buffer's directory, where the contest's is made.
    pub(super) directory: PathBuf,
    /// The contest's address or id, or the text typed, checked.
    pub(super) query: String,
    pub(super) limit: Duration,
    pub(super) stop: Arc<Stop>,
}

/// Runs `job`, giving the contests it listed, or why none, to `send`.
pub(super) fn contests(job: &ContestsJob, send: &mut dyn FnMut(Done)) {
    let listed = run_contests(job).map(|contests| Listed::of(&contests));
    job.stop.finish();
    send(Done::Contests {
        number: job.number,
        listed,
    });
}

fn run_contests(job: &ContestsJob) -> Result<Vec<Contest>, String> {
    let project = job.project.as_deref();
    let je = je::find(job.configured.as_deref(), project)?;
    let home = oso_platform::privacy::home().filter(|home| home.is_absolute());
    let limit = MAX_CONTESTS.to_string();
    let args = ["contests", "--limit", &limit, job.judge].map(Into::into);
    // A fetch stopped while it waited for its turn starts nothing.
    if job.stop.asked().load(std::sync::atomic::Ordering::Relaxed) {
        return Err("je contests was stopped".to_owned());
    }
    let child = je::start(&je, &args, home.as_deref(), project, true)
        .map_err(|e| format!("cannot run je: {e}"))?;
    let mut lines = Lines::new(MAX_CONTESTS_SHOWN);
    let (ended, whole) = collect(child, job.limit, job.stop.asked(), &mut lines);
    said_of("je contests", &ended, job.limit, None).map_err(|failed| failed.said)?;
    let contests = parse_contests(&whole.text);
    if contests.is_empty() {
        return Err(format!("je contests listed no contest of {}", job.judge));
    }
    Ok(contests)
}

/// Runs `job`, giving how it ended to `send`.
pub(super) fn prepare(job: &PrepareJob, send: &mut dyn FnMut(Done)) {
    let prepared = run_prepare(job);
    job.stop.finish();
    send(match prepared {
        Ok(said) => Done::Prepared { said, failed: None },
        Err((said, shown)) => Done::Prepared {
            said,
            failed: Some(shown),
        },
    });
}

/// `je prepare`'s run: what the echo area says once it is done, else that and what to show.
fn run_prepare(job: &PrepareJob) -> Result<String, (String, Chunk)> {
    let project = job.project.as_deref();
    let only_said = |said: String| (said, Chunk::default());
    let je = je::find(job.configured.as_deref(), project).map_err(only_said)?;
    let args = ["prepare", "--", job.query.as_str()].map(Into::into);
    if job.stop.asked().load(std::sync::atomic::Ordering::Relaxed) {
        return Err(only_said("je prepare was stopped".to_owned()));
    }
    // Not logged: the query may be what the person typed.
    let child = je::start(&je, &args, Some(&job.directory), project, false)
        .map_err(|e| only_said(format!("cannot run je: {e}")))?;
    let mut lines = Lines::new(MAX_FAILURE_SHOWN);
    let (ended, mut shown) = collect(child, job.limit, job.stop.asked(), &mut lines);
    match said_of("je prepare", &ended, job.limit, None) {
        Ok(_) => Ok(format!(
            "Prepared {} in {}",
            printable(&job.query, MAX_SAID),
            printable(&job.directory.to_string_lossy(), MAX_SAID * 4)
        )),
        Err(failed) => {
            shown.extend(detail(&format!("[{}]", failed.line)));
            Err((failed.said, shown))
        }
    }
}

#[cfg(test)]
#[path = "prepare_tests.rs"]
mod tests;
