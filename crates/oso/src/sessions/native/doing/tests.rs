//! Tests of what a session says it does (ADR 0327).
//!
//! Must not depend on: the UI, threads or the clock.

use std::path::PathBuf;

use super::{Doing, End, How, Tone, clock, price, took, tool_name, what_runs};
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::driver::claude::wire::tools::called;
use crate::sessions::driver::event::Event;
use crate::sessions::native::ending::Ended;
use crate::sessions::native::rows::Rows;

fn said(doing: &Doing, stop: Option<&str>, width: usize) -> String {
    (doing.words("⠹", stop, width).into_iter())
        .map(|(text, _)| text)
        .collect()
}

fn running(what: Option<&str>) -> Doing {
    Doing::Running {
        seconds: 92,
        what: what.map(str::to_owned),
        steered: false,
    }
}

#[test]
fn each_state_has_its_words() {
    let stop = Some("C-c C-k");
    for (doing, words) in [
        (Doing::Starting, "starting…"),
        (Doing::Stopping, "stopping…"),
        (Doing::Interrupting, "interrupting…"),
        (Doing::Compacting(12), "⠹ compacting 12s"),
        (running(None), "⠹ 1m 32s · C-c C-k stops"),
        (running(Some("Bash")), "⠹ 1m 32s · Bash · C-c C-k stops"),
    ] {
        assert_eq!(said(&doing, stop, 100), words);
        // What has a mark that turns goes on as time passes.
        assert_eq!(doing.moves(), words.starts_with('⠹'));
    }
    assert_eq!(said(&running(Some("Bash")), None, 100), "⠹ 1m 32s · Bash");
}

#[test]
fn a_turns_end_says_how_how_long_and_its_price() {
    let end = |how, millis, cost_usd| {
        let end = End {
            how,
            millis,
            cost_usd,
        };
        said(&Doing::Ended(end), Some("C-c C-k"), 100)
    };
    assert_eq!(
        end(How::Done, Some(42_900), Some(0.234)),
        "done 42 s · $0.23"
    );
    assert_eq!(
        end(How::Interrupted, Some(12_000), None),
        "interrupted 12 s"
    );
    assert_eq!(end(How::Failed, Some(3_100), None), "failed 3.1 s");
    assert_eq!(end(How::Done, None, None), "done");
    let failed = Doing::Ended(End {
        how: How::Failed,
        millis: None,
        cost_usd: None,
    });
    assert_eq!(
        failed.words("⠹", None, 9),
        [("failed".to_owned(), Tone::Failed)]
    );
}

#[test]
fn a_result_gives_the_end() {
    let of = |error, reason: &str| {
        let line = serde_json::json!({
            "type": "result",
            "is_error": error,
            "terminal_reason": reason,
            "duration_ms": 5,
            "total_cost_usd": 9.0,
        });
        let Event::TurnEnded { turn, .. } = parse(line.to_string().as_bytes()) else {
            panic!("a turn's end");
        };
        End::of(&Ended {
            result: turn,
            cost_usd: Some(0.5),
            ..Ended::default()
        })
    };
    assert_eq!(of(false, "completed").how, How::Done);
    assert_eq!(of(true, "aborted_streaming").how, How::Interrupted);
    assert_eq!(of(true, "max_turns").how, How::Failed);
    // The turn's own, not the session's.
    assert_eq!(of(false, "completed").cost_usd, Some(0.5));
}

#[test]
fn parts_drop_from_the_end_and_the_first_never() {
    let doing = running(Some("Bash"));
    let stop = Some("C-c C-k");
    for (width, words) in [
        (32, "⠹ 1m 32s · Bash · C-c C-k stops"),
        (30, "⠹ 1m 32s · Bash"),
        (14, "⠹ 1m 32s"),
        (7, "⠹"),
        (0, "⠹"),
    ] {
        assert_eq!(said(&doing, stop, width), words, "{width}");
    }
    assert_eq!(said(&Doing::Compacting(12), None, 13), "⠹ compacting");
    assert_eq!(said(&Doing::Starting, None, 3), "starting…");
    let end = End {
        how: How::Done,
        millis: Some(42_000),
        cost_usd: Some(0.23),
    };
    assert_eq!(said(&Doing::Ended(end), None, 12), "done 42 s");
    assert_eq!(said(&Doing::Ended(end), None, 8), "done");
}

/// `lines` folded into rows, and what runs in them.
fn runs(lines: &[&str]) -> Option<String> {
    let mut rows = Rows::new(PathBuf::from("/w"));
    for line in lines {
        let _ = rows.apply(parse(line.as_bytes()));
    }
    what_runs(rows.rows())
}

