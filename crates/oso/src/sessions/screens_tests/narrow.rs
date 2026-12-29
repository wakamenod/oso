//! The permission dialogs and the transcript viewer over one, as Claude Code 2.1.358 draws them at
//! each width (ADR 0121, "Permissions and the viewer in a narrow pane, as amended").
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window and no terminal.
//!
//! The files are as those of `screens/ask/`.

use std::collections::HashSet;

use super::IDLE;
use super::ask::{boxed, dialog, marked, numbered, sizes, state};
use crate::sessions::engine::{UNHURRIED, evaluate_unhurried};
use crate::sessions::recap::recap;
use crate::sessions::rules::{Deadline, RuleSet};
use crate::sessions::screen::Evidence;
use crate::sessions::state::{Reason, Target};

const WRITE: &str = include_str!("../screens/permission/write.txt");
const VIEWER: &str = include_str!("../screens/viewer-dialog.txt");
const IDLE_VIEWER: &str = include_str!("../screens/viewer-idle.txt");
const PERMISSIONS: [(&str, &str); 2] = [
    ("bash", include_str!("../screens/permission/bash.txt")),
    ("write", WRITE),
];
const PERMISSION: Target = Target::NeedsInput(Reason::Permission);
const DIALOG: Target = Target::NeedsInput(Reason::Dialog);

fn permissions() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    (PERMISSIONS.into_iter())
        .flat_map(|(name, file)| sizes(file).map(move |(size, text)| (name, size, text)))
}

/// Every recorded screen: its name, size and rows.
pub(super) fn recorded() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    let idle = sizes(IDLE_VIEWER).map(|(size, text)| ("idle viewer", size, text));
    let viewer = sizes(VIEWER).map(|(size, text)| ("viewer", size, text));
    permissions().chain(viewer).chain(idle)
}

/// Whether a permission's question is wrapped: only then does its rule look at the footer's place.
fn wrapped(text: &str) -> bool {
    !(text.lines()).any(|row| row.starts_with(" Do you want to") && row.ends_with('?'))
}

#[test]
fn a_permission_needs_input_at_every_recorded_size() {
    for (name, size, text) in permissions() {
        assert_eq!(state(text), PERMISSION, "{name} at {size}:\n{text}");
    }
    assert_eq!(
        permissions().count(),
        22,
        "9 widths of each and 2 low panes"
    );
    assert!(permissions().filter(|(_, _, text)| wrapped(text)).count() >= 8);
}

#[test]
fn a_permissions_recap_is_its_question_also_when_it_wraps() {
    let rules = RuleSet::bundled();
    for size in ["100x50", "48x50", "40x50"] {
        let text = sizes(WRITE).find(|(is, _)| *is == size).unwrap().1;
        let evidence = Evidence::new(text.lines(), "✳ Files", None);
        let verdict = evaluate_unhurried(&rules, &evidence);
        let deadline = Deadline::after(UNHURRIED);
        let said = recap(&rules, &verdict, &evidence, &HashSet::new(), &deadline).unwrap();
        let asks = "Do you want to create a_module_with_a_long_name_tests.rs?";
        assert_eq!(said, (asks.to_owned(), true), "{size}");
    }
}

#[test]
fn a_viewer_over_a_dialog_needs_input_at_every_recorded_width() {
    for (size, text) in sizes(VIEWER) {
        assert_eq!(state(text), DIALOG, "at {size}:\n{text}");
    }
    assert_eq!(sizes(VIEWER).count(), 13);
}

#[test]
fn a_viewer_with_nothing_waiting_holds_at_every_recorded_width() {
    for (size, text) in sizes(IDLE_VIEWER) {
        assert_eq!(state(text), Target::Hold, "at {size}:\n{text}");
    }
    assert_eq!(sizes(IDLE_VIEWER).count(), 13);
}

/// The viewer's footer cut after each of its characters, from a pane of about 20 columns on.
#[test]
fn a_viewers_footer_is_known_wherever_it_is_cut() {
    let whole =
        "  dialog waiting · Showing detailed transcript · ctrl+o to toggle · ? for shortcuts";
    let alone = whole.replace("dialog waiting · ", "");
    let rule = "─".repeat(20);
    for (footer, from, end, target) in [
        (whole, 19, "…", DIALOG),
        (&*alone, 11, "…verbose", Target::Hold),
    ] {
        for kept in from..footer.chars().count() {
            let cut: String = footer.chars().take(kept).collect();
            let screen = format!("⏺ Done.\n{rule}\n{cut}{end}\n");
            assert_eq!(state(&screen), target, "{cut:?}");
        }
    }
}

/// Whole, its part below the rule, or as a person's words, above the prompt box.
#[test]
fn quoted_above_a_prompt_box_they_are_no_wait() {
    for (name, size, text) in recorded() {
        let below_its_rule = dialog(text).split_once('\n').unwrap().1;
        for quote in [
            format!("⏺ It draws:\n{text}"),
            format!("⏺ It draws:\n{below_its_rule}"),
            format!("❯ {below_its_rule}"),
        ] {
            let screen = format!("{quote}\n{}", boxed());
            assert_eq!(state(&screen), IDLE, "{name} at {size}:\n{screen}");
        }
    }
}

/// With a rule and no prompt box. A permission whose question is on one row is left out: its rule
/// takes such quotes since before, as it does not look where the footer stands.
#[test]
fn quoted_with_a_rule_and_no_prompt_box_what_is_new_is_no_wait_with_other_rows() {
    let new = recorded().filter(|(name, _, text)| match *name {
        "viewer" | "idle viewer" => !text.contains("ctrl+o "),
        _ => wrapped(text),
    });
    let mut seen = 0;
    for (name, size, text) in new {
        let shown = text.trim_end();
        let (above, below) = shown.split_at(shown.len() - dialog(shown).len());
        let (rule, body) = below.split_once('\n').unwrap();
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
        if name.contains("viewer") {
            let screen = format!("{above}{rule}\n  It says:\n{body}");
            assert_eq!(state(&screen), IDLE, "words above, at {size}");
        }
        seen += 1;
    }
    assert!(seen >= 14, "{seen}");
}

#[test]
fn a_cut_row_with_other_words_is_no_viewer() {
    let rule = "─".repeat(40);
    for row in [
        "  dialog waiting · Reading the file…",
        "  dialog waiting · Showing the diff of a…",
        "  a dialog waiting · Showing detailed…",
        "  dialog waiting for you…",
        "  Showing detailed results…verbose",
        "  Showing the details…verbose",
        "  Showing detailed transcript…",
        "  Showing detailed transcript…verbosity",
        "⏺ Showing detailed transcript…verbose",
    ] {
        let screen = format!("⏺ Done.\n{rule}\n{row}\n");
        assert_eq!(state(&screen), IDLE, "{row}");
    }
}
