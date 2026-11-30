//! What `usage_report` reads of a `get_usage` answer: the windows from its `limits` array, else
//! the named ones, the credits, the session's models and the breakdown, each text held to what
//! reads as itself, and an answer's reset time.
//!
//! Must not depend on: the app, threads or the stream; plain values.

use serde_json::{Value, json};

use super::{Breakdown, Credits, Limit, Money, Severity, Share, instant, report};

/// A `get_usage` answer as CLI 2.1.332 gives one, cut to what matters.
pub(crate) fn answer() -> Value {
    json!({
        "session": {
            "total_cost_usd": 0.4131,
            "total_api_duration_ms": 134_000,
            "total_duration_ms": 1_082_000,
            "total_lines_added": 412,
            "total_lines_removed": 87,
            "model_usage": {
                "claude-opus-5-5": {
                    "inputTokens": 2, "outputTokens": 1204,
                    "cacheReadInputTokens": 9492, "cacheCreationInputTokens": 12_515
                },
                "claude-\u{202e}evil": { "inputTokens": 1 }
            }
        },
        "subscription_type": "max",
        "rate_limits_available": true,
        "rate_limits": {
            "five_hour": { "utilization": 20, "resets_at": "2026-12-01T14:00:00+00:00" },
            "seven_day": { "utilization": 54, "resets_at": "2026-12-05T11:59:59.568255+00:00" },
            "nimbus_quill": { "utilization": 3 },
            "limits": [
                {
                    "kind": "session",
                    "percent": 20,
                    "severity": "normal",
                    "resets_at": "2026-12-01T14:00:00+00:00",
                    "scope": null
                },
                {
                    "kind": "weekly_all",
                    "percent": 74,
                    "severity": "normal",
                    "resets_at": "2026-12-05T11:59:59.568255+00:00",
                    "scope": null
                },
                {
                    "kind": "weekly_scoped",
                    "percent": 15,
                    "severity": "critical",
                    "resets_at": "2026-12-05T12:00:00+00:00",
                    "scope": { "model": { "id": null, "display_name": "Fable" } }
                },
                {
                    "kind": "weekly \u{2066}x",
                    "percent": -1,
                    "scope": { "model": { "display_name": "Bad\u{0007}" } }
                }
            ],
            "spend": {
                "used": { "amount_minor": 0, "currency": "USD", "exponent": 2 },
                "limit": { "amount_minor": 5000, "currency": "USD", "exponent": 2 },
                "enabled": false,
                "disabled_reason": "org_level_disabled_until"
            },
            "extra_usage": { "is_enabled": true, "monthly_limit": 1, "used_credits": 1 }
        },
        "behaviors": {
            "day": {
                "recommendations": [{ "key": "long_context", "title": "Trim ~/x/AGENTS.md" }],
                "fix": { "messages": ["Fix what /usage flagged"] },
                "request_count": 5651,
                "session_count": 29,
                "behaviors": [
                    { "key": "long_context", "pct": 84, "count": 3803 },
                    { "key": "odd key", "pct": 2 }
                ],
                "agents": [{ "name": "security-reviewer", "pct": 2 }],
                "skills": [{ "name": "adr", "pct": 1 }],
                "plugins": [],
                "mcp_servers": [{ "name": "oso", "pct": 1 }]
            },
            "week": null
        }
    })
}

fn read(value: &Value) -> super::Report {
    report(value.as_object().unwrap()).unwrap()
}

#[test]
fn the_limits_array_gives_the_windows_and_what_is_not_readable_is_left_out() {
    let report = read(&answer());
    assert_eq!(report.plan.as_deref(), Some("max"));
    assert!(report.limits_apply);
    let kinds: Vec<_> = report.limits.iter().map(|l| l.kind.as_str()).collect();
    assert_eq!(kinds, ["session", "weekly_all", "weekly_scoped", ""]);
    assert_eq!(
        report.limits[2],
        Limit {
            kind: "weekly_scoped".to_owned(),
            model: Some("Fable".to_owned()),
            percent: Some(15.0),
            resets_at: instant("2026-12-05T12:00:00Z"),
            severity: Severity::Critical,
        }
    );
    // A bidi mark in the kind, a bell in the name and a negative percent are none.
    let bad = &report.limits[3];
    assert_eq!((bad.model.as_deref(), bad.percent), (None, None));
}

