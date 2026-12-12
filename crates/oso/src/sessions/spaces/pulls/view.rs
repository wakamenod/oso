//! `*pulls: SPACE*`'s text (ADR 0243): a space's pull requests, open ones first, then the
//! others, newest first, one line each, under a header that says when they were read and why
//! the last read gave nothing; and the pull request each line names. A merged one says whether
//! it landed, and how old a judgment that it has not is (ADR 0275).
//!
//! Must not depend on: `app`, the clock or the record's file; the caller gives what it knows,
//! now and the local offset too, so that the text is a plain function of them.
//!
//! Every word from GitHub or a session (a title, a branch, a name) is escaped as
//! [`printable`](crate::git::printable) does, and cut.

use std::path::{Path, PathBuf};

use oso_core::date::Date;
use oso_core::minibuffer::cells_of;

use super::{SpacePull, shown_order, state_words};
use crate::git::printable;

/// The most characters a branch or a session's column shows.
const MAX_COLUMN: usize = 30;
/// The most characters a state's column shows: a merged one's base and the judgment's age too.
const MAX_STATE: usize = 100;
/// The most characters a title shows; the window cuts it further, as the buffer does not wrap.
const MAX_SHOWN_TITLE: usize = 120;

/// One space's part of the list.
#[derive(Debug)]
pub struct Section<'a> {
    /// The space's name, as `*Spaces*` shows it.
    pub name: &'a str,
    pub pulls: Vec<&'a SpacePull>,
    /// When its repositories' pull requests were last read, in ms since 1970, if they were.
    pub read: Option<u64>,
    /// Why the last read of one of its repositories gave nothing, if it did.
    pub why: Option<String>,
    /// Whether a read is under way.
    pub reading: bool,
}

/// The pull request a line names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub repo: String,
    pub number: u64,
    /// Its repository's root, whose trusted project `*pr: #N*` runs `gh` in.
    pub root: PathBuf,
}

impl Target {
    /// Its address, oso's own, built from its repository and number, never one `gh` gave.
    pub fn address(&self) -> String {
        format!("https://{}/pull/{}", self.repo, self.number)
    }
}

/// The list's text, and the pull request of each line that names one, by line.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Laid {
    pub text: String,
    pub targets: Vec<(usize, Target)>,
}

impl Laid {
    /// The pull request on `line`, if it names one.
    pub fn at(&self, line: usize) -> Option<&Target> {
        (self.targets.iter())
            .find(|(at, _)| *at == line)
            .map(|(_, target)| target)
    }
}

/// What the list shows of the world besides the record.
pub struct Seen<'a> {
    /// Now, in ms since 1970.
    pub now: u64,
    /// The local offset from UTC, in seconds.
    pub offset: i32,
    /// An open pull request's line as the tree last read it, its checks and review in it.
    pub open_line: &'a dyn Fn(&SpacePull) -> Option<String>,
    /// Whether a pull request's worktree is gone.
    pub gone: &'a dyn Fn(&SpacePull) -> bool,
}

