//! The tests of streaming a run's output (ADR 0191), against `sh` scripts: lines come while the
//! run goes on, a run past its limit or stopped ends with its whole process group, and what it
//! leaves running is stopped too. No real `je` runs.
//!
//! Must not depend on: a window or the UI thread; these run on the test's thread.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::{Ended, stream};
use crate::app::jejeje::results::{Chunk, Lines};

/// The limit of a run whose limit is not what is tested, for the tests that write their own `je`.
/// macOS checks each new executable file at its first run, one after another for the whole Mac,
/// so while other suites run a script just written can wait for seconds.
pub(in crate::app::jejeje) const PATIENCE: Duration = Duration::from_secs(60);

/// An empty directory of this test's own.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oso-jejeje-stream-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs `script` with `sh` in its own session, as a run of `je` is.
fn start(script: &str, dir: &Path) -> oso_platform::process::Child {
    use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
    let sh = Executable::absolute("/bin/sh").unwrap();
    let args = ["-c".into(), script.into()];
    spawn(&Spawn {
        executable: &sh,
        args: &args,
        cwd: Some(dir),
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: false,
        own_session: true,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap()
}

/// Whether the process whose ID `file` holds still runs.
fn runs(file: &Path) -> bool {
    use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
    let pid = fs::read_to_string(file).unwrap();
    let kill = Executable::absolute("/bin/kill").unwrap();
    let args = ["-0".into(), pid.trim().into()];
    let mut child = spawn(&Spawn {
        executable: &kill,
        args: &args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: false,
    })
    .unwrap();
    child.wait().unwrap().success()
}

/// Waits a little for the process whose ID `file` holds to be gone.
pub(in crate::app::jejeje) fn gone(file: &Path) -> bool {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if !runs(file) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// Runs `script` within `limit`, giving how it ended, the text shown and when each chunk came.
fn streamed(script: &str, dir: &Path, limit: Duration) -> (Ended, String, Vec<Duration>) {
    let child = start(script, dir);
    let begun = Instant::now();
    let (mut text, mut times) = (String::new(), Vec::new());
    let mut lines = Lines::default();
    let stop = AtomicBool::new(false);
    let ended = stream(child, limit, &stop, &mut lines, &mut |chunk: Chunk| {
        text.push_str(&chunk.text);
        times.push(begun.elapsed());
    });
    (ended, text, times)
}

#[test]
fn lines_come_while_the_run_goes_on_and_its_errors_after() {
    let dir = scratch("lines");
    let (ended, text, times) = streamed(
        "echo first; echo oops >&2; sleep 1; echo second",
        &dir,
        Duration::from_secs(10),
    );
    assert!(
        matches!(ended, Ended::Exited { ref status, ref error } if status.success() && error == "oops"),
        "{ended:?}"
    );
    assert_eq!(text, "first\nsecond\noops\n");
    assert!(times[0] < Duration::from_millis(800), "{times:?}");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_run_past_its_limit_ends_with_its_whole_group() {
    let dir = scratch("limit");
    let pid = dir.join("pid");
    let (ended, text, _) = streamed(
        &format!(
            "sleep 30 & echo $! > {}; echo started; sleep 30",
            pid.display()
        ),
        &dir,
        Duration::from_millis(500),
    );
    assert!(matches!(ended, Ended::TimedOut), "{ended:?}");
    assert_eq!(text, "started\n");
    assert!(gone(&pid), "the child of the run still runs");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_stopped_run_ends_at_once_with_its_whole_group() {
    let dir = scratch("stop");
    let pid = dir.join("pid");
    let child = start(
        &format!(
            "sleep 30 & echo $! > {}; echo started; sleep 30",
            pid.display()
        ),
        &dir,
    );
    let stop = AtomicBool::new(false);
    let mut lines = Lines::default();
    let begun = Instant::now();
    let ended = stream(
        child,
        Duration::from_secs(30),
        &stop,
        &mut lines,
        &mut |_| {
            stop.store(true, Ordering::Relaxed);
        },
    );
    assert!(matches!(ended, Ended::Stopped), "{ended:?}");
    assert!(begun.elapsed() < Duration::from_secs(5));
    assert!(gone(&pid), "the child of the run still runs");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_a_run_leaves_running_is_stopped_and_not_waited_for() {
    let dir = scratch("left");
    let pid = dir.join("pid");
    let begun = Instant::now();
    let (ended, text, _) = streamed(
        &format!("sleep 30 & echo $! > {}; echo done", pid.display()),
        &dir,
        Duration::from_secs(30),
    );
    assert!(
        matches!(ended, Ended::Exited { ref status, .. } if status.success()),
        "{ended:?}"
    );
    assert_eq!(text, "done\n");
    assert!(
        begun.elapsed() < Duration::from_secs(5),
        "{:?}",
        begun.elapsed()
    );
    assert!(gone(&pid), "what the run left still runs");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_failed_run_says_its_status_and_its_error_s_first_line() {
    let dir = scratch("failed");
    let (ended, text, _) = streamed(
        "echo 'Error: Test directory not found' >&2; echo more >&2; exit 1",
        &dir,
        Duration::from_secs(10),
    );
    let Ended::Exited { status, error } = ended else {
        panic!("{ended:?}");
    };
    assert_eq!(
        (status.code(), error.as_str()),
        (Some(1), "Error: Test directory not found")
    );
    assert_eq!(text, "Error: Test directory not found\nmore\n");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_stop_returns_soon_while_what_left_the_group_still_writes() {
    let dir = scratch("escaped");
    // A writer in a session of its own, out of the run's group, writing for ever.
    let child = start(
        "perl -e 'use POSIX; POSIX::setsid(); exec \"yes\"' & echo started; sleep 30",
        &dir,
    );
    let stop = AtomicBool::new(false);
    let mut lines = Lines::default();
    let begun = Instant::now();
    let ended = stream(
        child,
        Duration::from_secs(30),
        &stop,
        &mut lines,
        &mut |_| {
            stop.store(true, Ordering::Relaxed);
        },
    );
    assert!(matches!(ended, Ended::Stopped), "{ended:?}");
    assert!(
        begun.elapsed() < Duration::from_secs(5),
        "{:?}",
        begun.elapsed()
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn no_chunk_handed_on_is_larger_than_a_tick_s_share() {
    let dir = scratch("chunks");
    let (ended, text, _) = streamed(
        "yes 'sample-1: AC (1ms)' | head -c 3000000",
        &dir,
        Duration::from_secs(30),
    );
    assert!(matches!(ended, Ended::Exited { .. }), "{ended:?}");
    assert!(
        text.ends_with("[output cut at 1 MiB]\n"),
        "{}",
        &text[text.len() - 40..]
    );
    fs::remove_dir_all(&dir).unwrap();
    let dir = scratch("chunk-sizes");
    let child = start("yes 'sample-1: AC (1ms)' | head -c 3000000", &dir);
    let stop = AtomicBool::new(false);
    let mut lines = Lines::default();
    let mut largest = 0;
    stream(
        child,
        Duration::from_secs(30),
        &stop,
        &mut lines,
        &mut |chunk: Chunk| {
            largest = largest.max(chunk.text.len());
        },
    );
    assert!(largest <= super::MAX_CHUNK, "{largest}");
    fs::remove_dir_all(&dir).unwrap();
}
