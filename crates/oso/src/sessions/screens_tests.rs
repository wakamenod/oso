//! The bundled rules against screens recorded from Claude Code's TUI (ADR 0121): each must give
//! the state the TUI was in. When a rule changes for a new TUI, its screens are added here.
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window and no terminal.
//!
//! The screens were recorded from Claude Code 2.1.322 in a terminal 100 columns by 32 rows, and
//! scrubbed of paths, names, account details and the time of day. The version, the model names
//! and the banners no rule reads are placeholders or cut, and two screens are cut to the rows
//! their rules read. Its title stayed `✳ …` throughout, so the title's spinner is not what
//! these screens are told by.
//!
//! The startup screens `mcp-approval`, `mcp-approval-many` and `onboarding-theme` were recorded
//! from Claude Code 2.1.346 in a terminal 100 columns by 40 rows, with a scratch configuration
//! directory, scrubbed the same way; the servers' names are placeholders.

use super::engine::evaluate_unhurried;
use super::rules::RuleSet;
use super::screen::Evidence;
use super::state::{Reason, Target};

/// The question dialog as Claude Code 2.1.358 draws it.
mod ask;
/// Permissions taller than their pane, as Claude Code 2.1.358 draws them.
mod cut;
/// The permission dialogs and the transcript viewer as Claude Code 2.1.358 draws them.
mod narrow;
/// The plan approval as Claude Code 2.1.358 draws it.
mod plan;
/// The views help, model, resume and config as Claude Code 2.1.358 draws them.
mod views;
mod words;

const IDLE: Target = Target::Idle { visible: false };

/// Each screen, its title, the verdict it must give and the rule that gives it.
const SCREENS: &[(&str, &str, &str, Target, &str)] = &[
    (
        "start-trust",
        include_str!("screens/start-trust.txt"),
        "",
        Target::NeedsInput(Reason::Dialog),
        "confirm-dialog",
    ),
    (
        "idle-start",
        include_str!("screens/idle-start.txt"),
        "✳ Claude Code",
        IDLE,
        "prompt",
    ),
    (
        "slash-menu",
        include_str!("screens/slash-menu.txt"),
        "✳ Claude Code",
        IDLE,
        "prompt",
    ),
    (
        "help",
        include_str!("screens/help.txt"),
        "✳ Claude Code",
        Target::Hold,
        "help",
    ),
    (
        "model-picker",
        include_str!("screens/model-picker.txt"),
        "✳ Claude Code",
        Target::Hold,
        "model-picker",
    ),
    (
        "resume-picker",
        include_str!("screens/resume-picker.txt"),
        "✳ Claude Code",
        Target::Hold,
        "resume-picker",
    ),
    (
        "config",
        include_str!("screens/config.txt"),
        "✳ Claude Code",
        Target::Hold,
        "config",
    ),
    // Recorded with a dialog open behind the viewer, as its footer says: the viewer hides the
    // dialog but not that one waits, so the session needs input, for a dialog it cannot name.
    (
        "transcript-viewer",
        include_str!("screens/transcript-viewer.txt"),
        "✳ Claude Code",
        Target::NeedsInput(Reason::Dialog),
        "transcript-viewer-dialog",
    ),
    (
        "working",
        include_str!("screens/working.txt"),
        "✳ Date to now.txt",
        Target::Working,
        "interrupt-footer",
    ),
    (
        "working-plan-mode",
        include_str!("screens/working-plan-mode.txt"),
        "✳ Date to now.txt",
        Target::Working,
        "interrupt-footer",
    ),
    (
        "permission-bash",
        include_str!("screens/permission-bash.txt"),
        "✳ Date to now.txt",
        Target::NeedsInput(Reason::Permission),
        "permission",
    ),
    (
        "done",
        include_str!("screens/done.txt"),
        "✳ Date to now.txt",
        IDLE,
        "prompt",
    ),
    (
        "question",
        include_str!("screens/question.txt"),
        "✳ Date to now.txt",
        Target::NeedsInput(Reason::Question),
        "question",
    ),
    (
        "question-cancelled",
        include_str!("screens/question-cancelled.txt"),
        "✳ Date to now.txt",
        IDLE,
        "prompt",
    ),
    (
        "plan-approval",
        include_str!("screens/plan-approval.txt"),
        "✳ Date to now.txt",
        Target::NeedsInput(Reason::Plan),
        "plan-approval",
    ),
    (
        "plan-cancelled",
        include_str!("screens/plan-cancelled.txt"),
        "✳ Date to now.txt",
        IDLE,
        "prompt",
    ),
    // A session started with `--name`, whose prompt box's top rule ends with that name, after a
    // message from another session started a turn that ended.
    (
        "message",
        include_str!("screens/message.txt"),
        "✳ Fixture ping",
        IDLE,
        "prompt",
    ),
    // Before the first prompt, which waits behind each of these.
    (
        "mcp-approval",
        include_str!("screens/mcp-approval.txt"),
        "",
        Target::NeedsInput(Reason::Dialog),
        "mcp-server-approval",
    ),
    (
        "mcp-approval-many",
        include_str!("screens/mcp-approval-many.txt"),
        "",
        Target::NeedsInput(Reason::Dialog),
        "mcp-server-approval",
    ),
    (
        "onboarding-theme",
        include_str!("screens/onboarding-theme.txt"),
        "",
        Target::NeedsInput(Reason::Dialog),
        "onboarding-theme",
    ),
];