fn calls(parent: &str, names: &[(&str, &str)]) -> String {
    let blocks: Vec<String> = (names.iter())
        .map(|(id, name)| format!(r#"{{"type":"tool_use","id":"{id}","name":"{name}","input":{{"command":"rm secret"}}}}"#))
        .collect();
    format!(
        r#"{{"type":"assistant","parent_tool_use_id":{parent},"message":{{"id":"m","content":[{}]}}}}"#,
        blocks.join(",")
    )
}

#[test]
fn what_runs_is_the_sessions_own_tools_by_name_alone() {
    let one = calls("null", &[("a", "Bash")]);
    assert_eq!(runs(&[&one]).as_deref(), Some("Bash"));
    let reads = calls("null", &[("a", "Read"), ("b", "Read"), ("c", "Read")]);
    assert_eq!(runs(&[&reads]).as_deref(), Some("Read ×3"));
    let several = calls("null", &[("a", "Read"), ("b", "Bash"), ("c", "Read")]);
    assert_eq!(runs(&[&several]).as_deref(), Some("3 tools"));
    // A subagent's own calls are its call's.
    let agent = calls("null", &[("a", "Task")]);
    let within = calls("\"a\"", &[("b", "Bash")]);
    assert_eq!(runs(&[&agent, &within]).as_deref(), Some("Agent"));
    let done = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"a","content":"ok"}]}}"#;
    assert_eq!(runs(&[&one, done]), None);
    assert_eq!(runs(&[]), None);
}

/// A process that ended in the middle of a turn runs nothing, and no result says so: what it ran
/// is not the next turn's, whose rows stand after its own.
#[test]
fn what_a_process_that_ended_ran_is_not_said_of_the_next_turn() {
    let stream = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"m0"}}}"#;
    let thinks = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking"}}}"#;
    let mut rows = Rows::new(PathBuf::from("/w"));
    for line in [&calls("null", &[("a", "Bash")]), stream, thinks] {
        let _ = rows.apply(parse(line.as_bytes()));
    }
    assert_eq!(what_runs(rows.under_way()).as_deref(), Some("Bash"));
    let _ = rows.process_ended();
    assert_eq!(what_runs(rows.under_way()), None);
    let next = calls("null", &[("b", "Bash")]);
    let _ = rows.apply(parse(next.as_bytes()));
    assert_eq!(what_runs(rows.under_way()).as_deref(), Some("Bash"));
}

#[test]
fn what_streams_is_said_while_no_tool_runs() {
    let start = |index: u32, kind: &str| {
        format!(
            r#"{{"type":"stream_event","parent_tool_use_id":null,"event":{{"type":"content_block_start","index":{index},"content_block":{{"type":"{kind}"}}}}}}"#
        )
    };
    let message = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"m"}}}"#;
    assert_eq!(
        runs(&[message, &start(0, "thinking")]).as_deref(),
        Some("thinking")
    );
    assert_eq!(
        runs(&[message, &start(0, "text")]).as_deref(),
        Some("writing")
    );
}

#[test]
fn a_tools_name_is_plain_or_not_said() {
    for (name, said) in [
        ("Bash", "Bash"),
        ("Task", "Agent"),
        ("mcp__github__create_issue", "github:create_issue"),
        ("mcp__a__b__c", "a:b__c"),
        ("mcp__oso__look", "oso:look"),
        // Another server's, whose name begins as oso's does.
        ("mcp__oso__x__look", "mcp__oso__x__look"),
        ("mcp__oso___look", "mcp__oso___look"),
        ("mcp__a", "mcp__a"),
        ("mcp____b", "tool"),
        ("Ba sh", "tool"),
        ("stops · done", "tool"),
        ("Bаsh", "tool"),
        ("", "tool"),
        ("a23456789012345678901234", "a23456789012345678901234"),
        ("a234567890123456789012345", "a2345678901234567890123…"),
    ] {
        let call = called(String::new(), name.to_owned());
        let named = tool_name(&call.name, call.server.as_ref(), call.kind);
        assert_eq!(named, said, "{name:?}");
    }
}

#[test]
fn times_and_prices_are_short() {
    for (seconds, said) in [
        (0, "0s"),
        (59, "59s"),
        (60, "1m 00s"),
        (92, "1m 32s"),
        (3599, "59m 59s"),
        (3840, "1h 04m"),
    ] {
        assert_eq!(clock(seconds), said);
    }
    for (millis, said) in [
        (850, "850 ms"),
        (4_299, "4.2 s"),
        (9_999, "9.9 s"),
        (10_000, "10 s"),
        (59_999, "59 s"),
        (134_000, "2 min 14 s"),
    ] {
        assert_eq!(took(millis), said);
    }
    for (usd, said) in [
        (0.0, "$0.00"),
        (0.0099, "under $0.01"),
        (0.01, "$0.01"),
        (0.234, "$0.23"),
        (12.5, "$12.50"),
    ] {
        assert_eq!(price(usd), said);
    }
}
