//! `*pulls: SPACE*`'s text (ADR 0243, as amended): a space's pull requests by their state, the
//! open ones, then the merged ones that have not landed, then the rest, newest first, one line
//! each with its title early; under a header that counts them and says when they were read, and
//! a line for each repository whose last read gave nothing; its faces; and the pull request
//! each line names. How old a judgment that a merged one has not landed is stands in its
//! group's heading (ADR 0275).
//!
//! Must not depend on: `app`, the clock or the record's file; the caller gives what it knows,
//! now and the local offset too, so that the text is a plain function of them.
//!
//! - Every word from GitHub or a session (a title, a branch, a name) is escaped as
//!   [`printable`](crate::git::printable) does, and cut.
//! - No face is the only sign of anything (ADR 0326): a check has its mark, and a state its
//!   word or its group's heading.

use std::ops::Range;
use std::path::{Path, PathBuf};

use oso_core::date::Date;
use oso_core::minibuffer::cells_of;
use oso_core::project::same_place;
use oso_core::syntax::Highlight;

use super::{PullState, SpacePull, shown_order};
use crate::git::printable;
use crate::sessions::list::cut;
use crate::vcs::pr::status::PullChecks;
use crate::vcs::pr::{Counts, Review};

/// The most characters a repository's, a branch's or a session's name shows.
const MAX_COLUMN: usize = 30;
/// The most characters the branch a pull request was merged into shows.
const MAX_BASE: usize = 20;
/// The most characters of a title looked at, and the most cells its column takes: what comes
/// after it is the first to leave a narrow window.
const MAX_SHOWN_TITLE: usize = 120;
const TITLE_CELLS: usize = 56;

/// The faces, by their roles (ADR 0326): what failed, what waits for the person, and what runs or
/// went well; the number an open or not landed one is named by; and what is said quietly.
const FAILED: Highlight = Highlight::SessionFailed;
const WAITS: Highlight = Highlight::SessionAlert;
const WELL: Highlight = Highlight::SessionWorking;
const NAME: Highlight = Highlight::SessionRepository;
const QUIET: Highlight = Highlight::SessionQuiet;
const HEADING: Highlight = Highlight::SessionStrong;

/// One space's part of the list.
#[derive(Debug)]
pub struct Section<'a> {
    /// The space's name, as `*Spaces*` shows it.
    pub name: &'a str,
    pub pulls: Vec<&'a SpacePull>,
    /// The space's repositories, by their names in it and their roots: with two or more, a line
    /// names its own.
    pub repositories: Vec<(String, PathBuf)>,
    /// When one of them last gave its pull requests, in ms since 1970, if one did.
    pub read: Option<u64>,
    /// Those whose last read gave nothing, by their roots, and why.
    pub unread: Vec<(&'a Path, &'a str)>,
    /// Whether a read is under way.
    pub reading: bool,
    /// Whether each of them gave its pull requests, and how many are open from a branch of those
    /// that did, whosever they are; and whether one gave as many as it was asked for, so that
    /// there may be more.
    pub whole: bool,
    pub open: usize,
    pub full: bool,
    /// Whether `+` adds one here: in one space's own list.
    pub adds: bool,
    /// What `+` last added none for, until the next `+`, `g` or opening of the list.
    pub not_added: Option<&'a NotAdded>,
}

/// What a failed add says after what was typed.
const NOT_ADDED: &str = " not added:";

/// An add by hand that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotAdded {
    /// What the person typed.
    pub typed: String,
    /// Why, and then what can be typed instead.
    pub why: Vec<String>,
}

impl NotAdded {
    /// Its sentences, the first naming what was typed.
    fn sentences(&self) -> Vec<String> {
        let typed = printable(&self.typed, MAX_COLUMN);
        (self.why.iter().enumerate())
            .map(|(at, why)| match at {
                0 => format!("{typed}{NOT_ADDED} {why}"),
                _ => why.clone(),
            })
            .collect()
    }

    /// As the echo area says it, on one line.
    pub fn said(&self) -> String {
        self.sentences().join(". ")
    }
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

/// The list's text, its faces in order, and the pull request of each line that names one, by
/// line.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Laid {
    pub text: String,
    pub faces: Vec<(Range<usize>, Highlight)>,
    pub targets: Vec<(usize, Target)>,
    lines: usize,
}

impl Laid {
    /// The pull request on `line`, if it names one.
    pub fn at(&self, line: usize) -> Option<&Target> {
        (self.targets.iter())
            .find(|(at, _)| *at == line)
            .map(|(_, target)| target)
    }

