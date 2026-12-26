//! A message sent into the turn under way (ADR 0303), with a fake `claude -p` that says it takes
//! one, and that says by the message's id when it read it or dropped it: read in the turn, dropped by
//! the person's stop, read together with a send now, and unread over a real `oso-restart`.
//!
//! Must not depend on: the app's internals; what the queue, the rows and the host's floor do with
//! one have their own tests.

use std::fs;

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::hosted::{Hosted, echo_says, show_session, shows};
use super::{in_composer, text};

/// The fake: its process ID in `pid.N`, what it read in `in.N`. `initialize` succeeds. A message with
/// no `priority` starts a turn, which prints `First half.` and goes on until a message steers it:
/// - `read …` is echoed at once, answered `Answered: …`, and ends the turn;
/// - `wait …` the same, once the flow writes `go`;
/// - any other is held unread.
///
/// An interrupt that drops what is held names it `cancelled`, before the turn's aborted end. Any other
/// names it `still_queued`, and after that end the next turn starts with it, as the CLI's does.
const FAKE: &str = r#"#!/bin/sh
dir='DIR'
n=$(ls "$dir" | grep -c '^run\.')
n=$((n+1))
for a in "$@"; do printf 'arg %s\n' "$a"; done > "$dir/tmp.$n"
mv "$dir/tmp.$n" "$dir/run.$n"
echo $$ > "$dir/pid.$n"
init='{"type":"system","subtype":"init","cwd":"/w","session_id":"s","permissionMode":"default","claude_code_version":"2.1.358","capabilities":["interrupt_receipt_v1","interrupt_cancel_queued_v1"]}'
aborted='{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_streaming"}'
m=0
held=''
ids=''
answer() {
  id=$(printf '%s\n' "$1" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')
  printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":%s}}\n' "$id" "$2"
}
echoed() { printf '%s\n' "$1" | sed 's/^{/{"isReplay":true,/'; }
finish() {
  echoed "$1"
  printf '{"type":"assistant","uuid":"b%s","message":{"id":"m%s","content":[{"type":"text","text":"Answered: %s"}]}}\n' "$m" "$m" "$2"
  printf '%s\n' '{"type":"result","subtype":"success","duration_ms":900}'
}
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$dir/in.$n"
  case "$line" in
    *'"control_request"'*)
      case "$line" in
        *'"cancel_queued":true'*)
          answer "$line" "{\"still_queued\":[],\"cancelled\":[$ids]}"
          printf '%s\n' "$aborted"
          held=''; ids='' ;;
        *'"interrupt"'*)
          answer "$line" "{\"still_queued\":[$ids]}"
          printf '%s\n' "$aborted"
          if [ -n "$held" ]; then
            printf '%s\n' "$init"
            echoed "$held"
          fi
          held=''; ids='' ;;
        *) answer "$line" '{}' ;;
      esac ;;
    *'"type":"user"'*)
      m=$((m+1))
      said=$(printf '%s\n' "$line" | sed 's/.*"content":"\([^"]*\)".*/\1/')
      case "$line" in
        *'"priority":"next"'*)
          case "$said" in
            read*) finish "$line" "$said" ;;
            wait*)
              while [ ! -f "$dir/go" ]; do [ -d "$dir" ] || exit 0; sleep 0.1; done
              finish "$line" "$said" ;;
            *)
              held=$line
              id=$(printf '%s\n' "$line" | sed 's/.*"uuid":"\([^"]*\)".*/\1/')
              ids="${ids:+$ids,}\"$id\"" ;;
          esac ;;
        *)
          printf '%s\n' "$init"
          printf '%s\n' "$line" | sed "s/^{/{\"uuid\":\"u$m\",\"isReplay\":true,/"
          printf '{"type":"assistant","uuid":"a%s","message":{"id":"t%s","content":[{"type":"text","text":"First half."}]}}\n' "$m" "$m" ;;
      esac ;;
  esac
done
"#;

/// A session whose first turn, of the message `one`, runs, with its composer selected.
fn started(test: &str) -> (Hosted, App) {
    let hosted = Hosted::with(test, FAKE);
    let mut app = hosted.start(&[]);
    hosted.start_session(&mut app);
    shows(&mut app, "First half.");
    compose(&mut app);
    (hosted, app)
}

/// Selects the composer from the transcript.
fn compose(app: &mut App) {
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
}

/// Sends `message` from the composer with `send`.
fn send(app: &mut App, message: &str, send: &str) {
    app.send_keys(&keys(message));
    app.send_keys(send);
}

/// The lines the fake read that hold `what`.
fn read(hosted: &Hosted, what: &str) -> usize {
    let read = fs::read_to_string(hosted.flow.scratch.path().join("in.1")).unwrap_or_default();
    read.lines().filter(|line| line.contains(what)).count()
}

