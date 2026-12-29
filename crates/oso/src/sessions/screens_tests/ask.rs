//! The question dialog as Claude Code 2.1.358 draws it (ADR 0121, "The question's new dialog, as
//! amended"): recorded at each size, as it does not only wrap but drops hints and options.
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window and no terminal.
//!
//! The files in `screens/ask/` hold one dialog each, a `=== COLUMNSxROWS` line before each size.
//! The person's line is a placeholder, rows above it are cut and blank rows are made one.

use std::collections::HashSet;

use super::{IDLE, redrawn};
use crate::sessions::engine::{UNHURRIED, evaluate_unhurried};
use crate::sessions::recap::recap;
use crate::sessions::rules::{Deadline, RuleSet};
use crate::sessions::screen::Evidence;
use crate::sessions::state::{Reason, Target};

const ONE: &str = include_str!("../screens/ask/one.txt");
const DIALOGS: [(&str, &str); 4] = [
    ("one", ONE),
    ("several", include_str!("../screens/ask/several.txt")),
    ("submit", include_str!("../screens/ask/submit.txt")),
    ("multi", include_str!("../screens/ask/multi.txt")),
];

/// Each size of a dialog's file, and its screen.
pub(super) fn sizes(file: &str) -> impl Iterator<Item = (&str, &str)> {
    let all = file.split("=== ").skip(1);
    all.map(|screen| screen.split_once('\n').unwrap())
}

/// Every recorded screen: its dialog, size and rows.
pub(super) fn recorded() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    (DIALOGS.into_iter())
        .flat_map(|(name, file)| sizes(file).map(move |(size, text)| (name, size, text)))
}

pub(super) fn state(text: &str) -> Target {
    evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(text)).target
}

/// The dialog alone, from its rule on.
pub(super) fn dialog(text: &str) -> &str {
    &text[text.find("────").unwrap()..]
}

/// The empty prompt box with its footer, at the bottom of a session where nothing waits.
pub(super) fn boxed() -> &'static str {
    dialog(include_str!("../screens/idle-start.txt"))
}

#[test]
fn a_question_needs_input_at_every_recorded_size() {
    let rules = RuleSet::bundled();
    let mut seen = 0;
    for (name, size, text) in recorded() {
        // Its title says idle while it waits.
        let evidence = Evidence::new(text.lines(), "✳ Claude Code", None);
        let verdict = evaluate_unhurried(&rules, &evidence);
        let expected = Target::NeedsInput(Reason::Question);
        assert_eq!(verdict.target, expected, "{name} at {size}:\n{text}");
        assert_eq!(verdict.by.unwrap().name, "ask", "{name} at {size}");
        seen += 1;
    }
    assert_eq!(seen, 36, "8 widths of each, and 4 low panes of the first");
}

#[test]
fn its_footer_with_no_hint_but_esc_is_among_them() {
    let bare = recorded().filter(|(_, _, text)| text.ends_with("\n  esc to cancel\n"));
    assert!(bare.count() >= 9);
}

#[test]
fn its_recap_is_the_question_or_its_last_row() {
    let rules = RuleSet::bundled();
    let of = |text: &str| {
        let evidence = Evidence::new(text.lines(), "✳ Colours", None);
        let verdict = evaluate_unhurried(&rules, &evidence);
        let deadline = Deadline::after(UNHURRIED);
        recap(&rules, &verdict, &evidence, &HashSet::new(), &deadline).unwrap()
    };
    let at = |size: &str| sizes(ONE).find(|(is, _)| *is == size).unwrap().1;
    let whole = "Which colour do you prefer, red or blue?";
    for size in ["100x50", "48x50", "48x8"] {
        assert_eq!(of(at(size)), (whole.to_owned(), true), "{size}");
    }
    assert_eq!(of(at("34x50")), ("red or blue?".to_owned(), true));
    // An answer or its description that asks is not the question.
    let asks = at("100x50").replace("You prefer Blue.", "Do you prefer Blue?");
    assert_eq!(of(&asks), (whole.to_owned(), true));
    // The last page of several asks nothing: the title.
    let submit = sizes(DIALOGS[2].1).next().unwrap().1;
    assert_eq!(of(submit), ("✳ Colours".to_owned(), false));
}