/// The text of `sections`, one after another, each under its header.
pub fn lay_out(sections: &[Section<'_>], seen: &Seen<'_>) -> Laid {
    let mut laid = Laid::default();
    let mut line = 0;
    for (n, section) in sections.iter().enumerate() {
        if n > 0 {
            laid.text.push('\n');
            line += 1;
        }
        laid.text.push_str(&header(section, seen));
        laid.text.push_str("\n\n");
        line += 2;
        let mut pulls = section.pulls.clone();
        pulls.sort_by_key(|pull| shown_order(pull));
        if pulls.is_empty() {
            laid.text.push_str("  No pull request known yet\n");
            line += 1;
            continue;
        }
        let rows: Vec<[String; 5]> = pulls.iter().map(|pull| columns(pull, seen)).collect();
        let widths: Vec<usize> = (0..4)
            .map(|c| rows.iter().map(|row| cells_of(&row[c])).max().unwrap_or(0))
            .collect();
        for (pull, row) in pulls.iter().zip(&rows) {
            laid.text.push_str("  ");
            for (c, width) in widths.iter().enumerate() {
                laid.text.push_str(&row[c]);
                let pad = width - cells_of(&row[c]) + 2;
                laid.text.extend(std::iter::repeat_n(' ', pad));
            }
            laid.text.push_str(&row[4]);
            laid.text.push('\n');
            laid.targets.push((line, target(pull)));
            line += 1;
        }
    }
    laid
}

/// What a line, or a row of `*Spaces*`, names of `pull`.
pub fn target(pull: &SpacePull) -> Target {
    Target {
        repo: pull.repo.clone(),
        number: pull.number,
        root: pull.root.clone(),
    }
}

/// A section's header: the space, when its pull requests were read, and why not.
fn header(section: &Section<'_>, seen: &Seen<'_>) -> String {
    let name = printable(section.name, 80);
    let mut header = format!("Pull requests of {name}");
    match section.read {
        Some(read) => {
            let ago = seen.now.saturating_sub(read) / 60_000;
            let clock = clock(read / 1000, seen.offset);
            header.push_str(&format!(", read {clock} ({ago} min ago)"));
        }
        None => header.push_str(", not read yet"),
    }
    if section.reading {
        header.push_str("; reading\u{2026}");
    }
    if let Some(why) = &section.why {
        header.push_str(&format!(
            "; the last read gave nothing: {}",
            printable(why, 120)
        ));
    }
    header
}

/// A line's columns: number, state, branch, who worked there, title.
fn columns(pull: &SpacePull, seen: &Seen<'_>) -> [String; 5] {
    let state = if pull.state.is_open() {
        let prefix = format!("PR #{} ", pull.number);
        (seen.open_line)(pull)
            .and_then(|line| line.strip_prefix(&prefix).map(str::to_owned))
            .unwrap_or_else(|| pull.state.word().to_owned())
    } else {
        let mut state = state_words(pull);
        if let Some(ended) = pull.ended {
            state.push(' ');
            state.push_str(&stamp(ended, seen.offset));
        }
        // How old the judgment is that it has not landed (ADR 0275).
        if let Some(judged) = pull.judged.filter(|_| pull.short_of_landing()) {
            let ago = seen.now.saturating_sub(judged) / 60_000;
            state.push_str(&format!(", checked {ago} min ago"));
        }
        state
    };
    let who = match pull.sessions.first() {
        Some((_, name)) => printable(name, MAX_COLUMN),
        None if pull.by_hand => "added by hand".to_owned(),
        None => printable(&directory(&pull.worktree), MAX_COLUMN),
    };
    let who = if (seen.gone)(pull) && !pull.by_hand {
        format!("{who} (gone)")
    } else {
        who
    };
    [
        format!("#{}", pull.number),
        printable(&state, MAX_STATE),
        printable(&pull.branch, MAX_COLUMN),
        who,
        printable(&pull.title, MAX_SHOWN_TITLE),
    ]
}

/// The last part of `path`, or all of it.
fn directory(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// `seconds` since 1970 as the local `HH:MM`.
fn clock(seconds: u64, offset: i32) -> String {
    let local = local_seconds(seconds, offset);
    let in_day = local.rem_euclid(86_400);
    format!("{:02}:{:02}", in_day / 3600, in_day % 3600 / 60)
}

/// `seconds` since 1970 as the local `MM-DD HH:MM`.
fn stamp(seconds: u64, offset: i32) -> String {
    let date = Date::from_days(local_seconds(seconds, offset).div_euclid(86_400));
    format!(
        "{:02}-{:02} {}",
        date.month(),
        date.day(),
        clock(seconds, offset)
    )
}

fn local_seconds(seconds: u64, offset: i32) -> i64 {
    i64::try_from(seconds)
        .unwrap_or(i64::MAX)
        .saturating_add(i64::from(offset))
}

#[cfg(test)]
mod tests;
