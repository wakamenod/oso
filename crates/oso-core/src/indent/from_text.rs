//! The indentation a file is written with, read from its own text (ADR 0392): spaces or tabs, and
//! how deep a level is, where the mode's rules then move fewer lines than without it.
//!
//! Must not depend on: `buffer` or `editor`; the caller gives the mode's rules, and decides which
//! files may be read.
//!
//! - It reads the text's first [`HEAD`] bytes, in whole lines, so its cost is bounded whatever the
//!   file's size. It is fit for the thread that loads a file.
//! - Where more indented lines start with a tab than with spaces, tabs are tried. Otherwise the
//!   steps in from one line to the next are counted, and the two commonest of [`STEPS`] tried:
//!   after a reindent, lines that go on with a statement can outnumber the levels, so one is not
//!   enough.
//! - The rules decide among them: each one tried is what the rules would move at it, and it must
//!   be fewer than two thirds of the lines they move at the setting the file would take otherwise. So
//!   one line that stands by chance at another width does not set it in a file that is out of place
//!   throughout, and a guess that fits the file worse than no guess is never taken.
//! - YAML, whose lines no rules move, has a reader of its own (`yaml::structure`).
//! - The tab width is not read: a file with tabs does not say how wide they are.

use super::pass::measure;
use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style};
use crate::rope::Rope;

/// How much of a text is read, in bytes.
const HEAD: usize = 64 << 10;

/// The depths a level is taken to have. Others are lines lined up with something.
pub(super) const STEPS: [usize; 4] = [2, 3, 4, 8];

/// How many of the commonest steps are tried.
pub(super) const TRIED: usize = 2;

/// What starts a line of a comment, whose indentation says nothing of a level.
const COMMENTS: [&str; 4] = ["//", "/*", "*", "<!--"];

/// A mode's rules, as `Mode::indent_rules` gives them.
type Rules = fn(&Rope, Settings, &[Line], &mut Budget) -> Vec<Answer>;

/// The setting `rope` is written with, by `rules`, or none if its text does not say, or the rules
/// move two thirds or more as many lines at it as at `otherwise`, the setting it would take
/// without. Its tab
/// width is `otherwise`'s, and a level of tabs is one tab.
pub fn from_text(rope: &Rope, rules: Rules, otherwise: Settings) -> Option<Settings> {
    let head = head(rope)?;
    let text = head.to_string();
    let lines: Vec<&str> = text.split('\n').collect();
    let without = moved(&head, &lines, rules, otherwise);
    let mut best = (without, None);
    for tried in tried(&lines, otherwise) {
        if best.0 == 0 {
            break;
        }
        let moves = moved(&head, &lines, rules, tried);
        if moves < best.0 && moves * 3 < without * 2 {
            best = (moves, Some(tried));
        }
    }
    best.1
}

/// The first [`HEAD`] bytes of `rope`, up to the last line break among them, or all of it. None if
/// its first line is longer.
pub(super) fn head(rope: &Rope) -> Option<Rope> {
    if rope.len() <= HEAD {
        return Some(rope.clone());
    }
    let end = rope.line_start(rope.offset_to_point(HEAD).row);
    (end > 0).then(|| rope.slice(0..end))
}

/// The settings to try for `lines`, the likeliest first.
fn tried(lines: &[&str], otherwise: Settings) -> Vec<Settings> {
    let tab_width = otherwise.tab_width();
    let (mut tabs, mut spaces) = (0usize, 0usize);
    let mut steps = [0usize; STEPS.len()];
    let mut before = None;
    for line in lines {
        let lead = measure(line, tab_width);
        let text = &line[lead.bytes..];
        if lead.blank || COMMENTS.iter().any(|comment| text.starts_with(comment)) {
            continue;
        }
        if line.starts_with('\t') {
            tabs += 1;
        } else if lead.column > 1 {
            spaces += 1;
        }
        let step = before.and_then(|before| lead.column.checked_sub(before));
        if let Some(at) = STEPS.iter().position(|&known| Some(known) == step) {
            steps[at] += 1;
        }
        before = Some(lead.column);
    }
    if tabs > spaces {
        let width = tab_width.get();
        return Settings::new(width, Style::Tabs, width)
            .into_iter()
            .collect();
    }
    let mut found: Vec<(usize, usize)> = steps.into_iter().zip(STEPS).collect();
    found.retain(|&(count, _)| count > 0);
    // Stable, so of two as common the smaller goes first.
    found.sort_by_key(|&(count, _)| std::cmp::Reverse(count));
    (found.into_iter().take(TRIED))
        .filter_map(|(_, step)| {
            Settings::new(u32::try_from(step).ok()?, Style::Spaces, tab_width.get())
        })
        .collect()
}

/// How many of `lines`, `head`'s, `rules` give another indentation at `settings`. Blank lines do
/// not count.
fn moved(head: &Rope, lines: &[&str], rules: Rules, settings: Settings) -> usize {
    let rows: Vec<Line> = (0..lines.len()).map(Line::Row).collect();
    let mut budget = Budget::with_limit(head.len() + lines.len() * LINE_COST + LINE_LOOKBACK);
    let answers = rules(head, settings, &rows, &mut budget);
    (lines.iter().zip(answers))
        .filter(|(line, answer)| {
            let Answer::Column(column) = *answer else {
                return false;
            };
            let lead = measure(line, settings.tab_width());
            !lead.blank && !is_made(&line[..lead.bytes], settings, column)
        })
        .count()
}

/// Whether `lead` is the text that indents a line to `column` by `settings`
/// ([`Settings::indentation`]).
fn is_made(lead: &str, settings: Settings, column: usize) -> bool {
    let tabs = match settings.style() {
        Style::Spaces => 0,
        Style::Tabs => column / settings.tab_width().get() as usize,
    };
    let spaces = column - tabs * settings.tab_width().get() as usize;
    lead.len() == tabs + spaces
        && lead.bytes().take(tabs).all(|byte| byte == b'\t')
        && lead.bytes().skip(tabs).all(|byte| byte == b' ')
}

#[cfg(test)]
mod tests;