    /// Adds `text`, a part of one line, in `face`.
    fn part(&mut self, text: &str, face: Option<Highlight>) {
        let start = self.text.len();
        self.text.push_str(text);
        if let Some(face) = face.filter(|_| !text.is_empty()) {
            self.faces.push((start..self.text.len(), face));
        }
    }

    fn end_line(&mut self) {
        self.text.push('\n');
        self.lines += 1;
    }
}

/// What the list shows of the world besides the record.
pub struct Seen<'a> {
    /// Now, in ms since 1970.
    pub now: u64,
    /// The local offset from UTC, in seconds.
    pub offset: i32,
    /// An open pull request's review and checks, as the tree last read them.
    pub(crate) checks: &'a dyn Fn(&SpacePull) -> Option<PullChecks>,
    /// Whether a pull request's worktree is gone.
    pub gone: &'a dyn Fn(&SpacePull) -> bool,
}

/// Where a pull request is listed, in this order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Open,
    NotLanded,
    Done,
}

impl Group {
    fn of(pull: &SpacePull) -> Self {
        if pull.state.is_open() {
            Self::Open
        } else if pull.short_of_landing() {
            Self::NotLanded
        } else {
            Self::Done
        }
    }
}

/// The text of `sections`, one after another, each under its header.
pub fn lay_out(sections: &[Section<'_>], seen: &Seen<'_>) -> Laid {
    let mut laid = Laid::default();
    for (n, section) in sections.iter().enumerate() {
        if n > 0 {
            laid.end_line();
        }
        lay_out_section(&mut laid, section, seen);
    }
    laid
}

fn lay_out_section(laid: &mut Laid, section: &Section<'_>, seen: &Seen<'_>) {
    let mut pulls = section.pulls.clone();
    pulls.sort_by_key(|pull| shown_order(pull));
    let group = |wanted: Group| -> Vec<&SpacePull> {
        (pulls.iter().copied())
            .filter(|pull| Group::of(pull) == wanted)
            .collect()
    };
    let groups = [Group::Open, Group::NotLanded, Group::Done].map(|g| (g, group(g)));
    header(laid, section, &groups, seen);
    if pulls.is_empty() {
        laid.end_line();
        for line in why_none(section) {
            laid.part(&format!("  {line}"), None);
            laid.end_line();
        }
        return;
    }
    // The columns line up over the groups.
    let rows = groups.map(|(group, pulls)| {
        let rows: Vec<Row<'_>> = (pulls.into_iter())
            .map(|pull| row(pull, section, seen))
            .collect();
        (group, rows)
    });
    let widths: [usize; COLUMNS] = std::array::from_fn(|c| {
        let all = rows.iter().flat_map(|(_, rows)| rows);
        all.map(|row| cells_of(&row.columns[c].0))
            .max()
            .unwrap_or(0)
    });
    for (group, rows) in &rows {
        if rows.is_empty() {
            continue;
        }
        laid.end_line();
        heading(laid, *group, rows, seen);
        for row in rows {
            laid.targets.push((laid.lines, target(row.pull)));
            write_row(laid, &row.columns, &widths);
        }
    }
}

/// Why a space's list is empty: not read yet; or what was read holds none of the space's, with
/// how many others are open there, which `+` adds (ADR 0243, as amended).
fn why_none(section: &Section<'_>) -> Vec<String> {
    if section.read.is_none() {
        return vec!["No pull request known yet".to_owned()];
    }
    let there = match (section.whole, section.repositories.len()) {
        (true, 0 | 1) => "its repository",
        (true, _) => "its repositories",
        (false, _) => "the repositories read",
    };
    let (open, one) = match (section.open, section.full) {
        (0, false) => (format!("None is open from a branch of {there}"), None),
        (1, false) => (format!("1 is open in {there}"), Some("it")),
        (open, false) => (format!("{open} are open in {there}"), Some("one")),
        // `gh` lists the newest only.
        (open, true) => (format!("{open} or more are open in {there}"), Some("one")),
    };
    let adds = one.filter(|_| section.adds);
    let adds = adds.map_or_else(String::new, |one| format!(": + adds {one} by number"));
    vec![
        "No pull request of this space's worktrees".to_owned(),
        format!("{open}{adds}"),
    ]
}

/// One line's pull request, and its columns with their faces.
struct Row<'a> {
    pull: &'a SpacePull,
    columns: [(String, Option<Highlight>); COLUMNS],
}

/// Its number, its checks, its title, its state, who worked there and its branch.
const COLUMNS: usize = 6;