#[test]
fn each_recorded_screen_gives_its_state() {
    let rules = RuleSet::bundled();
    for &(name, text, title, target, rule) in SCREENS {
        let evidence = Evidence::new(text.lines(), title, None);
        let verdict = evaluate_unhurried(&rules, &evidence);
        assert_eq!(verdict.target, target, "{name}");
        let matched = verdict.by.unwrap_or_else(|why| panic!("{name}: {why:?}"));
        assert_eq!(matched.name, rule, "{name}");
    }
}

#[test]
fn the_working_screen_is_told_by_its_status_line_without_its_footer() {
    let rules = RuleSet::bundled();
    let text = include_str!("screens/working.txt").replace("· esc to interrupt", "");
    let verdict = evaluate_unhurried(&rules, &Evidence::from_text(&text));
    assert_eq!(verdict.target, Target::Working);
    assert_eq!(verdict.by.unwrap().name, "status-line");
}

#[test]
fn the_title_spinner_and_progress_tell_work_and_its_end() {
    let rules = RuleSet::bundled();
    let spinning = Evidence::new(std::iter::empty(), "⠂ Claude Code", None);
    assert_eq!(
        evaluate_unhurried(&rules, &spinning).target,
        Target::Working
    );
    let progress = |state, value| {
        let progress = super::screen::Progress::new(state, value);
        evaluate_unhurried(
            &rules,
            &Evidence::new(std::iter::empty(), "✳ Claude Code", progress),
        )
        .target
    };
    assert_eq!(progress(3, None), Target::Working);
    assert_eq!(progress(1, Some(20)), Target::Working);
    assert_eq!(progress(0, None), Target::Idle { visible: true });
}

#[test]
fn an_mcp_elicitation_needs_input() {
    // Written from the dialog's documented shape, not recorded: no server here asks for input.
    let text = "\
────────────────────────
 MCP server \"tracker\" requests your input
 Project name: _
 ❯ Accept
   Decline
 Esc to cancel
";
    let verdict = evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(text));
    assert_eq!(verdict.target, Target::NeedsInput(Reason::Elicitation));
}

#[test]
fn an_unknown_prompt_is_idle_never_needs_input() {
    let text = "\
────────────────────────
 Do you trust this new widget?
 ❯ 1. Sure
   2. Nope
";
    let verdict = evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(text));
    assert_eq!(verdict.target, Target::Idle { visible: false });
    assert!(verdict.by.is_err());
}

#[test]
fn the_transcript_viewer_with_no_dialog_behind_it_holds() {
    let text = include_str!("screens/transcript-viewer.txt").replace("dialog waiting · ", "");
    let verdict = evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(&text));
    assert_eq!(verdict.target, Target::Hold);
    assert_eq!(verdict.by.unwrap().name, "transcript-viewer");
}

