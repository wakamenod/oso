//! Permissions taller than their pane, as Claude Code 2.1.358 draws them: the top cut, with the
//! dialog's rule (ADR 0121, "A permission taller than its pane, as amended").
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window and no terminal.
//!
//! The files are as those of `screens/ask/`, but whole: such a dialog fills its pane.

use std::collections::HashSet;

use super::ask::{boxed, marked, numbered, sizes, state};
use super::{IDLE, narrow, plan};
use crate::sessions::engine::{UNHURRIED, evaluate_unhurried};
use crate::sessions::recap::recap;
use crate::sessions::rules::{Deadline, RuleSet};
use crate::sessions::screen::Evidence;
use crate::sessions::state::{Reason, Target};

const LONG: &str = include_str!("../screens/permission-cut/long.txt");
const CUT: [(&str, &str); 3] = [
    (
        "cut bash",
        include_str!("../screens/permission-cut/bash.txt"),
    ),
    (
        "cut write",
        include_str!("../screens/permission-cut/write.txt"),
    ),
    ("cut long write", LONG),
];
const VIEWS: [(&str, &str); 4] = [
    ("help", include_str!("../screens/views/help.txt")),
    ("model", include_str!("../screens/views/model.txt")),
    ("resume", include_str!("../screens/views/resume.txt")),
    ("config", include_str!("../screens/views/config.txt")),
];
const WAITS: Target = Target::NeedsInput(Reason::Permission);

type Screen = (&'static str, &'static str, &'static str);

pub(super) fn views() -> impl Iterator<Item = Screen> {
    of(&VIEWS)
}

fn of(files: &'static [(&'static str, &'static str)]) -> impl Iterator<Item = Screen> {
    (files.iter()).flat_map(|&(name, file)| sizes(file).map(move |(size, text)| (name, size, text)))
}

/// Every screen recorded for these tests: its name, size and rows.
pub(super) fn recorded() -> impl Iterator<Item = Screen> {
    of(&CUT).chain(of(&VIEWS))
}

/// The cut permissions that still show their question.
fn cut() -> impl Iterator<Item = Screen> {
    of(&CUT).filter(|(_, _, text)| text.contains(" Do you want to"))
}

/// The rule that sets `text`'s state.
fn rule(text: &str) -> Option<String> {
    let verdict = evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(text));
    verdict.by.ok().map(|rule| rule.name.clone())
}

#[test]
fn a_cut_permission_needs_input_at_every_recorded_size() {
    for (name, size, text) in cut() {
        assert_eq!(state(text), WAITS, "{name} at {size}:\n{text}");
        assert_eq!(
            rule(text).as_deref(),
            Some("permission-cut"),
            "{name} at {size}"
        );
    }
    assert_eq!(cut().count(), 21);
    assert!(cut().any(|(_, _, text)| text.contains("↑ 1 more line\n")));
}

/// One pane, 24 columns and 12 rows, shows neither the question nor the option at the cursor. What
/// is left is too little to tell a dialog by.
#[test]
fn a_permission_cut_below_its_question_is_missed() {
    let missed = of(&CUT).filter(|(_, _, text)| !text.contains(" Do you want to"));
    let missed: Vec<_> = missed
        .map(|(name, size, text)| (name, size, state(text)))
        .collect();
    assert_eq!(missed, [("cut write", "24x12", IDLE)]);
}

#[test]
fn its_recap_is_its_question() {
    let rules = RuleSet::bundled();
    for size in ["100x50", "48x24"] {
        let text = sizes(LONG).find(|(is, _)| *is == size).unwrap().1;
        let evidence = Evidence::new(text.lines(), "✳ Files", None);
        let verdict = evaluate_unhurried(&rules, &evidence);
        let deadline = Deadline::after(UNHURRIED);
        let said = recap(&rules, &verdict, &evidence, &HashSet::new(), &deadline).unwrap();
        let asks = "Do you want to create a_module_with_a_long_name_tests.rs?";
        assert_eq!(said, (asks.to_owned(), true), "{size}");
    }
}

/// Permissions that are whole, plans, the viewer and the other views, low panes among them.
#[test]
fn no_other_recorded_screen_is_a_cut_permission() {
    let plans = sizes(plan::PLAN).map(|(size, text)| ("plan", size, text));
    let mut seen = 0;
    for (name, size, text) in narrow::recorded().chain(plans).chain(of(&VIEWS)) {
        assert_ne!(
            rule(text).as_deref(),
            Some("permission-cut"),
            "{name} at {size}"
        );
        seen += 1;
    }
    assert_eq!(seen, 98);
    for (name, size, text) in of(&VIEWS) {
        assert!(
            !matches!(state(text), Target::NeedsInput(_)),
            "{name} at {size}"
        );
    }
}

/// A recording printed in a session, as a reply, a command's output or a person's words.
#[test]
fn quoted_above_a_prompt_box_it_is_no_wait() {
    for (name, size, text) in cut() {
        for quote in [
            text.to_owned(),
            format!("⏺ It draws:\n{text}"),
            format!("⏺ Bash(cat cut.txt)\n  ⎿  {text}"),
            format!("❯ {text}"),
        ] {
            let screen = format!("{quote}\n{}", boxed());
            assert_eq!(state(&screen), IDLE, "{name} at {size}:\n{screen}");
        }
    }
}

#[test]
fn quoted_with_no_prompt_box_it_is_no_wait_unless_nothing_else_is_there() {
    let rule = "─".repeat(40);
    for (name, size, text) in cut() {
        let shown = text.trim_end();
        for (what, screen) in [
            ("an answer below", format!("{shown}\n⏺ That is all.")),
            ("a prompt below", format!("{shown}\n❯ Go on.")),
            ("words below", format!("{shown}\n  That is all.")),
            ("a pager's last row", format!("{shown}\n:")),
            ("a pager's end", format!("{shown}\n(END)")),
            ("rows with numbers", numbered(shown)),
            ("rows of a diff", marked(shown, "+")),
            ("rows quoted in Markdown", marked(shown, "> ")),
        ] {
            assert_eq!(state(&screen), IDLE, "{what}, {name} at {size}:\n{screen}");
        }
        // The rows above count as far as the evidence goes: 40 rows with something on them.
        if shown.lines().filter(|row| !row.trim().is_empty()).count() < 39 {
            for above in ["⏺ It draws:", "❯ Show it.", &*rule] {
                let screen = format!("{above}\n{shown}");
                assert_ne!(
                    self::rule(&screen).as_deref(),
                    Some("permission-cut"),
                    "{above}, {name} at {size}"
                );
            }
        }
        // The one that passes: its rows alone, to the screen's end. No rule can tell it.
        assert_eq!(state(&format!("$ cat cut.txt\n{shown}\n")), WAITS);
    }
}

#[test]
fn a_cut_permission_with_a_part_missing_is_none() {
    for (name, size, text) in cut() {
        let mark = text.lines().find(|row| row.starts_with(" ↑ ")).unwrap();
        for (part, without) in [
            ("its question", text.replace(" Do you want", " Should we")),
            ("its option at the cursor", text.replace(" ❯ ", "   ")),
            ("its mark", text.replace(&format!("{mark}\n"), "")),
            (
                "its mark's place",
                text.replace(&format!("{mark}\n"), &format!("{mark}\n and more\n")),
            ),
            ("its footer", text.replace(" tab to", " press tab to")),
        ] {
            assert_ne!(without, text, "{name} at {size} has {part}");
            assert_eq!(state(&without), IDLE, "without {part}, {name} at {size}");
        }
    }
}
