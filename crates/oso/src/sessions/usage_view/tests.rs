//! `*usage*`'s text, drawn from a recorded answer: its windows, bars and looks, the session's
//! figures and the breakdown, and the words for times, amounts and counts.
//!
//! Must not depend on: the app, threads or the clock; the instant now is fixed.

use oso_core::syntax::Highlight;

use super::{Asked, Drawn, amount, count, draw, note, time_left};
use crate::sessions::driver::claude::wire::usage_report::{Limit, Money, Report, Severity};
use crate::sessions::driver::claude::wire::{Own, parse};
use crate::sessions::driver::event::Event;

/// A `get_usage` answer of CLI 2.1.332, scrubbed: its session's figures and a five-hour window
/// past 90% put in, its agents', skills' and servers' names and its paths replaced.
const USAGE_2_1_332: &str = include_str!("../native/fixtures/2.1.332/usage.jsonl");

/// 2026-12-01T12:43:00Z, a little before the five-hour window resets.
const NOW: i64 = 1_796_128_980;

fn recorded() -> Report {
    let Event::Claude(Own::Answer(answer)) = parse(USAGE_2_1_332.trim_end().as_bytes()) else {
        panic!("not an answer");
    };
    *answer.report.expect("a report")
}

/// The text, with each look's runs after it, `[look: text]`.
fn shown(drawn: &Drawn) -> String {
    let mut out = drawn.text.clone();
    out.push_str("---\n");
    for (range, look) in &drawn.looks {
        if matches!(look, Highlight::SessionQuiet) {
            continue;
        }
        out.push_str(&format!("{look:?}: {}\n", &drawn.text[range.clone()]));
    }
    out
}

#[test]
fn a_recorded_answer_asked_of_a_session() {
    insta::assert_snapshot!(shown(&draw(&recorded(), NOW, Asked::Session("api"), true)));
}

#[test]
fn a_probe_s_answer_without_the_breakdown() {
    let mut report = recorded();
    report.breakdown = None;
    insta::assert_snapshot!(draw(&report, NOW, Asked::Probe, false).text);
}

#[test]
fn an_api_key_s_session_has_no_plan_limits() {
    let report = Report {
        limits_apply: false,
        ..Report::default()
    };
    let text = draw(&report, NOW, Asked::Probe, true).text;
    assert!(text.contains("Plan limits do not apply"), "{text}");
    assert!(text.contains("The CLI gave no breakdown"), "{text}");
}

#[test]
fn a_note_says_what_is_waited_for() {
    let drawn = note("Asking the CLI\u{2026}");
    assert!(
        drawn
            .text
            .starts_with("Claude Code usage\n  Asking the CLI")
    );
    assert!(drawn.text.ends_with("q closes\n"));
}

#[test]
fn the_time_left_is_said_from_the_minute_to_the_day() {
    let said: Vec<_> = [
        -5, 0, 30, 60, 3599, 3600, 5400, 86_399, 86_400, 90_000, 345_600,
    ]
    .into_iter()
    .map(time_left)
    .collect();
    assert_eq!(
        said,
        [
            "any moment",
            "any moment",
            "in under a minute",
            "in 1m",
            "in 59m",
            "in 1h",
            "in 1h 30m",
            "in 23h 59m",
            "in 1d",
            "in 1d 1h",
            "in 4d",
        ]
    );
}

#[test]
fn amounts_and_counts_read_as_people_write_them() {
    let money = |minor, exponent, dollars| Money {
        minor,
        exponent,
        dollars,
    };
    assert_eq!(amount(money(5000, 2, true)), "$50.00");
    assert_eq!(amount(money(5, 2, true)), "$0.05");
    assert_eq!(amount(money(1234, 0, false)), "1234");
    assert_eq!(amount(money(1, 3, false)), "0.001");
    assert_eq!(count(Some(0)), "0");
    assert_eq!(count(Some(999)), "999");
    assert_eq!(count(Some(1000)), "1,000");
    assert_eq!(count(Some(26_657)), "26,657");
    assert_eq!(count(Some(1_234_567)), "1,234,567");
    assert_eq!(count(None), "\u{2014}");
}

/// One window's lines, `percent` of `kind` used, resetting `left` seconds after [`NOW`]: its bar's,
/// and its pace's, if it has one.
fn window_line(kind: &str, percent: f64, left: Option<i64>) -> String {
    let report = Report {
        limits_apply: true,
        limits: vec![Limit {
            kind: kind.to_owned(),
            model: None,
            percent: Some(percent),
            resets_at: left.map(|left| NOW + left),
            severity: Severity::Normal,
        }],
        ..Report::default()
    };
    let text = draw(&report, NOW, Asked::Probe, false).text;
    let lines: Vec<_> = text
        .lines()
        .skip(1)
        .take_while(|line| !line.is_empty())
        .collect();
    lines.join("\n")
}

#[test]
fn a_window_s_pace_is_a_tick_at_its_time_gone_by_and_how_far_its_use_is_from_it() {
    // Half the five hours gone by: the tick on the 11th cell, after the ten half the use fills.
    assert_eq!(
        window_line("session", 50.0, Some(9000)),
        "  Current session             50%  \u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2503}\u{2591}\u{2591}\u{2591}\u{2591}\u{2591}\u{2591}\u{2591}\u{2591}\u{2591}  resets in 2h 30m\n                                   on pace"
    );
    let line = window_line("weekly_all", 20.0, Some(2 * 86_400));
    assert!(
        line.ends_with("resets in 2d\n                                   51% under pace"),
        "{line}"
    );
    // At its very end, the tick is on the last cell.
    let line = window_line("weekly_all", 100.0, Some(1));
    assert!(line.contains("\u{2588}\u{2503}  resets"), "{line}");
    assert!(line.ends_with("on pace"), "{line}");
}

#[test]
fn a_window_of_an_unknown_length_or_with_no_reset_or_one_further_than_it_has_no_pace() {
    for line in [
        window_line("monthly", 47.0, Some(9000)),
        window_line("session", 47.0, None),
        window_line("session", 47.0, Some(5 * 3600 + 1)),
        window_line("session", 47.0, Some(0)),
    ] {
        assert!(!line.contains('\u{2503}'), "{line}");
        assert!(!line.contains("pace"), "{line}");
        assert_eq!(line.matches(['\u{2588}', '\u{2591}']).count(), 20, "{line}");
    }
}