/// A transcript shows the dialog, such as a session that works on these very screens: whole or its
/// rows alone, as a reply, a file's rows or a person's words. The prompt box below it ends in a rule.
#[test]
fn quoted_above_a_prompt_box_it_is_no_wait() {
    for (name, size, text) in recorded() {
        let shown = dialog(text);
        let below_its_rule = shown.split_once('\n').unwrap().1;
        for quote in [
            format!("⏺ It draws:\n{shown}"),
            format!("⏺ It draws:\n{below_its_rule}"),
            format!("❯ {below_its_rule}"),
        ] {
            let screen = format!("{quote}\n{}", boxed());
            assert_eq!(state(&screen), IDLE, "{name} at {size}:\n{screen}");
        }
    }
}

/// With no prompt box below it, the quote's own `─` row is the last: what stands around the
/// dialog's words refuses it.
#[test]
fn quoted_with_a_rule_and_no_prompt_box_it_is_no_wait_unless_nothing_else_is_there() {
    for (name, size, text) in recorded() {
        let shown = dialog(text).trim_end();
        let (rule, body) = shown.split_once('\n').unwrap();
        for (what, screen) in [
            ("an answer below it", format!("{shown}\n⏺ That is all.")),
            ("a prompt below it", format!("{shown}\n❯ Go on.")),
            ("words below it", format!("{shown}\n  That is all.")),
            ("a pager's last row", format!("{shown}\n:")),
            ("a pager's end", format!("{shown}\n(END)")),
            ("words above it", format!("{rule}\n  It draws:\n{body}")),
            ("rows with numbers", numbered(shown)),
            ("rows of a diff", marked(shown, "+")),
            ("rows quoted in Markdown", marked(shown, "> ")),
        ] {
            assert_eq!(state(&screen), IDLE, "{what}, {name} at {size}:\n{screen}");
        }
        // The one that passes: its rows alone, to the screen's end. No rule can tell it.
        let waits = Target::NeedsInput(Reason::Question);
        assert_eq!(state(&format!("$ cat one.txt\n{shown}\n")), waits);
    }
}

/// `text` as a file's rows, each with its number.
pub(super) fn numbered(text: &str) -> String {
    let rows = text.lines().enumerate();
    let rows: Vec<String> = rows
        .map(|(n, row)| format!("{:>6}\t{row}", n + 1))
        .collect();
    rows.join("\n")
}

pub(super) fn marked(text: &str, mark: &str) -> String {
    let rows: Vec<String> = text.lines().map(|row| format!("{mark}{row}")).collect();
    rows.join("\n")
}

#[test]
fn the_dialog_with_a_part_missing_is_no_question() {
    for (name, size, text) in recorded() {
        for (part, without) in [
            ("its header", text.replace("\n  Ask", "\n  Asked")),
            ("its option at the cursor", text.replace("  ❯ ", "    ")),
            ("its footer", text.replace("esc to", "press esc to")),
        ] {
            assert_ne!(without, text, "{name} at {size} has {part}");
            assert_eq!(state(&without), IDLE, "without {part}, {name} at {size}");
        }
    }
}

/// The viewer over a transcript that shows the dialog: its footer is below a rule of its own.
#[test]
fn a_viewer_over_a_quote_of_it_holds() {
    let viewer = include_str!("../screens/transcript-viewer.txt").replace("dialog waiting · ", "");
    let footer = &viewer[viewer.rfind("────").unwrap()..];
    for (name, size, text) in recorded() {
        let screen = redrawn(&format!("{text}\n{}", dialog(footer.trim_start())), 100);
        assert_eq!(state(&screen), Target::Hold, "{name} at {size}:\n{screen}");
    }
}