/// Writes a line of `columns`, each as wide as `widths` says, two blanks between them; a column
/// empty on every line takes no room, and a line ends with what it last says.
fn write_row(
    laid: &mut Laid,
    columns: &[(String, Option<Highlight>); COLUMNS],
    widths: &[usize; COLUMNS],
) {
    let mut gap = 2;
    for ((text, face), width) in columns.iter().zip(widths) {
        if !text.is_empty() {
            laid.part(&" ".repeat(gap), None);
            laid.part(text, *face);
            gap = 0;
        }
        if *width > 0 {
            gap += width - cells_of(text) + 2;
        }
    }
    laid.end_line();
}

/// What a line, or a row of `*Spaces*`, names of `pull`.
pub fn target(pull: &SpacePull) -> Target {
    Target {
        repo: pull.repo.clone(),
        number: pull.number,
        root: pull.root.clone(),
    }
}

/// A section's header: the space, how many pull requests of it are where, and when they were
/// read; then a line for each repository whose last read gave nothing.
fn header(
    laid: &mut Laid,
    section: &Section<'_>,
    groups: &[(Group, Vec<&SpacePull>); 3],
    seen: &Seen<'_>,
) {
    laid.part(&printable(section.name, 80), Some(HEADING));
    let counts: Vec<String> = (groups.iter())
        .filter(|(_, pulls)| !pulls.is_empty())
        .map(|(group, pulls)| match group {
            Group::Open => format!("{} open", pulls.len()),
            Group::NotLanded => format!("{} merged but not landed", pulls.len()),
            Group::Done => format!("{} done", pulls.len()),
        })
        .collect();
    if !counts.is_empty() {
        laid.part(&format!("   {}", counts.join(", ")), None);
    }
    let read = match section.read {
        Some(read) if seen.now.saturating_sub(read) < 86_400_000 => {
            Some(format!("read {}", clock(read / 1000, seen.offset)))
        }
        Some(read) => Some(format!("read {}", stamp(read / 1000, seen.offset))),
        None if section.unread.is_empty() => Some("not read yet".to_owned()),
        // The lines below say why it was not.
        None => None,
    };
    let reading = section.reading.then(|| "reading\u{2026}".to_owned());
    let read: Vec<String> = read.into_iter().chain(reading).collect();
    if !read.is_empty() {
        laid.part(&format!("   {}", read.join(", ")), Some(QUIET));
    }
    laid.end_line();
    for (root, why) in &section.unread {
        let said = match named(section, root) {
            Some(name) => format!("\u{2717} {name} not read: "),
            None => "\u{2717} Not read: ".to_owned(),
        };
        laid.part(&said, Some(FAILED));
        laid.part(&printable(why, 120), None);
        laid.end_line();
    }
    for (at, said) in (section.not_added.iter().flat_map(|add| add.sentences())).enumerate() {
        for (line, words) in wrapped(&printable(&said, 1000), WRAPPED).iter().enumerate() {
            let mark = if (at, line) == (0, 0) {
                "\u{2717} "
            } else {
                "  "
            };
            laid.part(mark, Some(FAILED));
            // What was typed in the failure's face, as a repository not read is.
            let typed = (at == 0).then(|| words.find(NOT_ADDED)).flatten();
            let (typed, why) = words.split_at(typed.map_or(0, |at| at + NOT_ADDED.len()));
            laid.part(typed, Some(FAILED));
            laid.part(why, None);
            laid.end_line();
        }
    }
}

/// The cells a failed add's lines take at most, its mark left out, so that a narrow window shows
/// the whole of it: the list is not wrapped.
const WRAPPED: usize = 56;