#[test]
fn the_named_windows_are_read_only_without_the_array() {
    let mut answer = answer();
    answer["rate_limits"]["limits"] = json!([]);
    let report = read(&answer);
    let read: Vec<_> = (report.limits.iter())
        .map(|limit| (limit.kind.as_str(), limit.percent))
        .collect();
    assert_eq!(read, [("session", Some(20.0)), ("weekly_all", Some(54.0))]);
}

#[test]
fn spend_names_the_credits_before_extra_usage() {
    let report = read(&answer());
    let dollars = |minor| Money {
        minor,
        exponent: 2,
        dollars: true,
    };
    assert_eq!(
        report.credits,
        Some(Credits {
            used: Some(dollars(0)),
            limit: dollars(5000),
            enabled: false,
            reason: Some("org_level_disabled_until".to_owned()),
        })
    );
    let mut answer = answer();
    answer["rate_limits"]["spend"]["limit"] = Value::Null;
    let credits = read(&answer).credits.unwrap();
    assert_eq!((credits.limit, credits.enabled), (dollars(1), true));
}

#[test]
fn the_session_s_models_keep_readable_ids_alone() {
    let session = read(&answer()).session.unwrap();
    assert_eq!(session.cost_usd, 0.4131);
    assert_eq!(
        (session.api_ms, session.wall_ms),
        (Some(134_000), Some(1_082_000))
    );
    assert_eq!((session.lines_added, session.lines_removed), (412, 87));
    let models: Vec<_> = session.models.iter().map(|m| m.model.as_str()).collect();
    assert_eq!(models, ["claude-opus-5-5"]);
    assert_eq!(session.models[0].cache_write, Some(12_515));
}

#[test]
fn the_breakdown_keeps_shares_but_no_recommendation() {
    let breakdown = read(&answer()).breakdown.unwrap();
    let Breakdown { day, week } = breakdown;
    assert_eq!(week, None);
    let day = day.unwrap();
    assert_eq!((day.requests, day.sessions), (Some(5651), Some(29)));
    let share = |name: &str, percent| Share {
        name: name.to_owned(),
        percent,
    };
    assert_eq!(day.behaviors, [share("long_context", 84.0)]);
    assert_eq!(day.agents, [share("security-reviewer", 2.0)]);
    assert_eq!(day.mcp_servers, [share("oso", 1.0)]);
    assert!(day.plugins.is_empty());
}

#[test]
fn an_answer_with_neither_limits_nor_session_is_none() {
    assert_eq!(report(json!({ "commands": [] }).as_object().unwrap()), None);
    let mut answer = answer();
    answer["behaviors"] = Value::Null;
    assert_eq!(read(&answer).breakdown, None);
}

#[test]
fn an_instant_is_read_with_its_zone_and_fraction() {
    assert_eq!(instant("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(instant("1970-01-01T09:00:00+09:00"), Some(0));
    assert_eq!(instant("1970-01-01T00:00:00.5-01:30"), Some(5400));
    assert_eq!(
        instant("2026-12-05T11:59:59.568255+00:00"),
        Some(1_796_471_999)
    );
    for bad in [
        "",
        "2026-12-05",
        "2026-13-05T00:00:00Z",
        "2026-12-05T24:00:00Z",
        "2026-12-05T00:00:00",
        "2026-12-05T00:00:00.Z",
        "2026-12-05T00:00:00+9:00",
        "2026-12-05T00:00:00Zjunk",
        "２０２６-12-05T00:00:00Z",
    ] {
        assert_eq!(instant(bad), None, "{bad}");
    }
}
