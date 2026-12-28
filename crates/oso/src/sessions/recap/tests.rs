//! The recaps of the bundled rules over the recorded screens, the title they fall back to, and
//! how a recap is cleaned and cut.
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window and no terminal.

use std::collections::HashSet;
use std::time::Duration;

use super::{MAX_CHARS, clean, recap, without_spinner};
use crate::sessions::engine::{UNHURRIED, evaluate_unhurried};
use crate::sessions::rules::{Deadline, RuleSet};
use crate::sessions::screen::Evidence;

const TITLE: &str = "✳ Date to now.txt";

/// The recap of a recorded screen, under the bundled rules.
fn of(text: &str) -> Option<String> {
    let rules = RuleSet::bundled();
    let evidence = Evidence::new(text.lines(), TITLE, None);
    let verdict = evaluate_unhurried(&rules, &evidence);
    let deadline = Deadline::after(UNHURRIED);
    recap(&rules, &verdict, &evidence, &HashSet::new(), &deadline).map(|(recap, _)| recap)
}

#[test]
fn a_dialog_is_recapped_by_its_question() {
    let cases = [
        (
            include_str!("../screens/permission-bash.txt"),
            "Do you want to proceed?",
        ),
        (
            include_str!("../screens/question.txt"),
            "Which colour do you prefer, red or blue?",
        ),
        (
            include_str!("../screens/plan-approval.txt"),
            "Plan: append \"bye\" to README.md",
        ),
        (
            include_str!("../screens/mcp-approval.txt"),
            "New MCP server found in this project: tracker",
        ),
        (
            include_str!("../screens/mcp-approval-many.txt"),
            "2 new MCP servers found in this project",
        ),
        (
            include_str!("../screens/onboarding-theme.txt"),
            "Choose the text style that looks best with your terminal",
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(of(text).as_deref(), Some(expected));
    }
    let elicitation = "\
────────────────────────
 MCP server \"tracker\" requests your input
 ❯ Accept
   Decline
 Esc to cancel
";
    assert_eq!(
        of(elicitation).as_deref(),
        Some("MCP server \"tracker\" requests your input")
    );
}

#[test]
fn a_wrapped_question_whose_first_words_are_known_is_recapped_whole() {
    let permission = include_str!("../screens/permission-bash.txt").replace(
        " Do you want to proceed?",
        " Do you want to make\n this edit to\n the_file.rs?",
    );
    assert_eq!(
        of(&permission).as_deref(),
        Some("Do you want to make this edit to the_file.rs?")
    );
    let elicitation = "\
────────────────────────
 MCP server \"tracker\"
 requests your
 input
 ❯ Accept
   Decline
 Esc to cancel
";
    assert_eq!(
        of(elicitation).as_deref(),
        Some("MCP server \"tracker\" requests your input")
    );
    // A question of no known words shows its last row, as nothing tells its first.
    let question = include_str!("../screens/question.txt").replace("prefer, red", "prefer,\nred");
    assert_eq!(of(&question).as_deref(), Some("red or blue?"));
}

#[test]
fn a_line_that_matches_alone_comes_before_a_lower_one_put_together() {
    let text = "do you want to go?\nx\ndo you want\nto stay?";
    let pattern = regex::Regex::new(r"^(do you want to .*\?)$").unwrap();
    let recap = super::Recap::new(pattern, crate::sessions::screen::Region::Bottom(40));
    let found = |text| recap.find(text, &Deadline::after(UNHURRIED)).unwrap();
    assert_eq!(found(text).as_deref(), Some("do you want to go?"));
    let four = "do you\nwant to\ngo\nnow?";
    assert_eq!(found(four).as_deref(), Some("do you want to go now?"));
    assert_eq!(found("do you\nwant\nto\ngo\nnow?"), None, "five rows");
}

#[test]
fn a_turn_is_recapped_by_its_title_never_by_its_status_lines_word() {
    // The status line's word means nothing (ADR 0131), whichever working rule matched.
    let working = include_str!("../screens/working.txt");
    assert_eq!(of(working).as_deref(), Some(TITLE));
    let planning = include_str!("../screens/working-plan-mode.txt");
    assert_eq!(of(planning).as_deref(), Some(TITLE));
    let footless = working.replace("· esc to interrupt", "");
    assert_eq!(of(&footless).as_deref(), Some(TITLE));
}

#[test]
fn otherwise_the_title_and_a_held_screen_keeps_the_last_recap() {
    for text in [
        include_str!("../screens/done.txt"),
        include_str!("../screens/start-trust.txt"),
        include_str!("../screens/transcript-viewer.txt"),
    ] {
        assert_eq!(of(text).as_deref(), Some(TITLE));
    }
    assert_eq!(of(include_str!("../screens/help.txt")), None, "hold");
}

#[test]
fn a_late_recap_keeps_the_last_one() {
    let rules = RuleSet::bundled();
    let screen = include_str!("../screens/permission-bash.txt");
    let evidence = Evidence::new(screen.lines(), TITLE, None);
    let verdict = evaluate_unhurried(&rules, &evidence);
    let late = Deadline::after(Duration::ZERO);
    assert_eq!(
        recap(&rules, &verdict, &evidence, &HashSet::new(), &late),
        None
    );
}

#[test]
fn a_recap_is_one_clean_line_cut_to_its_length() {
    assert_eq!(clean("  a \t b\u{7}c  "), "a b c");
    assert_eq!(clean("x\u{202E}cod.exe\u{2066}y\u{200F}"), "xcod.exey");
    assert_eq!(clean("\u{202E}  \u{2069}"), "");
    let fits = "a".repeat(MAX_CHARS);
    assert_eq!(clean(&fits), fits);
    let long = "é".repeat(MAX_CHARS + 1);
    let cut = clean(&long);
    assert_eq!(cut.chars().count(), MAX_CHARS);
    assert!(cut.ends_with("é…"));
    let spaced = format!("{} b", "a".repeat(MAX_CHARS - 1));
    assert_eq!(clean(&spaced), format!("{}…", "a".repeat(MAX_CHARS - 1)));
}

#[test]
fn the_titles_spinner_is_no_part_of_the_recap() {
    let rules = RuleSet::bundled();
    let deadline = Deadline::after(UNHURRIED);
    let screen = include_str!("../screens/done.txt");
    let recaps: Vec<Option<String>> = ["\u{2802} Date to now.txt", "\u{2810} Date to now.txt"]
        .into_iter()
        .map(|title| {
            let evidence = Evidence::new(screen.lines(), title, None);
            let verdict = evaluate_unhurried(&rules, &evidence);
            recap(&rules, &verdict, &evidence, &HashSet::new(), &deadline).map(|(recap, _)| recap)
        })
        .collect();
    let done = Some("Date to now.txt".to_owned());
    assert_eq!(recaps, [done.clone(), done]);
}

/// The recap of the recorded idle screen under `title`, and the rule that set its state.
fn under_title(title: &str) -> (Option<String>, Option<String>) {
    let rules = RuleSet::bundled();
    let deadline = Deadline::after(UNHURRIED);
    let screen = include_str!("../screens/done.txt");
    let evidence = Evidence::new(screen.lines(), title, None);
    let verdict = evaluate_unhurried(&rules, &evidence);
    let by = verdict.by.as_ref().ok().map(|matched| matched.name.clone());
    (
        recap(&rules, &verdict, &evidence, &HashSet::new(), &deadline).map(|(recap, _)| recap),
        by,
    )
}

#[test]
fn the_quarter_circles_a_title_turns_are_no_part_of_the_recap() {
    // Claude Code turns its title's mark through quarter circles as well as Braille: a recap or
    // a label that kept one showed a second mark, turning beside the row's spinner.
    for frame in ['◐', '◓', '◑', '◒'] {
        let (recap, by) = under_title(&format!("{frame} Date to now.txt"));
        assert_eq!(recap.as_deref(), Some("Date to now.txt"), "{frame}");
        assert_eq!(by.as_deref(), Some("title-spinner"), "{frame}");
    }
}

#[test]
fn every_frame_the_title_spinner_rule_knows_is_taken_off() {
    // The rule and the stripping must agree: a frame that tells a turn is never shown. The
    // shapes, symbols, dingbats (`✳`, `✻`) and Braille.
    let mut known = 0;
    for frame in '\u{2500}'..='\u{28FF}' {
        let (recap, by) = under_title(&format!("{frame} Date to now.txt"));
        if by.as_deref() == Some("title-spinner") {
            known += 1;
            assert_eq!(
                recap.as_deref(),
                Some("Date to now.txt"),
                "U+{:04X}",
                frame as u32
            );
        }
    }
    assert_eq!(known, 256 + 4, "Braille and the quarter circles");
}

#[test]
fn a_run_of_frames_and_its_blanks_go_and_a_name_stays() {
    assert_eq!(
        without_spinner("\u{2802} \u{25D0} Fix the tests"),
        "Fix the tests"
    );
    assert_eq!(without_spinner("\u{2810}\u{2800}Fix"), "Fix");
    assert_eq!(without_spinner("\u{25D1}"), "");
    // A title that starts with no frame is kept whole: its own marks, blanks and all.
    for kept in [
        "Fix ◐ half",
        "✳ Claude Code",
        "○ idle",
        " ◐ indented",
        "◔ quarter",
    ] {
        assert_eq!(without_spinner(kept), kept);
    }
}

#[test]
fn only_a_dialogs_own_recap_is_its_question_never_the_title() {
    let asked = |text: &str| {
        let rules = RuleSet::bundled();
        let evidence = Evidence::new(text.lines(), TITLE, None);
        let verdict = evaluate_unhurried(&rules, &evidence);
        let deadline = Deadline::after(UNHURRIED);
        recap(&rules, &verdict, &evidence, &HashSet::new(), &deadline)
    };
    let question = |text| asked(text).filter(|(_, asked)| *asked).map(|(q, _)| q);
    assert_eq!(
        question(include_str!("../screens/permission-bash.txt")).as_deref(),
        Some("Do you want to proceed?")
    );
    assert_eq!(
        question(include_str!("../screens/mcp-approval.txt")).as_deref(),
        Some("New MCP server found in this project: tracker")
    );
    // A dialog whose rule finds no question falls back to the title, which is no question.
    let trust = asked(include_str!("../screens/start-trust.txt"));
    assert_eq!(trust, Some((TITLE.to_owned(), false)));
    // Nor is a working or idle screen's title, nor an unknown screen's.
    for text in [
        include_str!("../screens/working.txt"),
        include_str!("../screens/idle-start.txt"),
        "Press any key to go on",
    ] {
        assert!(asked(text).is_some_and(|(_, asked)| !asked), "{text}");
    }
}
