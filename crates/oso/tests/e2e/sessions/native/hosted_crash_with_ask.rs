//! A native session through its host whose call waits for the person when oso crashes (ADR
//! 0312, section 4, step 7a): the next oso on the same state directory takes it over from the
//! host and asks again from the CLI's own line. `y` answers it, and the answer goes to the same
//! `claude`, which ends the turn there: no second start.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::time::Duration;

use super::hosted::{Hosted, gone_within, show_session, shows};
use super::request::{self, Keyboard};
use super::restart::session_id;

/// A `claude -p` that, given a message, starts a turn whose `Bash` call asks the person, and
/// ends it once the answer to `req-1` comes. It writes what it read to `in.N` and its process id
/// to `pid.N`, its lines carry the uuids its transcript has, and it echoes the message it takes,
/// as the CLI does. `initialize` is refused, so that no request of oso's waits.
const FAKE: &str = r#"#!/bin/sh
dir='DIR'
n=$(ls "$dir" | grep -c '^run\.')
n=$((n+1))
for a in "$@"; do printf 'arg %s\n' "$a"; done > "$dir/tmp.$n"
mv "$dir/tmp.$n" "$dir/run.$n"
echo $$ > "$dir/pid.$n"
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$dir/in.$n"
  case "$line" in
    *'"control_request"'*)
      id=$(printf '%s\n' "$line" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')
      printf '{"type":"control_response","response":{"subtype":"error","request_id":"%s","error":"unsupported"}}\n' "$id" ;;
    *'"control_response"'*)
      case "$line" in
        *'"req-1"'*)
          printf '%s\n' '{"type":"user","uuid":"u2","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"built"}]}}'
          printf '%s\n' '{"type":"assistant","uuid":"a2","message":{"id":"m2","content":[{"type":"text","text":"Built after the crash."}]}}'
          printf '%s\n' '{"type":"result","subtype":"success","duration_ms":900}' ;;
      esac ;;
    *'"type":"user"'*)
      printf '%s\n' '{"type":"system","subtype":"init","cwd":"/w","session_id":"s","permissionMode":"default","capabilities":[]}'
      printf '%s\n' "$line" | sed 's/^{/{"uuid":"u1","isReplay":true,/'
      printf '%s\n' '{"type":"assistant","uuid":"a1","message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"make"}}]}}'
      printf '%s\n' '{"type":"control_request","request_id":"req-1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"make"},"tool_use_id":"t1"}}' ;;
  esac
done
"#;

/// The call the fake makes, as its transcript has it.
const CALL: &str = r#"[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"make"}}]"#;

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_call_that_waits_is_asked_again_in_the_next_oso_and_answered_there() {
    let hosted = Hosted::with("hosted-crash-with-ask", FAKE);
    let mut first = hosted.start(&[]);
    let pid = hosted.start_session(&mut first);
    hosted.read_with(r#""one""#);
    let id = session_id(&hosted.flow);
    hosted.transcript(&id, Some(CALL));
    request::keyboard(&mut first, Keyboard::Japanese);
    request::request(&mut first, "the call's request");
    hosted.owned_by(&first);
    first.crash();

    // Taken over, the request is asked again, and its answer goes to the same process.
    let mut next = hosted.start(&[]);
    show_session(&mut next);
    shows(&mut next, "Kept running while oso was not");
    request::keyboard(&mut next, Keyboard::Japanese);
    request::request(&mut next, "the request asked again");
    request::go(&mut next);
    request::allow(&mut next);
    let answer: serde_json::Value = serde_json::from_str(&hosted.read_with("req-1")).unwrap();
    assert_eq!(answer["type"], "control_response", "{answer}");
    assert_eq!(
        answer["response"]["response"]["behavior"], "allow",
        "{answer}"
    );

    // It ends the turn here, with the process it had; none started again.
    shows(&mut next, "Built after the crash.");
    assert!(!gone_within(pid, Duration::ZERO), "its claude {pid} ended");
    assert!(!hosted.started_again(), "a second process");
    let host = hosted.host();
    assert_eq!(host.owner, Some(next.pid()), "{host:?}");
    let _ = next.exchange("exit", None);
}
