//! A rule knows a screen by the words of Claude Code's TUI, never by those of the one who recorded
//! it: a plan's file named after its plan once made a rule pass that no other plan did (ADR 0121,
//! "The plan approval's new dialog, as amended").
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window and no terminal.
//!
//! A new recorded screen's own words go in [`OURS`]: prompts, names, files, questions and answers.

use regex::Regex;

use super::{SCREENS, ask, cut, narrow, plan};
use crate::sessions::engine::evaluate_unhurried;
use crate::sessions::rules::RuleSet;
use crate::sessions::screen::Evidence;

/// The words the recordings put on the screens, a longer one before one it holds.
const OURS: &[&str] = &[
    "plan-append-the-line-snuggly-lagoon",
    "Plan: append",
    "alm-river-misty-meadow",
    "calm-river-misty-meadow",
    "misty-meadow1",
    "meadow1",
    "meadow",
    "scratch-dir",
    "Greet: write",
    "The user wants the line",
    "Append the line",
    "README",
    "bye",
    "Run this exact shell command with the Bash tool and nothing else",
    "Use the AskUserQuestion tool to ask me one question",
    "Write current date into",
    "now",
    "Ask me",
    "Which",
    "Colour",
    "colour",
    "Shape",
    "Fruit",
    "fruits",
    "prefer",
    "Red",
    "red",
    "Blue",
    "blue",
    "Apple",
    "Pear",
    "Plum",
    "folder",
    "aBcDeF",
    "a_module_with_a_long_name_tests",
    "one line",
    "Able",
    "Baker",
    "Carbon",
    "Delta",
    "project",
    "tracker",
    "notes",
    "fixture",
    "receiver",
    "sender",
];

/// Every recorded screen: its name, title and rows.
fn recorded() -> Vec<(String, &'static str, &'static str)> {
    let whole = SCREENS
        .iter()
        .map(|&(name, text, title, ..)| (name.to_owned(), title, text));
    let sized = (ask::recorded())
        .map(|(name, size, text)| (format!("ask {name} at {size}"), "", text))
        .chain(
            narrow::recorded()
                .chain(cut::recorded())
                .map(|(name, size, text)| (format!("{name} at {size}"), "", text)),
        )
        .chain(ask::sizes(plan::PLAN).map(|(size, text)| (format!("plan at {size}"), "", text)));
    whole.chain(sized).collect()
}

#[test]
fn no_rule_knows_a_screen_by_the_words_of_its_recording() {
    let rules = RuleSet::bundled();
    let ours = Regex::new(&format!(r"\b(?:{})\b", OURS.join("|"))).unwrap();
    let letters = Regex::new("[A-Za-z]").unwrap();
    let mut found = Vec::new();
    for (name, title, text) in recorded() {
        found.extend(ours.find_iter(text).map(|word| word.as_str()));
        // As long as they were, so that each row stays as wide.
        let other = ours.replace_all(text, |word: &regex::Captures<'_>| {
            letters.replace_all(&word[0], "x").into_owned()
        });
        let of = |text: &str| {
            let verdict = evaluate_unhurried(&rules, &Evidence::new(text.lines(), title, None));
            (verdict.target, verdict.by.map(|rule| rule.name.clone()))
        };
        assert_eq!(of(&other), of(text), "{name}:\n{other}");
    }
    for word in OURS {
        assert!(found.contains(word), "no recorded screen has {word:?}");
    }
}
