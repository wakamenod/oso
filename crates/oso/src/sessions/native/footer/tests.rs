//! A footer's words, and what it leaves out in a narrow window.
//!
//! Must not depend on: the app or how a frame is drawn.

use oso_core::minibuffer::cells_of;

use super::{Footer, SIDE, Said, Sends, Tone, warning};
use crate::sessions::driver::claude::wire::status_line::{Kind, readable};
use crate::sessions::native::sends::{Holds, Outcome, Part, SendKeys, text_of, words};

const KEY: &str = " (S-TAB to cycle)";

/// What a running process said.
fn said(mode: Option<&str>) -> Said<'_> {
    Said {
        runs: true,
        mode,
        ..Said::default()
    }
}

fn footer(mode: Option<&str>) -> Footer {
    Footer::of(said(mode), "Opus 5.5")
}

/// The footer's text at `columns`, its model at the right edge.
fn line(footer: &Footer, columns: usize) -> String {
    let parts = footer.parts(columns, KEY);
    let left = format!("{}{}{}", parts.mode, parts.strayed, parts.then);
    let gap = columns.saturating_sub(cells_of(&left) + parts.model_cells);
    format!("{left}{}{}", " ".repeat(gap), parts.model)
        .trim_end()
        .to_owned()
}

#[test]
fn each_mode_says_itself_as_the_terminal_does() {
    for (mode, tone, words) in [
        ("default", Tone::Quiet, "⏸ manual mode on"),
        ("acceptEdits", Tone::Edits, "▶▶ accept edits on"),
        ("plan", Tone::Plan, "⏸ plan mode on"),
        ("auto", Tone::Auto, "▶▶ auto mode on"),
        ("bypassPermissions", Tone::Alarm, "▶▶ bypass permissions on"),
        ("dontAsk", Tone::Alarm, "▶▶ don't ask on"),
        ("Auto", Tone::Alarm, "⚠ mode Auto"),
        ("manual", Tone::Alarm, "⚠ mode manual"),
    ] {
        let footer = footer(Some(mode));
        let parts = footer.parts(80, "");
        assert_eq!((parts.tone, parts.mode), (tone, words));
    }
    let long = footer(Some(&"x".repeat(200)));
    assert!(cells_of(long.parts(80, "").mode) <= 7 + 24);
}

#[test]
fn no_mode_said_says_nothing_and_one_that_cannot_be_shown_is_an_alarm() {
    let unknown = footer(None);
    let parts = unknown.parts(80, KEY);
    assert_eq!((parts.tone, parts.mode, parts.then), (Tone::Quiet, "", ""));
    let unshown = Said {
        unshown: true,
        strayed: true,
        ..said(None)
    };
    let unshown = Footer::of(unshown, "");
    assert_eq!(unshown.parts(80, KEY).tone, Tone::Alarm);
    assert_eq!(
        line(&unshown, 80),
        "⚠ mode not shown · set by no key here (S-TAB to cycle)"
    );
}

#[test]
fn with_no_process_it_says_the_model_alone() {
    let ended = Said {
        runs: false,
        strayed: true,
        changing: true,
        unshown: true,
        ..said(Some("auto"))
    };
    let ended = Footer::of(ended, "Opus 5.5");
    assert_eq!(ended.parts(30, KEY).tone, Tone::Quiet);
    let only = format!(
        "{}Opus 5.5",
        " ".repeat(" · set by no key here".chars().count())
    );
    assert_ne!(line(&ended, 30), only, "no word of a mode");
    assert_eq!(line(&ended, 30), format!("{}Opus 5.5", " ".repeat(22)));
}

#[test]
fn a_change_under_way_is_said_in_the_keys_place() {
    let changing = Said {
        changing: true,
        ..said(Some("plan"))
    };
    let changing = Footer::of(changing, "");
    assert_eq!(line(&changing, 80), "⏸ plan mode on (changing…)");
}

