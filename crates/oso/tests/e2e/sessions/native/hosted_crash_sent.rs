//! A message the person sent just before oso crashed (ADR 0312, section 4, step 7a): `claude`
//! read it through its host and has said nothing yet. The next oso on the same state directory
//! takes the session over from the host: the message shows once, as sent, `claude` read it
//! once, and the reply that follows is drawn once.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::fs;
use std::time::Duration;

use super::hosted::{self, Hosted, gone_within, show_session, shows};

/// What the person sends: words no row of oso's says.
const MESSAGE: &str = "Paint the blue door";

/// The hosted fake, whose first turn, once it echoed the message, waits for the flow's word
/// before it answers.
fn fake() -> String {
    let first = r#"        printf '%s\n' '{"type":"assistant","uuid":"a1","#;
    let wait = format!("        while [ ! -f \"$dir/go\" ]; do sleep 0.1; done\n{first}");
    let fake = hosted::FAKE.replacen(first, &wait, 1);
    assert_ne!(fake, hosted::FAKE, "the first turn waits");
    fake
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_sent_before_the_crash_shows_once_and_was_read_once() {
    let hosted = Hosted::with("hosted-crash-sent", &fake());
    let mut first = hosted.start(&[]);
    let pid = hosted.start_session_with(&mut first, MESSAGE);
    hosted.read_with(MESSAGE);
    // The CLI writes the person's message to its transcript as it reads it.
    let id = super::restart::session_id(&hosted.flow);
    hosted.transcript_of(&id, MESSAGE, None);
    hosted.owned_by(&first);
    first.crash();

    let mut next = hosted.start(&[]);
    show_session(&mut next);
    shows(&mut next, "Kept running while oso was not");
    hosted.go();
    let shown = shows(&mut next, "Second half.");
    assert_eq!(shown.matches(MESSAGE).count(), 1, "{shown}");
    let read = fs::read_to_string(hosted.flow.scratch.path().join("in.1")).unwrap();
    let times = read.lines().filter(|line| line.contains(MESSAGE)).count();
    assert_eq!(times, 1, "the fake read it {times} times:\n{read}");
    assert!(!gone_within(pid, Duration::ZERO), "its claude {pid} ended");
    assert!(!hosted.started_again(), "a second process");
    let _ = next.exchange("exit", None);
}
