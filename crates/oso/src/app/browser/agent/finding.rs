//! `find` and `section` (ADR 0276, step 4): the places of a page's text that hold some words,
//! and the elements whose rows do; and one section of a page, from a heading that holds some
//! words to the next of its level. Matched here, on the reading thread.
//!
//! Must not depend on: the app's state or CEF; the channel's protocol gives only its caps.
//!
//! - The agent's words are matched as they are, ignoring case: each word is found in a run of
//!   the text between spaces, never built into a pattern. No regular expression is made of
//!   them.
//! - A place holds the whole phrase, the words in order, one a run, where the text has it; else
//!   all the words, in the shortest span that ends at a run of one, within [`SNIPPET`]
//!   characters. Either is found in one pass over the runs, so a page's whole text takes time
//!   in step with its length. Each place is given with what is around it, at most [`SNIPPET`]
//!   characters on one line, at most [`MOST_PLACES`] lines, none inside another, none going back
//!   into the line before; a place the line before shows whole has no line of its own. The link marks `[n]` the text has stay in
//!   it.
//! - An element is one of the `elements` view's rows whose name holds every word, at most
//!   [`MOST_ELEMENTS`]; its role and state are not matched.
//! - A section is the heading whose text holds the phrase, else all the words, the first so in
//!   the page; then each row after it, in its frame, until a heading of its level or a higher
//!   one: a heading
//!   as `#` marks and its text, what one acts on as its element's row, any other named row as
//!   its text, unless an element of the section has that name (a field's label). With no such
//!   heading, the page's outline.

use super::views::{ACTIONABLE, Entry, FRAME};
use crate::channel::protocol::browser::MOST_FIND_WORDS;

/// The most characters of a place given, and of the span all the words may take.
const SNIPPET: usize = 300;
/// The most places of the text given, and the most elements.
const MOST_PLACES: usize = 20;
const MOST_ELEMENTS: usize = 20;

/// The places of `text` and the rows of `elements` whose names hold `words`, as one text.
pub(super) fn find(words: &str, text: &str, elements: &[(&str, String)]) -> String {
    let words = words_of(words);
    let mut out = String::new();
    let places = places(text, &words);
    if places.is_empty() {
        out.push_str("Text: no place holds those words.\n");
    } else {
        let mut lines: Vec<String> = Vec::new();
        let mut shown_to = 0;
        let mut cut = false;
        for &(start, end) in &places {
            // A place the last line shows whole gets none of its own.
            if !lines.is_empty() && end <= shown_to {
                continue;
            }
            if lines.len() == MOST_PLACES {
                cut = true;
                break;
            }
            let (line, to) = snippet(text, (start, end), shown_to.min(start));
            lines.push(line);
            shown_to = to;
        }
        let n = places.len();
        out.push_str(&match (n, cut) {
            (1, _) => "Text, 1 place:\n".to_owned(),
            (n, false) => format!("Text, {n} places:\n"),
            (n, true) => format!("Text, {n} places, the first lines of them:\n"),
        });
        for line in lines {
            out.push_str(&line);
            out.push('\n');
        }
    }
    let found: Vec<&String> = (elements.iter())
        .filter(|(name, _)| holds_all(&name.to_lowercase(), &words))
        .map(|(_, row)| row)
        .collect();
    if found.is_empty() {
        out.push_str("\nElements: none holds those words.\n");
    } else {
        out.push_str(&match found.len() {
            n if n > MOST_ELEMENTS => format!("\nElements, {MOST_ELEMENTS} of {n}:\n"),
            n => format!("\nElements, {n}:\n"),
        });
        for row in found.into_iter().take(MOST_ELEMENTS) {
            out.push_str(row);
            out.push('\n');
        }
    }
    out
}