#[test]
fn a_dialog_that_quotes_the_viewers_footer_is_still_the_dialog() {
    // What the agent wrote, in the dialog's last rows, is not the viewer's footer.
    let text = include_str!("screens/permission-bash.txt").replace(
        " Esc to cancel · Tab to amend",
        " Showing detailed transcript · ctrl+o to toggle\n Esc to cancel · Tab to amend",
    );
    let text = text.replace(
        " date > now.txt",
        " echo 'dialog waiting · Showing detailed transcript · ctrl+o'",
    );
    let verdict = evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(&text));
    assert_eq!(verdict.target, Target::NeedsInput(Reason::Permission));
    assert_eq!(verdict.by.unwrap().name, "permission");
}

#[test]
fn dialog_text_with_no_rule_row_above_it_is_no_dialog() {
    // Model output that looks like a dialog, with no prompt box on the screen.
    let text = "\
 Do you want to proceed?
 ❯ 1. Yes
   2. No
 Enter to confirm · Esc to cancel
 Esc to cancel · Tab to amend
";
    let verdict = evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(text));
    assert!(
        !matches!(verdict.target, Target::NeedsInput(_)),
        "{:?}",
        verdict.target
    );
}

#[test]
fn an_unknown_dialog_with_an_esc_footer_is_idle_never_held() {
    // With no prompt box on the screen, so that no dialog rule reads it either.
    let text = "\
 Do you trust this new widget?
 ❯ 1. Sure
   2. Nope
 Enter to confirm · Esc to cancel
";
    let verdict = evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(text));
    assert_eq!(verdict.target, IDLE, "{:?}", verdict.by);
    let reworded = include_str!("screens/question.txt").replace(
        "Enter to select · ↑/↓ to navigate · Esc to cancel",
        "Press enter to pick · Esc to cancel",
    );
    let verdict = evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(&reworded));
    assert!(
        matches!(verdict.target, Target::Idle { .. }),
        "{:?}",
        verdict
    );
}

#[test]
fn every_bundled_needs_input_rule_outranks_every_hold_rule() {
    let rules = RuleSet::bundled();
    let lowest_need = rules
        .rules()
        .iter()
        .filter(|rule| matches!(rule.target, Target::NeedsInput(_)))
        .map(|rule| rule.priority)
        .min()
        .unwrap();
    for rule in rules.rules() {
        if rule.target == Target::Hold {
            assert!(rule.priority < lowest_need, "{} ranks too high", rule.name);
        }
    }
}

#[test]
fn a_confirm_dialog_that_rejects_with_esc_needs_input() {
    // A dialog no rule of its own knows, with the footer of one server's approval.
    let text = include_str!("screens/mcp-approval.txt").replace(
        "New MCP server found in this project: tracker",
        "Use the widget?",
    );
    let verdict = evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(&text));
    assert_eq!(verdict.target, Target::NeedsInput(Reason::Dialog));
    assert_eq!(verdict.by.unwrap().name, "confirm-dialog");
}

#[test]
fn the_theme_pickers_lines_under_a_prompt_box_are_no_dialog() {
    // A model that quotes the picker, in a running TUI, whose prompt box draws rules.
    let picker = include_str!("screens/onboarding-theme.txt");
    let text = format!("{picker}\n{}", include_str!("screens/idle-start.txt"));
    let verdict = evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(&text));
    assert!(
        !matches!(verdict.target, Target::NeedsInput(_)),
        "{:?}",
        verdict.by
    );
}

/// The widths the screens are redrawn at: 100, as recorded, down to less than any pane is.
const WIDTHS: std::ops::RangeInclusive<usize> = 20..=100;

/// The waits whose rules still need a whole row, so that a narrow pane may hide them: startup
/// screens all, which need input (startup) after 20 s without a rule. Widened, their rules would
/// take more quotes for a dialog.
const WHOLE_ROWS: &[&str] = &["mcp-approval", "mcp-approval-many", "onboarding-theme"];

