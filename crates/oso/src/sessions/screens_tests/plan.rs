//! The plan approval as Claude Code 2.1.358 draws it (ADR 0121, "The plan approval's new dialog, as
//! amended"), recorded at each size.
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window and no terminal.
//!
//! `screens/plan-ready.txt` is as the files of `screens/ask/`. Its plan and that plan's file have
//! other words of the same length than were recorded: with "plan" in them, the old rule passed.

use super::ask::{boxed, dialog, marked, numbered, sizes, state};
use super::{IDLE, redrawn};
use crate::sessions::engine::evaluate_unhurried;
use crate::sessions::rules::RuleSet;
use crate::sessions::screen::Evidence;
use crate::sessions::state::{Reason, Target};

pub(super) const PLAN: &str = include_str!("../screens/plan-ready.txt");
const WAITS: Target = Target::NeedsInput(Reason::Plan);

#[test]
fn a_plan_needs_input_at_every_recorded_size() {
    let rules = RuleSet::bundled();
    for (size, text) in sizes(PLAN) {
        let evidence = Evidence::new(text.lines(), "✳ Claude Code", None);
        let verdict = evaluate_unhurried(&rules, &evidence);
        assert_eq!(verdict.target, WAITS, "at {size}:\n{text}");
        assert_eq!(verdict.by.unwrap().name, "plan-ready", "at {size}");
    }
    assert_eq!(sizes(PLAN).count(), 14, "10 widths and 4 low panes");
}

#[test]
fn it_needs_input_with_the_cursor_on_any_option() {
    for (size, text) in sizes(PLAN).filter(|(_, text)| text.contains("3. Tell")) {
        for option in ["2. Yes", "3. Tell"] {
            let moved = text.replace("❯ 1.", "  1.");
            let moved = moved.replace(&format!("  {option}"), &format!("❯ {option}"));
            assert_ne!(moved, text);
            assert_eq!(state(&moved), WAITS, "{option} at {size}:\n{moved}");
        }
    }
}

/// Whole, its part below the rule, or as a person's words, above the prompt box.
#[test]
fn quoted_above_a_prompt_box_it_is_no_wait() {
    for (size, text) in sizes(PLAN) {
        let below_its_rule = dialog(text).split_once('\n').unwrap().1;
        for quote in [
            format!("⏺ It draws:\n{text}"),
            format!("⏺ It draws:\n{below_its_rule}"),
            format!("❯ {below_its_rule}"),
        ] {
            let screen = format!("{quote}\n{}", boxed());
            assert_eq!(state(&screen), IDLE, "at {size}:\n{screen}");
        }
    }
}

#[test]
fn quoted_with_its_rule_and_no_prompt_box_it_is_no_wait_unless_nothing_else_is_there() {
    for (size, text) in sizes(PLAN) {
        let shown = text.trim_end();
        let (above, below) = shown.split_at(shown.len() - dialog(shown).len());
        let (rule, body) = below.split_once('\n').unwrap();
        for (what, screen) in [
            ("an answer below it", format!("{shown}\n⏺ That is all.")),
            ("a prompt below it", format!("{shown}\n❯ Go on.")),
            ("words below it", format!("{shown}\n  That is all.")),
            ("a pager's last row", format!("{shown}\n:")),
            ("a pager's end", format!("{shown}\n(END)")),
            (
                "words above it",
                format!("{above}{rule}\n  It asks:\n{body}"),
            ),
            ("rows with numbers", numbered(shown)),
            ("rows of a diff", marked(shown, "+")),
            ("rows quoted in Markdown", marked(shown, "> ")),
        ] {
            assert_eq!(state(&screen), IDLE, "{what}, at {size}:\n{screen}");
        }
        // The one that passes: its rows alone, to the screen's end. No rule can tell it.
        assert_eq!(state(&format!("$ cat plan.txt\n{shown}\n")), WAITS);
    }
}

#[test]
fn the_dialog_with_a_part_missing_is_no_plan() {
    for (size, text) in sizes(PLAN) {
        for (part, without) in [
            ("its question", text.replace("Would you", "Should we")),
            ("its option at the cursor", text.replace("  ❯ ", "    ")),
            ("its footer", text.replace("· esc", "· press esc")),
        ] {
            if part == "its footer" && !text.contains("esc") {
                continue;
            }
            assert_ne!(without, text, "{size} has {part}");
            assert_eq!(state(&without), IDLE, "without {part}, at {size}");
        }
    }
}

/// A reply that asks the same in its own words, with a numbered list, has the prompt box below it.
/// Without one, more than one option and no footer is no low pane's dialog.
#[test]
fn a_reply_that_asks_so_is_no_plan() {
    let asks = "   Would you like to proceed?\n   ❯ 1. Yes\n     2. No";
    let rule = "─".repeat(100);
    assert_eq!(state(&format!("⏺ Done.\n{rule}\n{asks}\n")), IDLE);
    let screen = format!("⏺ Done.\n{rule}\n{asks}\n{}", boxed());
    assert_eq!(state(&screen), IDLE);
}

/// In a low pane one option is shown, right below the question.
#[test]
fn without_a_footer_only_the_question_and_its_option_are_a_plan() {
    let low = sizes(PLAN).find(|(size, _)| *size == "48x8").unwrap().1;
    assert_eq!(state(low), WAITS);
    let two = low.replace("   ❯ 1. Yes", "     1. Yes?\n   ❯ 2. No, or");
    assert_ne!(two, low);
    assert_eq!(state(&two), IDLE, "{two}");
}

#[test]
fn a_viewer_over_a_quote_of_it_holds() {
    let viewer = include_str!("../screens/transcript-viewer.txt").replace("dialog waiting · ", "");
    let footer = &viewer[viewer.rfind("────").unwrap()..];
    let footer = redrawn(&viewer[viewer.len() - footer.len()..], 100);
    for (size, text) in sizes(PLAN) {
        let rule = "─".repeat(100);
        let screen = format!("{text}\n{rule}\n{}", footer.trim_start_matches(['─', '\n']));
        assert_eq!(state(&screen), Target::Hold, "at {size}:\n{screen}");
    }
}
