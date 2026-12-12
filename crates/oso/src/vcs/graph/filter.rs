//! A graph's filters (ADR 0127, step 4c): what the person typed for each, checked; the
//! arguments `git log` is given for them; the badges its heading shows; and what a row's subject
//! and author show as matched.
//!
//! Must not depend on: `app`, `dispatch`, git or the file system; these are pure functions.
//!
//! - Each value is joined to its option (`--grep=X`, `-SX`), so that no value reads as one, and
//!   holds no control or bidirectional formatting character and at most [`MAX_VALUE`]
//!   characters: checked when it is set, and again before git sees it.
//! - A date is `YYYY-MM-DD` or `N days|weeks|months|years ago`, and nothing else, so that a typo
//!   is refused rather than read by git as some other time. A day goes to git from its start
//!   (since) or its end (until): git takes a bare date at the time of day it is now.
//! - A message's or an author's pattern is read as an extended regular expression
//!   (`--extended-regexp`), whatever the repository's `grep.patternType`; `-G`'s always is.
//! - What a row shows as matched is the `regex` crate's reading of the message's and the
//!   author's patterns, bounded; a pattern it reads otherwise or not at all marks less, or
//!   nothing, and an inverted message's marks nothing.

use std::ops::Range;

use oso_core::date::Date;
use oso_core::editor::GraphFilters;
use regex::{Regex, RegexBuilder};

/// The most characters a filter's text may have.
pub(crate) const MAX_VALUE: usize = 200;
/// The most characters of a value a badge shows.
const MAX_SHOWN: usize = 40;
/// The most units a date `N units ago` counts back.
const MAX_AGO: u32 = 9999;
/// The units a date may count back in.
const UNITS: [&str; 4] = ["day", "week", "month", "year"];
/// The most bytes a pattern compiles to, and its lazy DFA takes, for what a row marks.
const MAX_PATTERN_SIZE: usize = 1 << 20;
/// The most matches a row's part marks.
const MAX_MARKS: usize = 64;

/// Why a date is refused.
pub(crate) const DATE_FORMS: &str = "A date is YYYY-MM-DD, or N days, weeks, months or years ago";

/// `text` as a filter's value: `None` for nothing typed, which clears the filter.
pub(crate) fn check_text(text: &str) -> Result<Option<String>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    if text.chars().count() > MAX_VALUE {
        return Err(format!("A filter has at most {MAX_VALUE} characters"));
    }
    if (text.chars()).any(|c| c.is_control() || crate::vcs::commit::is_bidi_format(c)) {
        return Err("A filter holds no control or bidirectional formatting character".into());
    }
    Ok(Some(text.to_owned()))
}

/// `text` as a date filter's value, as the badge shows it: `YYYY-MM-DD` or `N units ago`;
/// `None` for nothing typed.
pub(crate) fn check_date(text: &str) -> Result<Option<String>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if let Some(day) = day(text) {
        return Ok(Some(day.to_string()));
    }
    let Some((count, unit)) = ago(text) else {
        return Err(DATE_FORMS.into());
    };
    let plural = if count == 1 { "" } else { "s" };
    Ok(Some(format!("{count} {unit}{plural} ago")))
}

/// `text` as `YYYY-MM-DD`, a day that is.
fn day(text: &str) -> Option<Date> {
    let mut parts = text.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    let digits =
        |part: &str, len: usize| part.len() == len && part.bytes().all(|b| b.is_ascii_digit());
    if parts.next().is_some() || !digits(year, 4) || !digits(month, 2) || !digits(day, 2) {
        return None;
    }
    Date::new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?)
}

/// `text` as `N units ago`, its count and its unit.
fn ago(text: &str) -> Option<(u32, &'static str)> {
    let mut words = text.split_whitespace();
    let (count, unit, ago) = (words.next()?, words.next()?, words.next()?);
    if words.next().is_some() || !ago.eq_ignore_ascii_case("ago") {
        return None;
    }
    if !count.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let count: u32 = count.parse().ok().filter(|n| (1..=MAX_AGO).contains(n))?;
    let unit = unit.to_ascii_lowercase();
    let unit = unit.strip_suffix('s').unwrap_or(&unit);
    let unit = UNITS.into_iter().find(|known| *known == unit)?;
    Some((count, unit))
}

/// A date filter's value as git is given it: a day from its start, or its end if `end`.
fn git_date(value: &str, end: bool) -> Result<String, String> {
    match check_date(value)? {
        Some(shown) if shown != value => Err(DATE_FORMS.into()),
        Some(shown) if day(&shown).is_some() => {
            let time = if end { "23:59:59" } else { "00:00:00" };
            Ok(format!("{shown} {time}"))
        }
        Some(shown) => Ok(shown),
        None => Err(DATE_FORMS.into()),
    }
}

/// A text filter's value checked again, as git is given it.
fn text(value: &str) -> Result<&str, String> {
    match check_text(value)? {
        Some(_) => Ok(value),
        None => Err("A filter is empty".into()),
    }
}