/// `text` as a pane `width` columns wide may show it: rules cut, and other rows wrapped between
/// words with their indent kept. It is a model: the one footer recorded wrapped is
/// `resume-picker`'s, and no narrow pane was recorded.
fn redrawn(text: &str, width: usize) -> String {
    let columns = |text: &str| text.chars().count();
    let mut out = String::new();
    for row in text.lines() {
        let indent = &row[..row.len() - row.trim_start().len()];
        if columns(row) <= width {
            out.push_str(row);
        } else if row.trim_start().starts_with(['─', '╌']) {
            out.extend(row.chars().take(width));
        } else {
            out.push_str(indent);
            let mut used = columns(indent);
            for (n, word) in row.split_whitespace().enumerate() {
                if n > 0 && used + 1 + columns(word) > width {
                    out.push('\n');
                    out.push_str(indent);
                    used = columns(indent);
                } else if n > 0 {
                    out.push(' ');
                    used += 1;
                }
                out.push_str(word);
                used += columns(word);
            }
        }
        out.push('\n');
    }
    out
}

/// The recorded screens that wait, but for [`WHOLE_ROWS`], and some made from them: footers and a
/// question of other lengths.
fn waits() -> Vec<(&'static str, String, Target)> {
    let question = include_str!("screens/question.txt");
    let keys = "↑/↓ to navigate";
    let permission = include_str!("screens/permission-bash.txt");
    let recorded = SCREENS
        .iter()
        .filter(|(name, _, _, target, _)| {
            matches!(target, Target::NeedsInput(_)) && !WHOLE_ROWS.contains(name)
        })
        .map(|&(name, text, _, target, _)| (name, text.to_owned(), target));
    let made = [
        (
            "made: several questions",
            question.replace(keys, "Tab/Arrow keys to navigate"),
            Target::NeedsInput(Reason::Question),
        ),
        (
            "made: a question with notes",
            question.replace(keys, "↑/↓ to navigate · n to add notes"),
            Target::NeedsInput(Reason::Question),
        ),
        (
            "made: a select dialog",
            question.replace("Chat about this", "Something else"),
            Target::NeedsInput(Reason::Dialog),
        ),
        (
            "made: an edit of a long name",
            permission.replace(
                "Do you want to proceed?",
                "Do you want to make this edit to a_module_with_a_long_name_tests.rs?",
            ),
            Target::NeedsInput(Reason::Permission),
        ),
        (
            "made: an elicitation",
            format!(
                "{}\n MCP server \"tracker\" requests your input\n Name: _\n ❯ Accept\n   Decline\n Esc to cancel\n",
                "─".repeat(100)
            ),
            Target::NeedsInput(Reason::Elicitation),
        ),
    ];
    recorded.chain(made).collect()
}

#[test]
fn a_wait_is_seen_at_every_width() {
    let rules = RuleSet::bundled();
    for (name, text, target) in waits() {
        for width in WIDTHS {
            let shown = redrawn(&text, width);
            let verdict = evaluate_unhurried(&rules, &Evidence::from_text(&shown));
            assert_eq!(verdict.target, target, "{name} at {width}:\n{shown}");
        }
    }
}

#[test]
fn a_screen_that_waits_for_nothing_keeps_its_state_at_every_width() {
    let rules = RuleSet::bundled();
    let viewer = include_str!("screens/transcript-viewer.txt").replace("dialog waiting · ", "");
    let recorded = SCREENS
        .iter()
        .map(|&(name, text, _, target, _)| (name, text, target));
    for (name, text, target) in recorded.chain([("made: the viewer", &*viewer, Target::Hold)]) {
        if matches!(target, Target::NeedsInput(_)) {
            continue;
        }
        for width in WIDTHS {
            let shown = redrawn(text, width);
            let verdict = evaluate_unhurried(&rules, &Evidence::from_text(&shown));
            assert_eq!(
                verdict.target, target,
                "{name} at {width}: {:?}",
                verdict.by
            );
        }
    }
}

/// The views that hold the state, and a turn under way.
fn views() -> impl Iterator<Item = (&'static str, &'static str)> {
    (SCREENS.iter())
        .filter(|screen| matches!(screen.3, Target::Hold | Target::Working))
        .map(|&(name, text, ..)| (name, text))
}