/// `C-c C-c` writes into the turn, which reads it; `C-u C-u C-c C-c` queues for its end.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_sent_into_a_turn_is_read_in_it_and_one_queued_goes_after() {
    let (hosted, mut app) = started("native-steer");
    app.wait_for("what the send key does", |state| {
        state["composer"]["mark"] == "↳"
    });
    send(&mut app, "later", "C-u C-u C-c C-c");
    let shown = shows(&mut app, "Queued (1)");
    assert!(shown.contains("1. later"), "{shown}");
    assert_eq!(read(&hosted, "later"), 0, "not written while the turn runs");
    // With one queued, a send goes behind it: dropped first, `C-c C-c` steers.
    app.send_keys("C-c C-q");
    app.send_keys("d");
    app.wait_for("nothing queued", |state| !text(state).contains("Queued"));

    compose(&mut app);
    send(&mut app, "read this", "C-c C-c");
    let line = hosted.read_with("read this");
    assert!(line.contains(r#""priority":"next""#), "{line}");
    let shown = shows(&mut app, "Answered: read this");
    assert!(shown.contains("〉read this"), "{shown}");
    assert!(!shown.contains('↳'), "still said to be unread: {shown}");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// `C-c C-k` drops what was not read: it is back in a free composer. With text of its own there, that
/// stays as it is, and `M-p` in the emptied composer brings the message back.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_stop_brings_what_was_not_read_back_and_keeps_a_composer_s_own_text() {
    let (hosted, mut app) = started("native-steer-stop");
    send(&mut app, "held one", "C-c C-c");
    let shown = shows(&mut app, "↳ held one");
    assert!(!shown.contains("〉held one"), "{shown}");
    compose(&mut app);
    app.send_keys("C-c C-k");
    let state = app.wait_for("it in the composer", |state| {
        in_composer(state) && text(state) == "held one"
    });
    assert_eq!(read(&hosted, r#""cancel_queued":true"#), 1, "{state}");
    let shown = shows(&mut app, "✗ interrupted");
    assert!(!shown.contains("held one"), "shown twice: {shown}");

    // The next turn, stopped with a draft in the composer.
    compose(&mut app);
    app.send_keys("C-c C-c");
    app.wait_for("the next turn", |state| state["composer"]["mark"] == "↳");
    send(&mut app, "held two", "C-c C-c");
    shows(&mut app, "↳ held two");
    compose(&mut app);
    app.send_keys(&keys("a draft"));
    app.send_keys("C-c C-k");
    echo_says(&mut app, "M-p brings it back");
    assert_eq!(text(&app.state()), "a draft");
    shows(&mut app, "✗ held two");
    compose(&mut app);
    for _ in 0.."a draft".len() {
        app.send_keys("DEL");
    }
    app.send_keys("M-p");
    app.wait_for("the message", |state| text(state) == "held two");
    assert_eq!(read(&hosted, "held two"), 1, "sent again by itself");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// `C-u C-c C-c` after a message not read: the turn is interrupted, and both are read, in the order
/// written.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_send_now_after_an_unread_message_keeps_both_in_their_order() {
    let (hosted, mut app) = started("native-steer-now");
    send(&mut app, "held first", "C-c C-c");
    hosted.read_with("held first");
    send(&mut app, "read second", "C-u C-c C-c");
    let shown = shows(&mut app, "Answered: read second");
    let (first, second) = (shown.find("〉held first"), shown.find("〉read second"));
    assert!(first.is_some() && first < second, "{shown}");
    assert!(shown.contains("✗ interrupted"), "{shown}");
    assert!(!shown.contains('↳'), "{shown}");
    assert_eq!(read(&hosted, r#""cancel_queued""#), 0, "nothing is dropped");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// A message not read yet does not hold a restart: the new instance shows it once, as unread, and
/// once `claude` reads it, as sent. It was written once.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_unread_message_is_carried_over_a_restart_and_read_there() {
    let hosted = Hosted::with("native-steer-restart", FAKE);
    let mut old = hosted.start(&[]);
    hosted.start_turn(&mut old);
    compose(&mut old);
    send(&mut old, "wait here", "C-c C-c");
    hosted.read_with("wait here");
    shows(&mut old, "↳ wait here");

    let before = hosted.flow.runtime.instances();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart_in(hosted.flow.runtime.path(), &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    show_session(&mut new);
    let shown = shows(&mut new, "↳ wait here");
    assert_eq!(shown.matches("wait here").count(), 1, "{shown}");

    hosted.go();
    let shown = shows(&mut new, "Answered: wait here");
    assert_eq!(shown.matches("〉wait here").count(), 1, "{shown}");
    assert!(!shown.contains('↳'), "{shown}");
    assert_eq!(read(&hosted, "wait here"), 1, "written twice");
    assert!(!hosted.started_again(), "a second process");
    let _ = new.exchange("exit", None);
}