/// `git log`'s arguments for `filters`, in a fixed order, each value joined to its option; or
/// why a value is refused.
pub(crate) fn args(filters: &GraphFilters) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    if filters.message.is_some() || filters.author.is_some() {
        out.push("--extended-regexp".to_owned());
    }
    let matches = [
        &filters.message,
        &filters.author,
        &filters.pickaxe,
        &filters.diff,
    ];
    if filters.ignore_case && matches.iter().any(|value| value.is_some()) {
        out.push("--regexp-ignore-case".to_owned());
    }
    if let Some(message) = &filters.message {
        out.push(format!("--grep={}", text(message)?));
        if filters.invert {
            out.push("--invert-grep".to_owned());
        }
    }
    if let Some(author) = &filters.author {
        out.push(format!("--author={}", text(author)?));
    }
    if let Some(pickaxe) = &filters.pickaxe {
        out.push(format!("-S{}", text(pickaxe)?));
    }
    if let Some(diff) = &filters.diff {
        out.push(format!("-G{}", text(diff)?));
    }
    if let Some(since) = &filters.since {
        out.push(format!("--since={}", git_date(since, false)?));
    }
    if let Some(until) = &filters.until {
        out.push(format!("--until={}", git_date(until, true)?));
    }
    if filters.no_merges {
        out.push("--no-merges".to_owned());
    }
    Ok(out)
}

/// Whether `filters` hide commits whose children are shown, so that lanes waiting for their
/// parents would never end: the graph then draws one lane, as a file's log does. Dates alone
/// keep the lanes, which end at the oldest commit read as a page's do.
pub(crate) fn one_lane(filters: &GraphFilters) -> bool {
    filters.message.is_some()
        || filters.author.is_some()
        || filters.pickaxe.is_some()
        || filters.diff.is_some()
        || filters.no_merges
}

/// Whether a run with `filters` searches every commit's changes, which takes longest.
pub(crate) fn searches_changes(filters: &GraphFilters) -> bool {
    filters.pickaxe.is_some() || filters.diff.is_some()
}

/// The badges the graph's heading shows for `filters`: each one's label, and its value cut at
/// [`MAX_SHOWN`] characters, empty for a switch.
pub(crate) fn badges(filters: &GraphFilters) -> Vec<(&'static str, String)> {
    let cut = |value: &str| {
        let mut shown: String = value.chars().take(MAX_SHOWN).collect();
        if value.chars().nth(MAX_SHOWN).is_some() {
            shown.push('…');
        }
        shown
    };
    let mut out = Vec::new();
    let message = if filters.invert {
        "message not"
    } else {
        "message"
    };
    let values = [
        (message, &filters.message),
        ("author", &filters.author),
        ("-S", &filters.pickaxe),
        ("-G", &filters.diff),
        ("since", &filters.since),
        ("until", &filters.until),
    ];
    for (label, value) in values {
        if let Some(value) = value {
            out.push((label, cut(value)));
        }
    }
    let switches = [
        ("inverted", filters.invert && filters.message.is_none()),
        ("no merges", filters.no_merges),
        ("ignore case", filters.ignore_case),
    ];
    for (label, on) in switches {
        if on {
            out.push((label, String::new()));
        }
    }
    out
}

/// What a row marks as matched: the message's pattern in its subject and the author's in its
/// author, as the `regex` crate reads them.
#[derive(Debug, Default)]
pub(crate) struct Matcher {
    message: Option<Regex>,
    author: Option<Regex>,
}

impl Matcher {
    /// The matcher of `filters`: no message's when it is inverted.
    pub(crate) fn new(filters: &GraphFilters) -> Self {
        let compile = |pattern: &Option<String>| {
            let pattern = pattern.as_deref()?;
            RegexBuilder::new(pattern)
                .case_insensitive(filters.ignore_case)
                .size_limit(MAX_PATTERN_SIZE)
                .dfa_size_limit(MAX_PATTERN_SIZE)
                .build()
                .ok()
        };
        let message = if filters.invert {
            None
        } else {
            compile(&filters.message)
        };
        Self {
            message,
            author: compile(&filters.author),
        }
    }

    /// The ranges of `subject`, as a row shows it, that the message's pattern matches.
    pub(crate) fn in_subject(&self, subject: &[u8]) -> Vec<Range<usize>> {
        marks(self.message.as_ref(), subject)
    }

    /// The ranges of `author`, as a row shows it, that the author's pattern matches.
    pub(crate) fn in_author(&self, author: &[u8]) -> Vec<Range<usize>> {
        marks(self.author.as_ref(), author)
    }
}

/// The non-empty ranges of `text` that `pattern` matches, at most [`MAX_MARKS`]; none in a
/// text that is not UTF-8.
fn marks(pattern: Option<&Regex>, text: &[u8]) -> Vec<Range<usize>> {
    let (Some(pattern), Ok(text)) = (pattern, std::str::from_utf8(text)) else {
        return Vec::new();
    };
    (pattern.find_iter(text))
        .filter(|found| !found.is_empty())
        .take(MAX_MARKS)
        .map(|found| found.range())
        .collect()
}

#[cfg(test)]
mod tests;