/// The key goes first, then the model, then where the mode was set; the mode's words stay whole.
#[test]
fn a_narrow_footer_leaves_out_whole_parts_and_never_the_mode() {
    let strayed = Said {
        strayed: true,
        ..said(Some("auto"))
    };
    for model in ["Opus 5.5 high", &"m".repeat(200)] {
        let footer = Footer::of(strayed, model);
        let mut seen = Vec::new();
        for columns in (0..120).rev() {
            let parts = footer.parts(columns, KEY);
            assert_eq!(parts.mode, "▶▶ auto mode on");
            let kept = (
                !parts.then.is_empty(),
                !parts.model.is_empty(),
                !parts.strayed.is_empty(),
            );
            let left = cells_of(parts.mode) + cells_of(parts.strayed) + cells_of(parts.then);
            let none = kept == (false, false, false);
            assert!(left + parts.model_cells <= columns || none, "{columns}");
            // Where it was set is there wherever the mode and it fit, whatever the model is.
            assert_eq!(kept.2, columns >= 15 + 21, "{columns}");
            seen.push(kept);
        }
        seen.dedup();
        assert_eq!(
            seen,
            [
                (true, true, true),
                (false, true, true),
                (false, false, true),
                (false, false, false)
            ]
        );
    }
    // What a window of 44 columns has.
    let usual = footer(Some("auto"));
    assert_eq!(
        line(&usual, 41),
        "▶▶ auto mode on (S-TAB to cycle) Opus 5.5"
    );
}

/// What the stream gives the model cannot read as a mode: it holds none of their marks.
#[test]
fn a_models_name_holds_no_mark_of_a_mode() {
    for mark in ['⏸', '▶', '⚠', '·', '…'] {
        let name = format!("{mark} auto mode on");
        assert!(!readable(&name, Kind::Label) && !readable(&name, Kind::Id));
    }
    let long = Footer::of(said(Some("plan")), &"m".repeat(200));
    let parts = long.parts(200, KEY);
    assert_eq!((cells_of(parts.model), parts.model_cells), (24, 24));
    assert!(parts.model.ends_with('…'));
}

/// What the row inside a composer's float says, at `columns`: its left, `|`, and its right.
fn row(footer: &Footer, (columns, side): (usize, bool), sends: &[Part]) -> String {
    let band = footer.band(columns, (KEY, side), sends);
    let left = format!("{}{}{}", band.left.mode, band.left.strayed, band.left.then);
    let side = if band.side { SIDE } else { "" };
    let left = [left.as_str(), side, band.left.model];
    let left: Vec<&str> = left.into_iter().filter(|said| !said.is_empty()).collect();
    let right = match band.sends {
        Sends::Warning => warning(sends).unwrap().text().to_owned(),
        Sends::Parts(shown) => {
            let parts = sends[..shown].iter().map(|part| text_of(part));
            parts.collect::<Vec<_>>().join(" · ")
        }
    };
    let left = left.join(" · ");
    let cells = cells_of(&left) + cells_of(&right);
    let apart = if left.is_empty() || right.is_empty() {
        0
    } else {
        2
    };
    assert!(
        cells + apart <= columns || left == band.left.mode || left == band.left.model,
        "{columns}: {left} | {right}"
    );
    format!("{left}|{right}")
}

/// Each line the row goes through as it narrows, the widest first.
fn narrowing(footer: &Footer, side: bool, sends: &[Part]) -> Vec<String> {
    let mut seen: Vec<String> = (0..140)
        .rev()
        .map(|columns| row(footer, (columns, side), sends))
        .collect();
    seen.dedup();
    seen
}

fn sends(outcome: Outcome, holds: Holds) -> Vec<Part> {
    let keys = SendKeys {
        send: Some("C-c C-c".to_owned()),
        prefix: Some("C-u".to_owned()),
        cancel: None,
    };
    words(outcome, holds, &keys)
}

/// Narrower, the mode's key goes, then what the send key does from its end, then the model; the mode
/// stays (ADR 0308, as amended).
#[test]
fn the_composers_row_gives_way_whole_part_by_whole_part_and_keeps_the_mode() {
    let queues = sends(Outcome::QueuesForTurn(2), Holds::Text);
    assert_eq!(
        narrowing(&footer(Some("acceptEdits")), false, &queues),
        [
            "▶▶ accept edits on (S-TAB to cycle) · Opus 5.5|\
             C-c C-c queues behind 2 · C-u C-c C-c stops and sends",
            "▶▶ accept edits on · Opus 5.5|C-c C-c queues behind 2 · C-u C-c C-c stops and sends",
            "▶▶ accept edits on · Opus 5.5|C-c C-c queues behind 2",
            "▶▶ accept edits on · Opus 5.5|",
            "▶▶ accept edits on|",
        ]
    );
}