/// `text` broken at its blanks into lines of at most `cells`, a longer word alone on its line.
fn wrapped(text: &str, cells: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(' ') {
        match lines.last_mut() {
            Some(line) if cells_of(line) + 1 + cells_of(word) <= cells => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// The name of the repository at `root`, escaped, where the space has more than one.
fn named(section: &Section<'_>, root: &Path) -> Option<String> {
    let repositories = &section.repositories;
    let of = |(_, at): &&(String, PathBuf)| same_place(at, root);
    (repositories.len() > 1)
        .then(|| repositories.iter().find(of))
        .flatten()
        .map(|(name, _)| printable(name, MAX_COLUMN))
}

/// A group's heading; the not landed ones' says how old the oldest judgment of them is.
fn heading(laid: &mut Laid, group: Group, rows: &[Row<'_>], seen: &Seen<'_>) {
    let words = match group {
        Group::Open => "Open",
        Group::NotLanded => "Merged, not landed",
        // One is merged and not judged yet, or cannot be.
        Group::Done if rows.iter().any(|row| row.pull.word() == "merged") => {
            "Merged, landed or closed"
        }
        Group::Done => "Landed or closed",
    };
    laid.part(words, Some(HEADING));
    let judged = rows.iter().filter_map(|row| row.pull.judged).min();
    if let Some(judged) = judged.filter(|_| group == Group::NotLanded) {
        let ago = ago(seen.now.saturating_sub(judged));
        laid.part(&format!("   checked {ago} ago"), Some(QUIET));
    }
    laid.end_line();
}

/// A line's columns.
fn row<'a>(pull: &'a SpacePull, section: &Section<'_>, seen: &Seen<'_>) -> Row<'a> {
    let done = Group::of(pull) == Group::Done;
    let number = match named(section, &pull.root) {
        Some(name) => format!("{name} #{}", pull.number),
        None => format!("#{}", pull.number),
    };
    let read = (seen.checks)(pull).filter(|_| pull.state.is_open());
    let title = cut(&printable(&pull.title, MAX_SHOWN_TITLE), TITLE_CELLS);
    Row {
        pull,
        columns: [
            (number, Some(if done { QUIET } else { NAME })),
            read.map_or_else(Default::default, |read| worst(read.counts)),
            (title, done.then_some(QUIET)),
            state(pull, read, seen),
            (who(pull, seen), Some(QUIET)),
            (printable(&pull.branch, MAX_COLUMN), Some(QUIET)),
        ],
    }
}

/// The checks by the worst of them: how many failed, else still run, else passed; nothing where
/// there are none.
fn worst(counts: Counts) -> (String, Option<Highlight>) {
    if counts.fail > 0 {
        (format!("\u{2717} {}", counts.fail), Some(FAILED))
    } else if counts.pending > 0 {
        (format!("\u{25cf} {}", counts.pending), Some(WELL))
    } else if counts.pass > 0 {
        (format!("\u{2713} {}", counts.pass), Some(WELL))
    } else {
        (String::new(), None)
    }
}

/// What a line says of its state besides its group's heading: an open one's review, or that it
/// is a draft; what a merged one is in; or how and when the rest ended.
fn state(
    pull: &SpacePull,
    read: Option<PullChecks>,
    seen: &Seen<'_>,
) -> (String, Option<Highlight>) {
    if pull.state.is_open() {
        let draft = read.map_or(pull.state == PullState::Draft, |read| read.draft);
        let review = read.and_then(|read| read.review);
        let (words, face) = match review {
            Some(review @ Review::Approved) => (review.words(), WELL),
            Some(review @ Review::ChangesRequested) => (review.words(), FAILED),
            Some(review @ Review::Required) if !draft => (review.words(), QUIET),
            Some(Review::Required) | None => ("", QUIET),
        };
        return match (draft, words) {
            (true, "") => ("draft".to_owned(), Some(QUIET)),
            (true, words) => (format!("draft, {words}"), Some(face)),
            (false, words) => (words.to_owned(), Some(face)),
        };
    }
    if let Some(base) = (pull.base.as_deref()).filter(|_| pull.short_of_landing()) {
        return (format!("in {}", printable(base, MAX_BASE)), Some(WAITS));
    }
    let when = pull.ended.map(|ended| stamp(ended, seen.offset));
    let words = [Some(pull.word().to_owned()), when];
    let said: Vec<String> = words.into_iter().flatten().collect();
    (said.join(" "), Some(QUIET))
}

/// Who worked on `pull`: its session, else its worktree's directory, `(gone)` once that is; or
/// that the person added it.
fn who(pull: &SpacePull, seen: &Seen<'_>) -> String {
    let who = match pull.sessions.first() {
        Some((_, name)) => printable(name, MAX_COLUMN),
        None if pull.by_hand => "added by hand".to_owned(),
        None => printable(&directory(&pull.worktree), MAX_COLUMN),
    };
    if (seen.gone)(pull) && !pull.by_hand {
        format!("{who} (gone)")
    } else {
        who
    }
}

/// `ms` gone by, as `5 min`, `3 h` or `2 d`.
fn ago(ms: u64) -> String {
    match ms / 60_000 {
        minutes @ 0..120 => format!("{minutes} min"),
        minutes @ 120..2880 => format!("{} h", minutes / 60),
        minutes => format!("{} d", minutes / 1440),
    }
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