#[test]
fn a_wait_whose_words_quote_a_view_is_still_the_wait_at_every_width() {
    // The view's last rows stand in the dialog, right above its own last row.
    let rules = RuleSet::bundled();
    for (view, text) in views() {
        // The rows its rule reads. More, or a row of `─`, would take the dialog's own rule's place.
        let mut footer: Vec<&str> = (text.lines())
            .filter(|row| !row.trim().is_empty() && !row.starts_with('─'))
            .collect();
        let footer = footer.split_off(footer.len() - 2).join("\n");
        for (name, dialog, target) in waits() {
            if name == "transcript-viewer" {
                continue;
            }
            let dialog = dialog.trim_end();
            let (above, last) = dialog.rsplit_once('\n').unwrap();
            let quoting = format!("{above}\n{footer}\n{last}");
            for width in WIDTHS.step_by(3) {
                let shown = redrawn(&quoting, width);
                let evidence = Evidence::from_text(&shown);
                let below = evidence.region(super::screen::Region::AfterLastRule);
                assert!(
                    !below.is_empty(),
                    "{name}, {view} at {width}: its rule is out of the rows"
                );
                let verdict = evaluate_unhurried(&rules, &evidence);
                assert_eq!(
                    verdict.target, target,
                    "{name}, {view} at {width}:\n{shown}"
                );
            }
        }
    }
}

#[test]
fn a_view_quoted_above_a_prompt_box_is_idle_at_every_width() {
    let rules = RuleSet::bundled();
    let idle = include_str!("screens/idle-start.txt");
    let boxed = &idle[idle.find("────").unwrap()..];
    for (view, text) in views().filter(|(view, _)| !view.starts_with("working")) {
        for width in WIDTHS {
            let shown = redrawn(&format!("{text}\n{boxed}"), width);
            let verdict = evaluate_unhurried(&rules, &Evidence::from_text(&shown));
            assert_eq!(verdict.target, IDLE, "{view} at {width}: {:?}", verdict.by);
        }
    }
}

#[test]
fn a_dialog_quoted_above_a_prompt_box_is_no_wait_at_any_width() {
    let rules = RuleSet::bundled();
    let idle = include_str!("screens/idle-start.txt");
    let boxed = &idle[idle.find("────").unwrap()..];
    for (name, text, _) in waits() {
        for width in WIDTHS {
            let shown = redrawn(&format!("{text}\n{boxed}"), width);
            let verdict = evaluate_unhurried(&rules, &Evidence::from_text(&shown));
            assert!(
                !matches!(verdict.target, Target::NeedsInput(_)),
                "{name} at {width}: {:?}",
                verdict.by
            );
        }
    }
}

#[test]
fn a_wrapped_footer_with_more_below_it_is_no_question() {
    let text = redrawn(include_str!("screens/question.txt"), 40);
    let text = format!("{}\n⏺ That is how it looks.\n", text.trim_end());
    let verdict = evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(&text));
    assert_eq!(verdict.target, IDLE, "{:?}", verdict.by);
}

#[test]
fn a_transcript_with_a_rule_and_the_viewers_footer_in_it_is_no_wait() {
    let rules = RuleSet::bundled();
    let footer =
        "  dialog waiting · Showing detailed transcript · ctrl+o to toggle · ctrl+e to show all";
    let rule = "─".repeat(100);
    let idle = include_str!("screens/idle-start.txt");
    let boxed = &idle[idle.find("────").unwrap()..];
    for width in WIDTHS {
        for text in [
            // The prompt box below it, words between the rule and it, and an answer after it.
            format!("⏺ The footer:\n{rule}\n{footer}\n{boxed}"),
            format!("⏺ Two parts.\n{rule}\n  The viewer says:\n{footer}\n"),
            format!("⏺ The footer:\n{rule}\n{footer}\n⏺ That is all.\n"),
        ] {
            let shown = redrawn(&text, width);
            let verdict = evaluate_unhurried(&rules, &Evidence::from_text(&shown));
            assert!(
                !matches!(verdict.target, Target::NeedsInput(_)),
                "at {width}: {:?}\n{shown}",
                verdict.by
            );
        }
    }
}
