//! Tests of a failed turn's end: what its row says and what its session's state is told.
//!
//! Must not depend on: threads or the UI.

use super::*;

/// A turn that failed says so in plain words, and its session is told; a command's own is no turn
/// of the agent's.
#[test]
fn a_failed_turn_ends_it_and_says_why_in_plain_words() {
    for (subtype, reason, says) in [
        ("error_during_execution", "", "✗ failed"),
        ("success", "completed", "✗ failed"),
        ("", "", "✗ failed"),
        ("success", "api_error", "✗ failed (api_error)"),
        (
            "error_max_turns",
            "max_turns",
            "✗ failed: turn limit reached",
        ),
        ("error_max_budget_usd", "", "✗ failed: budget limit reached"),
        (
            "error_max_structured_output_retries",
            "",
            "✗ failed: no valid structured output",
        ),
        ("error_later", "", "✗ failed: error_later"),
    ] {
        let line = serde_json::json!({ "type": "result", "subtype": subtype, "is_error": true,
            "terminal_reason": reason });
        let event = parse(line.to_string().as_bytes());
        assert_eq!(target(&event), Some(Target::TurnFailed), "{subtype}");
        let mut rows = Rows::new(PathBuf::from("/w"));
        read(&mut rows, &line.to_string());
        assert_eq!(shown(&rows).trim(), says, "{subtype}");
    }
    let local = br#"{"type":"result","subtype":"success","is_error":true,"local_command":"model","result":"No such model"}"#;
    assert_eq!(target(&parse(local)), Some(Target::Idle { visible: true }));
}

/// The backend's own words for a failure stay on its row, with no control character.
#[test]
fn a_failures_unknown_words_are_one_plain_line() {
    let failed = "{\"type\":\"result\",\"is_error\":true,\"subtype\":\"x\\ny\",\"terminal_reason\":\"\\u001b\"}";
    let mut rows = Rows::new(PathBuf::from("/w"));
    read(&mut rows, failed);
    assert_eq!(
        shown(&rows).trim_start_matches(' '),
        "✗ failed: x y ( )\n\n"
    );
}