/// That a send takes nothing outlasts the model, and then all of its own words but the warning; where
/// the mode was set and the side question's mark outlast the model too.
#[test]
fn a_warning_outlasts_the_model() {
    let strayed = Said {
        strayed: true,
        ..said(Some("auto"))
    };
    assert_eq!(
        narrowing(
            &Footer::of(strayed, "Opus 5.5"),
            true,
            &sends(Outcome::Sends, Holds::Secret)
        ),
        [
            "▶▶ auto mode on · set by no key here (S-TAB to cycle) · btw ✓ · Opus 5.5|\
             C-c C-c sends nothing: secret",
            "▶▶ auto mode on · set by no key here · btw ✓ · Opus 5.5|C-c C-c sends nothing: secret",
            "▶▶ auto mode on · set by no key here · btw ✓|C-c C-c sends nothing: secret",
            "▶▶ auto mode on · set by no key here · btw ✓|secret",
            "▶▶ auto mode on · btw ✓|secret",
            "▶▶ auto mode on|secret",
            "▶▶ auto mode on|",
        ]
    );
    let full = sends(Outcome::Full, Holds::Text);
    let narrow = narrowing(&footer(Some("default")), false, &full);
    assert_eq!(narrow[2], "⏸ manual mode on|queue full");
}

/// That the mode is being changed is no key: it outlasts the model.
#[test]
fn the_composers_row_says_a_change_under_way_as_long_as_where_the_mode_was_set() {
    let changing = Said {
        changing: true,
        ..said(Some("default"))
    };
    assert_eq!(
        narrowing(
            &Footer::of(changing, "Opus 5.5"),
            false,
            &sends(Outcome::Sends, Holds::Text)
        ),
        [
            "⏸ manual mode on (changing…) · Opus 5.5|C-c C-c sends",
            "⏸ manual mode on (changing…) · Opus 5.5|",
            "⏸ manual mode on (changing…)|",
            "⏸ manual mode on|",
        ]
    );
}

/// With no mode to say, before the process says one or once it ended, the model is what stays.
#[test]
fn with_no_mode_the_composers_row_keeps_the_model() {
    let queues = sends(Outcome::QueuesUntilRuns, Holds::Text);
    for unknown in [said(None), Said::default()] {
        assert_eq!(
            narrowing(&Footer::of(unknown, "Opus 5.5"), false, &queues),
            ["Opus 5.5|C-c C-c queues until it runs again", "Opus 5.5|"]
        );
    }
}

/// What runs unasked is opencode's own to say, and no key here changes it.
#[test]
fn opencodes_own_permissions_are_said_with_no_key() {
    let own = Footer::of(said(None), "Opus 5.5").of_opencodes_own();
    let sends = sends(Outcome::Sends, Holds::Text);
    assert_eq!(
        narrowing(&own, false, &sends),
        [
            "⚠ opencode's own permissions · Opus 5.5|C-c C-c sends",
            "⚠ opencode's own permissions · Opus 5.5|",
            "⚠ opencode's own permissions|",
        ]
    );
}

/// A project names its agents: none is taken for a mode of Claude Code's, whose words say what asks.
#[test]
fn an_agent_is_said_behind_osos_word_and_as_no_mode() {
    for name in ["plan", "auto", "acceptEdits", "bypassPermissions"] {
        let footer = footer(None).with_agent(name, true);
        let parts = footer.parts(80, KEY);
        let words = format!("agent {name}");
        assert_eq!(
            (parts.tone, parts.mode, parts.then),
            (Tone::Quiet, &*words, KEY)
        );
    }
    let alone = footer(None).with_agent("build", false);
    assert_eq!(alone.parts(80, KEY).then, "", "no key where it is alone");
    let long = footer(None).with_agent(&"x".repeat(200), true);
    assert!(cells_of(long.parts(80, "").mode) <= 6 + 24);
}

/// The warning comes first, so a narrow pane cuts the agent and not the warning.
#[test]
fn an_agent_never_takes_the_place_of_opencodes_own_permissions() {
    let own = footer(None).of_opencodes_own().with_agent("plan", true);
    for columns in [20, 40, 80] {
        let parts = own.parts(columns, KEY);
        assert_eq!(parts.tone, Tone::Alarm);
        assert_eq!(parts.mode, "⚠ opencode's own permissions · agent plan");
    }
    assert_eq!(own.parts(80, KEY).then, KEY);
}
