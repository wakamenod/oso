//! Who has a terminal's foreground, asked of its thread as it is now (ADR 0394).
//!
//! Must not depend on: the UI.

use super::*;

fn asked(terminal: &Terminal) -> Result<Option<u32>, mpsc::RecvTimeoutError> {
    let (tell, told) = mpsc::channel();
    terminal.ask_foreground(Box::new(move |group| {
        let _ = tell.send(group);
    }));
    told.recv_timeout(Duration::from_secs(10))
}

/// The number that the screen's row starting with `name` gives.
fn number(seen: &Seen, name: &str) -> Option<u32> {
    let row = seen.screen.iter().find_map(|row| row.strip_prefix(name))?;
    row.trim().parse().ok()
}

#[test]
fn the_job_in_front_is_named_as_it_changes_and_one_behind_never() {
    // With job control each job has a group of its own, and the one waited for the foreground.
    let script = "set -m; sleep 600 & echo behind $!; \
                  sh -c 'echo front $$; read line'; echo shell $$; read line; kill %1";
    let mut seen = Seen::start(sh(script));
    seen.until(|seen| number(seen, "front").is_some());
    let (behind, front) = (number(&seen, "behind"), number(&seen, "front"));
    assert!(behind.is_some() && behind != front, "{:?}", seen.screen);
    assert_eq!(asked(&seen.terminal), Ok(front));

    seen.terminal.send(b"\r".to_vec()).unwrap();
    seen.until(|seen| number(seen, "shell").is_some());
    assert_eq!(asked(&seen.terminal), Ok(number(&seen, "shell")));
    seen.terminal.send(b"\r".to_vec()).unwrap();
}

#[test]
fn a_terminal_that_ended_tells_nothing_and_holds_nobody_up() {
    let mut seen = Seen::start(sh("exit 0"));
    seen.until(|seen| (seen.events.iter()).any(|event| matches!(event, Event::Ended(_))));
    let end = asked(&seen.terminal);
    assert_eq!(end, Err(mpsc::RecvTimeoutError::Disconnected));
}
