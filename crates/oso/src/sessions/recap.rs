//! A session's recap (ADR 0121, step 3): one line of what it is about, for `*Spaces*` and the
//! switch float. Needs input: the line the matched rule's `recap` pattern finds, the dialog's
//! question. Working: the line a working rule's `recap` finds, the TUI's status line. Otherwise
//! the title.
//!
//! Must not depend on: `app` or `dispatch`; plain functions over the evidence, run
//! on the sessions worker next to the rules and never on the UI thread.
//!
//! The text is the screen's, so a model wrote it: it is cut to [`MAX_CHARS`], with control and
//! bidirectional formatting characters dropped, before it leaves the worker. No model is
//! asked, and nothing is written anywhere.

use std::collections::HashSet;

use regex::Regex;

use super::engine::Verdict;
use super::rules::{Deadline, Late, RuleSet};
use super::screen::{Evidence, Region};
use super::state::Target;

/// The most characters of a recap; a longer one ends in `…`.
pub const MAX_CHARS: usize = 80;

/// The most rows a line wrapped by a narrow pane is put together from.
const MAX_WRAPPED: usize = 4;

/// The most bytes of such a line: more than a recap shows, and few enough that a crafted screen's
/// long rows take little of the deadline.
const MAX_WRAPPED_BYTES: usize = 512;

/// A rule's `recap`: a pattern matched against each line of a region, from the bottom up.
#[derive(Debug)]
pub struct Recap {
    pattern: Regex,
    pub region: Region,
}

impl Recap {
    pub fn new(pattern: Regex, region: Region) -> Self {
        Self { pattern, region }
    }

    /// What the pattern finds in `text`, the region's, on the lowest line it matches: its
    /// first capture if it has one that took part, else the whole match. Lines whose find is
    /// empty once cleaned are passed over. If no line has one, a narrow pane may have wrapped
    /// it: then the same of each line put together with the fewest below it, up to
    /// [`MAX_WRAPPED`] in all and [`MAX_WRAPPED_BYTES`]. [`Late`] if `deadline` passed first.
    pub fn find(&self, text: &str, deadline: &Deadline) -> Result<Option<String>, Late> {
        let lines: Vec<&str> = text.lines().collect();
        for line in lines.iter().rev() {
            deadline.check()?;
            if let Some(found) = self.found(line) {
                return Ok(Some(found));
            }
        }
        for from in (0..lines.len()).rev() {
            let mut whole = lines[from].trim_end().to_owned();
            for line in lines[from + 1..].iter().take(MAX_WRAPPED - 1) {
                deadline.check()?;
                if whole.len() + 1 + line.trim().len() > MAX_WRAPPED_BYTES {
                    break;
                }
                whole.push(' ');
                whole.push_str(line.trim());
                if let Some(found) = self.found(&whole) {
                    return Ok(Some(found));
                }
            }
        }
        Ok(None)
    }

    /// What the pattern finds in `line`, cleaned, if it is not empty.
    fn found(&self, line: &str) -> Option<String> {
        let captures = self.pattern.captures(line)?;
        let found = clean(captures.get(1).or_else(|| captures.get(0))?.as_str());
        (!found.is_empty()).then_some(found)
    }
}

/// The recap of `evidence`, which `verdict` was given on, or `None` to keep the last one: the
/// verdict holds, or the deadline passed. The rules in `dropped` are passed over. With it,
/// whether it is the dialog's question: what the needs-input rule that matched found with its
/// own `recap`, never the title it falls back to. Only such a recap is an agent's `question`
/// ("A start that shows no prompt, as amended").
pub fn recap(
    rules: &RuleSet,
    verdict: &Verdict,
    evidence: &Evidence,
    dropped: &HashSet<String>,
    deadline: &Deadline,
) -> Option<(String, bool)> {
    let asking = matches!(verdict.target, Target::NeedsInput(_));
    let found = match (verdict.target, &verdict.by) {
        (Target::Hold, _) => return None,
        (Target::NeedsInput(_), Ok(matched)) => {
            let rule = rules.rules().iter().find(|rule| rule.name == matched.name);
            match rule.and_then(|rule| rule.recap.as_ref()) {
                Some(recap) => recap.find(&evidence.region(recap.region), deadline).ok()?,
                None => None,
            }
        }
        // The rule that matched first, then any other working rule with a recap: the footer
        // tells a turn is under way, and the status line says what it does.
        (Target::Working, Ok(matched)) => {
            let first = rules
                .rules()
                .iter()
                .filter(|rule| rule.name == matched.name);
            let others = rules.rules().iter().filter(|rule| {
                rule.target == Target::Working
                    && rule.name != matched.name
                    && !dropped.contains(&rule.name)
            });
            let mut found = None;
            for recap in first.chain(others).filter_map(|rule| rule.recap.as_ref()) {
                found = recap.find(&evidence.region(recap.region), deadline).ok()?;
                if found.is_some() {
                    break;
                }
            }
            found
        }
        _ => None,
    };
    Some(match found {
        Some(found) => (found, asking),
        None => (
            clean(without_spinner(&evidence.region(Region::Title))),
            false,
        ),
    })
}

/// `title` without the spinner a CLI puts before it while it works, and the blanks after it: it
/// turns several times a second, and a recap or a label that changed with it would draw
/// `*Spaces*` again each time, a second mark moving beside the row's own. The frames are those
/// the bundled `title-spinner` rule knows: Braille, and the quarter circles `◐◓◑◒`; a run of
/// them goes, blanks between included. A title that starts with none is kept whole, and one
/// that is all spinner is empty.
pub(crate) fn without_spinner(title: &str) -> &str {
    if !title.starts_with(is_spinner_frame) {
        return title;
    }
    title.trim_start_matches(|c: char| is_spinner_frame(c) || c.is_whitespace())
}

/// Whether `title` starts with a spinner, as the TUI writes it while a turn goes on.
pub(super) fn spins(title: &str) -> bool {
    title.starts_with(is_spinner_frame)
}

/// Whether `c` is a frame of a title's spinner: a Braille pattern or a quarter circle.
fn is_spinner_frame(c: char) -> bool {
    matches!(c, '\u{2800}'..='\u{28FF}' | '\u{25D0}'..='\u{25D3}')
}

/// `text` on one line: control and bidirectional formatting characters dropped, runs of
/// white space made one space, trimmed, and cut to [`MAX_CHARS`] with `…`.
pub fn clean(text: &str) -> String {
    let words = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .map(|word| word.chars().filter(|&c| !is_bidi_format(c)))
        .filter(|word| word.clone().next().is_some());
    let mut out = String::new();
    let mut chars = 0;
    for word in words {
        for c in (chars > 0).then_some(' ').into_iter().chain(word) {
            if chars == MAX_CHARS {
                out.pop();
                out.push('…');
                return out;
            }
            out.push(c);
            chars += 1;
        }
    }
    out
}

/// Whether `c` reorders text or marks its direction: a recap must not change how what is
/// drawn beside it reads.
fn is_bidi_format(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

#[cfg(test)]
mod tests;
