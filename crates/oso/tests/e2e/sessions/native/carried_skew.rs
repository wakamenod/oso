//! `oso-restart` meets a new oso that cannot take a running native session over (a dev build's
//! `OSO_DEV_NEXT_NO_NATIVE_PIPES`, as an older build; ADR 0281, section 6 and step 6): the
//! instance going stays, and waits as part 4b does for the session's turn to end, saying why.
//! Once the turn ends, it restarts the way of part 4c: the session ends here, and the new
//! instance resumes it with `--resume`.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::ffi::OsStr;
use std::time::{Duration, Instant};

use super::super::super::harness::{App, sockets};
use super::carried_streaming::{messages, transcript_shows, under_way};
use super::tracked;

/// What the instance going says while it waits.
const WAITS: &str = "the new oso cannot take a running session over: oso-restart waits for \
                     *claude: proj* to be idle";

/// What the echo area says as the channel comes on for hosted sessions' oso tools.
const SESSIONS_CHANNEL: &str = "Agent channel on for the session's oso tools";

/// What it says as the channel comes on as the person's own.
const PERSONS_CHANNEL: &str = "Agent channel on: each agent asks you first";

/// Waits until `*Messages*` says `what`: the echo gives way at once to the channel's coming
/// back on.
fn said_in_messages(app: &mut App, what: &str) {
    let since = Instant::now();
    loop {
        let said = messages(app);
        if said.contains(what) {
            return;
        }
        assert!(since.elapsed() < Duration::from_secs(20), "{said}");
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// Waits until no instance in `sockets()` but `before`'s runs: the new one refused is gone.
fn refused_one_gone(before: &[u32]) {
    let since = Instant::now();
    while (sockets().into_iter())
        .filter(|pid| !before.contains(pid))
        .any(|pid| oso_platform::process::start_time(pid).is_ok_and(|start| start.is_some()))
    {
        assert!(since.elapsed() < Duration::from_secs(20), "it stays");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_older_new_oso_has_the_restart_wait_for_the_turn_then_resume_the_session() {
    let next = [("OSO_DEV_NEXT_NO_NATIVE_PIPES", OsStr::new("1"))];
    let (flow, mut old, pid, id) = under_way("native-carried-skew", &next);
    let before = sockets();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    refused_one_gone(&before);
    // The channel came back meanwhile, and the echo area still says why the restart waits.
    // Read before any key, which would clear it.
    old.wait_for("the wait said again", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains(WAITS))
    });
    // It came back as it was, only for the session's oso tools.
    said_in_messages(&mut old, WAITS);
    let said = messages(&mut old);
    assert_eq!(said.matches(SESSIONS_CHANNEL).count(), 2, "{said}");
    assert!(!said.contains(PERSONS_CHANNEL), "{said}");
    assert_eq!(tracked(&old.state()), "working", "the turn goes on");

    // The turn ends here; then the session ends, and the new instance resumes it.
    let before = sockets();
    flow.scratch.write("go", b"");
    transcript_shows(&mut old, "second half");
    let mut new = App::started_by_a_restart(&before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    let run = flow.wait_for_file("run.2");
    assert!(run.contains(&format!("arg --resume={id}")), "{run}");
    let since = Instant::now();
    while oso_platform::process::start_time(pid).unwrap().is_some() {
        assert!(since.elapsed() < Duration::from_secs(5), "{pid} runs on");
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = new.exchange("exit", None);
}
