//! A native session whose `claude -p` ends in `oso-restart`'s gap, after the instance going
//! handed its pipes over and before the new instance takes it over (a dev build's
//! `OSO_DEV_CARRIED_ENDED`, which has the new instance end it as the state comes; ADR 0281,
//! section 6 and step 6): the new instance finds it ended, says so, and resumes it with
//! `--resume`, as part 4c's are.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::ffi::OsStr;
use std::time::{Duration, Instant};

use super::super::super::harness::{App, sockets};
use super::carried_streaming::{messages, transcript_shows, under_way};
use super::{in_composer, tracked};

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_process_that_ends_in_the_gap_is_resumed_in_the_new_instance() {
    let ended = [("OSO_DEV_CARRIED_ENDED", OsStr::new("1"))];
    let (flow, mut old, pid, id) = under_way("native-carried-ended", &ended);
    flow.scratch.write("go", b"");
    transcript_shows(&mut old, "second half");
    old.wait_for("the turn ended", |state| tracked(state) != "working");

    let before = sockets();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart(&before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();

    // Resumed by its id, with a second run, and said so.
    let run = flow.wait_for_file("run.2");
    assert!(run.contains(&format!("arg --resume={id}")), "{run}");
    new.wait_for("the session shown again", |state| {
        state["buffer"]["name"] == "*claude: proj*" || in_composer(state)
    });
    let said = messages(&mut new);
    assert!(
        said.contains("claude ended during oso-restart: resumed"),
        "{said}"
    );
    let since = Instant::now();
    while oso_platform::process::start_time(pid).unwrap().is_some() {
        assert!(since.elapsed() < Duration::from_secs(5), "{pid} runs on");
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = new.exchange("exit", None);
}
