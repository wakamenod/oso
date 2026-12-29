//! The views help, model, resume and config as Claude Code 2.1.358 draws them: an open view keeps the
//! state before it (ADR 0121, "The views of Claude Code 2.1.358, as amended").
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window and no terminal.

use super::ask::{boxed, marked, numbered, sizes, state};
use super::{IDLE, cut, narrow, plan};
use crate::sessions::engine::evaluate_unhurried;
use crate::sessions::rules::RuleSet;
use crate::sessions::screen::Evidence;
use crate::sessions::state::Target;

/// The recorded views whose first and last marks are both out of the 40 rows read.
const MISSED: [(&str, &str); 2] = [("help", "24x50"), ("config", "24x50")];

fn known() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    cut::views().filter(|(name, size, _)| !MISSED.contains(&(name, size)))
}

fn rows(text: &str) -> usize {
    text.lines().filter(|row| !row.trim().is_empty()).count()
}

#[test]
fn an_open_view_holds_at_every_recorded_size() {
    let rules = RuleSet::bundled();
    for (name, size, text) in known() {
        for title in ["✳ Claude Code", ""] {
            let verdict = evaluate_unhurried(&rules, &Evidence::new(text.lines(), title, None));
            assert_eq!(verdict.target, Target::Hold, "{name} at {size}:\n{text}");
            assert_eq!(verdict.by.unwrap().name, "open-view", "{name} at {size}");
        }
    }
    assert_eq!(known().count(), 34);
    for (name, size, text) in cut::views().filter(|(name, size, _)| MISSED.contains(&(name, size)))
    {
        assert!(rows(text) > 40, "{name} at {size}");
        assert_eq!(state(text), IDLE, "{name} at {size} is known now");
    }
}

/// The settings' footer when their list has the cursor, seen in the same recording.
#[test]
fn the_settings_hold_with_the_cursor_in_their_list_too() {
    let config = cut::views().find(|(name, size, _)| (*name, *size) == ("config", "100x50"));
    let text = config.unwrap().2.replace(
        "↓ to navigate · ↑ to switch tabs · esc to go back",
        "↑/↓ to navigate · space to toggle · / to search · esc to close",
    );
    assert!(text.contains("/ to search"));
    assert_eq!(state(&text), Target::Hold);
}

/// The TUI's title spins while a turn goes on behind the view.
#[test]
fn a_turn_behind_a_view_is_under_way() {
    let rules = RuleSet::bundled();
    for (name, size, text) in cut::views() {
        let verdict =
            evaluate_unhurried(&rules, &Evidence::new(text.lines(), "◐ Claude Code", None));
        assert_eq!(verdict.target, Target::Working, "{name} at {size}");
    }
}

#[test]
fn a_closed_or_quoted_view_does_not_hold() {
    for (name, size, text) in known() {
        let shown = text.trim_end();
        for (what, screen) in [
            (
                "above a prompt box",
                format!("⏺ It draws:\n{shown}\n{}", boxed()),
            ),
            ("an answer below", format!("{shown}\n⏺ That is all.")),
            ("a prompt below", format!("{shown}\n❯ Go on.")),
            ("rows with numbers", numbered(shown)),
            ("rows of a diff", marked(shown, "+")),
            ("rows quoted in Markdown", marked(shown, "> ")),
        ] {
            assert_eq!(state(&screen), IDLE, "{what}, {name} at {size}:\n{screen}");
        }
    }
}

#[test]
fn no_dialog_is_an_open_view() {
    let plans = sizes(plan::PLAN).map(|(size, text)| ("plan", size, text));
    let cuts = cut::recorded().filter(|(name, ..)| name.starts_with("cut"));
    for (name, size, text) in narrow::recorded().chain(plans).chain(cuts) {
        let verdict = evaluate_unhurried(&RuleSet::bundled(), &Evidence::from_text(text));
        let by = verdict.by.ok().map(|rule| rule.name.clone());
        assert_ne!(by.as_deref(), Some("open-view"), "{name} at {size}");
    }
}
