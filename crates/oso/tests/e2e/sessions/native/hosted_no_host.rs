//! A native session whose host does not start (ADR 0312, section 2): oso starts it itself and
//! says so once, in the echo area, `*Messages*` and its transcript.
//!
//! Must not depend on: the app's internals; this drives a real instance over its socket, run
//! from a copy whose host is not beside it meanwhile.

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::hosted::{echo_says, shows};
use super::hosted_replaced::Copied;
use super::in_composer;
use super::modes::{modeline, send};

/// What the echo area says, which names the session.
const SAID: &str = "Session proj will not survive an oso crash: its host did not start (its \
                    program is missing or cannot be run)";

/// How that starts, and the row of the session's own transcript: no window is too narrow for them.
const NAMED: &str = "Session proj will not survive";
const ROW: &str = "This session will not survive";

/// The rows of `*Messages*`.
fn messages(app: &mut App) -> Vec<String> {
    app.send_keys(&format!("C-x b {} RET", keys("*Messages*")));
    let rows = app.call("get-text", Some(json!({ "start_row": 0, "rows": 200 })));
    let rows = rows["rows"].as_array().cloned().unwrap_or_default();
    (rows.iter())
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_whose_host_does_not_start_says_so_and_runs() {
    let copied = Copied::new("hosted-no-host");
    let flow = &copied.hosted.flow;
    let mut app = copied.start();
    copied.with_no_host(|| {
        app.open_file(&flow.project.join("notes.md"));
        trust_restricted(&mut app, "proj");
        app.wait_for("the project trusted", |state| {
            !modeline(state).contains("restricted")
        });
        app.run_command("claude", None).unwrap();
        // No key goes to the app before this: the next one empties the echo area.
        echo_says(&mut app, SAID);
    });

    // It runs all the same, with no host.
    app.wait_for("the composer", in_composer);
    send(&mut app, "one");
    assert_eq!(flow.wait_for_file("ended.1").trim(), "1");
    assert!(flow.runtime.hosts().is_empty(), "a host runs");

    // The row stands once in its transcript, above what was said since.
    let transcript = shows(&mut app, "Answered.");
    assert_eq!(transcript.matches(ROW).count(), 1, "{transcript}");
    assert!(
        transcript.find(ROW) < transcript.find("Answered."),
        "{transcript}"
    );

    // A window may cut the rows of a long line, but not where it starts.
    let rows = messages(&mut app);
    let said = (rows.iter()).filter(|row| row.contains(NAMED));
    assert_eq!(said.count(), 1, "{rows:?}");
    let _ = app.exchange("exit", None);
}