/// The section of `entries` from the heading that holds `heading`'s words to the next of its
/// level, as one text; with no such heading, the page's `outline`.
pub(super) fn section(heading: &str, entries: &[Entry], outline: &[String]) -> String {
    let words = words_of(heading);
    let phrase = words.join(" ");
    let headings = || {
        (entries.iter().enumerate())
            .filter(|(_, entry)| entry.role == "heading" && !entry.name.is_empty())
            .map(|(at, entry)| (at, one_line(&entry.name.to_lowercase())))
    };
    let found = (headings().find(|(_, name)| name.contains(&phrase)))
        .or_else(|| headings().find(|(_, name)| holds_all(name, &words)));
    let Some((at, _)) = found else {
        let mut out = "No heading holds those words. The page's outline:\n".to_owned();
        for row in outline {
            out.push_str(row);
            out.push('\n');
        }
        return out;
    };
    let level = entries[at].level().unwrap_or(1);
    let rest = &entries[at + 1..];
    let end = (rest.iter())
        .position(|entry| {
            entry.role == FRAME || (entry.role == "heading" && entry.level().unwrap_or(1) <= level)
        })
        .unwrap_or(rest.len());
    let acts =
        |entry: &Entry| ACTIONABLE.contains(&entry.role.as_str()) && entry.reference.is_some();
    // A label's text is said by its field's row.
    let named: Vec<String> = (rest[..end].iter())
        .filter(|entry| acts(entry))
        .map(|entry| one_line(&entry.name))
        .collect();
    let mut lines = vec![heading_line(&entries[at])];
    for entry in &rest[..end] {
        let line = if entry.role == "heading" {
            heading_line(entry)
        } else if acts(entry) {
            entry.line()
        } else {
            let text = one_line(&entry.name);
            if text.is_empty() || named.contains(&text) {
                continue;
            }
            text
        };
        if lines.last() != Some(&line) {
            lines.push(line);
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// A heading's line in a section: `#` marks of its level, its text and its ref.
fn heading_line(entry: &Entry) -> String {
    let level = entry.level().unwrap_or(1).clamp(1, 6);
    let mut line = format!("{} {}", "#".repeat(level), entry.name);
    if let Some(reference) = entry.reference {
        line.push_str(&format!(" [ref={reference}]"));
    }
    line
}

/// The agent's words, lower case, at most [`MOST_FIND_WORDS`].
fn words_of(words: &str) -> Vec<String> {
    (words.split_whitespace())
        .take(MOST_FIND_WORDS)
        .map(str::to_lowercase)
        .collect()
}

/// Whether `text`, lower case, holds every one of `words`.
fn holds_all(text: &str, words: &[String]) -> bool {
    !words.is_empty() && words.iter().all(|word| text.contains(word.as_str()))
}

/// `text` with each run of white space one space, trimmed.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A run of `text` between spaces: its bytes, and its text in lower case.
struct Run {
    start: usize,
    end: usize,
    lower: String,
}

/// The runs of `text` between spaces.
fn runs(text: &str) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut start = None;
    for (at, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        match (start, c.is_whitespace()) {
            (None, false) => start = Some(at),
            (Some(from), true) => {
                runs.push(Run {
                    start: from,
                    end: at,
                    lower: text[from..at].to_lowercase(),
                });
                start = None;
            }
            _ => {}
        }
    }
    runs
}

/// The places of `text` that hold `words`, as byte ranges, in order and none inside another:
/// the whole phrase where the text has it, else all the words within [`SNIPPET`] characters.
fn places(text: &str, words: &[String]) -> Vec<(usize, usize)> {
    if words.is_empty() {
        return Vec::new();
    }
    let runs = runs(text);
    let holds = |run: &Run, word: &String| run.lower.contains(word.as_str());
    let phrases: Vec<(usize, usize)> = (0..runs.len())
        .filter(|&at| {
            (words.iter().enumerate())
                .all(|(next, word)| runs.get(at + next).is_some_and(|run| holds(run, word)))
        })
        .map(|at| (runs[at].start, runs[at + words.len() - 1].end))
        .collect();
    let mut kept: Vec<(usize, usize)> = Vec::new();
    for (start, end) in phrases {
        if kept.last().is_none_or(|&(_, last)| start >= last) {
            kept.push((start, end));
        }
    }
    if !kept.is_empty() {
        return kept;
    }
    // One pass: each run ends the shortest span that holds every word, if they have all been
    // seen; it is kept if it fits a snippet and starts past the last one kept.
    let mut seen: Vec<Option<usize>> = vec![None; words.len()];
    for (at, run) in runs.iter().enumerate() {
        let mut holds_one = false;
        for (word, last) in words.iter().zip(seen.iter_mut()) {
            if holds(run, word) {
                *last = Some(at);
                holds_one = true;
            }
        }
        let first = seen
            .iter()
            .copied()
            .try_fold(at, |least, last| Some(least.min(last?)));
        let (Some(first), true) = (first, holds_one) else {
            continue;
        };
        let start = runs[first].start;
        let fits = || {
            run.end - start <= SNIPPET
                || (run.end - start <= SNIPPET * 4
                    && text[start..run.end].chars().count() <= SNIPPET)
        };
        if kept.last().is_none_or(|&(_, last)| start >= last) && fits() {
            kept.push((start, run.end));
        }
    }
    kept
}

/// The place `start..end` of `text` with what is around it, at most [`SNIPPET`] characters on
/// one line, never before `floor`, where the line before ends, with `…` where the text goes on;
/// and the byte it ends at.
fn snippet(text: &str, (start, end): (usize, usize), floor: usize) -> (String, usize) {
    let inside = text[start..end].chars().count();
    let (from, to) = if inside >= SNIPPET {
        (start, forward(text, start, SNIPPET))
    } else {
        let room = SNIPPET - inside;
        let from = back(text, start, room / 2).max(floor);
        let before = text[from..start].chars().count();
        (from, forward(text, end, room - before))
    };
    let mut out = String::new();
    if from > 0 {
        out.push('…');
    }
    out.push_str(&one_line(&text[from..to]));
    if to < text.len() {
        out.push('…');
    }
    (out, to)
}

/// The byte `count` characters before `at` in `text`, or its start.
fn back(text: &str, at: usize, count: usize) -> usize {
    if count == 0 {
        return at;
    }
    (text[..at].char_indices().rev().nth(count - 1)).map_or(0, |(byte, _)| byte)
}

/// The byte `count` characters after `at` in `text`, or its end.
fn forward(text: &str, at: usize, count: usize) -> usize {
    (text[at..].char_indices().nth(count)).map_or(text.len(), |(byte, _)| at + byte)
}

#[cfg(test)]
mod tests {
    use super::super::views::Entry;
    use super::{MOST_PLACES, SNIPPET, find, places, section};

    fn words(words: &str) -> Vec<String> {
        super::words_of(words)
    }

    #[test]
    fn the_whole_phrase_is_found_first_ignoring_case() {
        let text = "Price list. The total price is 5 EUR. Total: 9. The TOTAL PRICE again.";
        let found = places(text, &words("total price"));
        let shown: Vec<&str> = found.iter().map(|&(s, e)| &text[s..e]).collect();
        assert_eq!(shown, ["total price", "TOTAL PRICE"]);
    }

    #[test]
    fn with_no_phrase_all_the_words_are_found_near_each_other() {
        let far = "x ".repeat(SNIPPET);
        let text = format!("price here {far} and the total there; total is near its price.");
        let found = places(&text, &words("total price"));
        let shown: Vec<&str> = found.iter().map(|&(s, e)| &text[s..e]).collect();
        assert_eq!(shown, ["total is near its price."]);
        assert!(places("nothing here", &words("total")).is_empty());
        assert!(places("anything", &[]).is_empty());
    }

    #[test]
    fn a_find_gives_places_with_their_marks_and_the_elements_that_hold_the_words() {
        let text = "Read the docs [1] for serde.\nOther text.\n\n[1] https://docs.rs/serde";
        let elements = [
            ("Docs", "- link \"Docs\" [ref=4]".to_owned()),
            ("Search docs", "- button \"Search docs\" [ref=7]".to_owned()),
            ("Buy", "- button \"Buy\" [ref=9] docs".to_owned()),
        ];
        let found = find("DOCS", text, &elements);
        assert_eq!(
            found,
            "Text, 2 places:\nRead the docs [1] for serde. Other text. [1] https://docs.rs/serde\n\
             \nElements, 2:\n- link \"Docs\" [ref=4]\n- button \"Search docs\" [ref=7]\n"
        );
        assert_eq!(
            find("absent", text, &elements),
            "Text: no place holds those words.\n\nElements: none holds those words.\n"
        );
    }

    #[test]
    fn a_place_is_cut_around_its_words_on_one_line() {
        let text = format!("{}needle{}", "a\n".repeat(400), "b ".repeat(400));
        let found = find("needle", &text, &[]);
        let place = found.lines().nth(1).unwrap();
        assert!(place.starts_with('…') && place.ends_with('…'), "{place}");
        assert!(place.contains("needle"));
        assert!(
            place.chars().count() <= SNIPPET + 2,
            "{}",
            place.chars().count()
        );
        let many = format!("word {}", "x ".repeat(SNIPPET)).repeat(30);
        let found = find("word", &many, &[]);
        assert!(found.starts_with("Text, 30 places, the first lines of them:\n"));
        assert_eq!(
            found.lines().filter(|line| line.contains("word x")).count(),
            MOST_PLACES
        );
    }

    #[test]
    fn close_places_never_repeat_the_line_before() {
        // Numbered words, each once, a place every 100 characters or so.
        let text: String = (0..200)
            .map(|n| format!("w{n:03} {}", if n % 20 == 0 { "lorem " } else { "" }))
            .collect();
        let found = find("lorem", &text, &[]);
        let lines: Vec<&str> = found
            .lines()
            .skip(1)
            .take_while(|l| !l.is_empty())
            .collect();
        assert!(lines.len() > 1, "{found}");
        let mut seen = std::collections::HashSet::new();
        for line in &lines {
            for word in line
                .split(' ')
                .filter(|w| w.len() == 4 && w.starts_with('w'))
            {
                assert!(seen.insert(word.to_owned()), "{word} twice in {found}");
            }
        }
    }

    fn heading(name: &str, level: usize, reference: usize) -> Entry {
        Entry {
            depth: 1,
            role: "heading".into(),
            name: name.into(),
            reference: Some(reference),
            properties: vec![format!("level={level}")],
            value: None,
        }
    }

    fn row(role: &str, name: &str, reference: usize) -> Entry {
        Entry {
            depth: 2,
            role: role.into(),
            name: name.into(),
            reference: Some(reference),
            properties: Vec::new(),
            value: None,
        }
    }

    #[test]
    fn a_section_runs_from_its_heading_to_the_next_of_its_level() {
        let entries = [
            heading("Intro", 2, 1),
            row("StaticText", "Welcome.", 2),
            heading("Pricing plans", 2, 3),
            row("StaticText", "Pick one.", 4),
            row("StaticText", "Plan name ", 11),
            row("textbox", "Plan name", 12),
            heading("Extras", 3, 5),
            row("button", "Buy", 6),
            row("StaticText", "Buy", 7),
            row("generic", "", 8),
            heading("FAQ", 2, 9),
            row("StaticText", "Ask.", 10),
        ];
        let outline = ["- heading \"Intro\" [ref=1] level=2".to_owned()];
        assert_eq!(
            section("pricing", &entries, &outline),
            "## Pricing plans [ref=3]\nPick one.\n- textbox \"Plan name\" [ref=12]\n### Extras [ref=5]\n- button \"Buy\" [ref=6]\n"
        );
        // All the words, where no heading holds the phrase.
        assert!(section("plans pricing", &entries, &outline).starts_with("## Pricing plans"));
        assert_eq!(
            section("shipping", &entries, &outline),
            "No heading holds those words. The page's outline:\n- heading \"Intro\" [ref=1] level=2\n"
        );
    }

    proptest::proptest! {
        #[test]
        fn any_text_and_words_give_whole_places_within_their_caps(
            text in "\\PC{0,400}",
            words in "\\PC{0,30}",
        ) {
            let found = find(&words, &text, &[(text.as_str(), text.clone())]);
            let places = super::places(&text, &super::words_of(&words));
            for &(start, end) in &places {
                proptest::prop_assert!(text.is_char_boundary(start) && text.is_char_boundary(end));
                proptest::prop_assert!(start <= end);
            }
            proptest::prop_assert!(found.lines().count() <= MOST_PLACES + 6);
            for line in found.lines() {
                proptest::prop_assert!(line.chars().count() <= SNIPPET + 2 || line == text.as_str());
            }
            let _ = section(&words, &[], &[]);
        }
    }
}
