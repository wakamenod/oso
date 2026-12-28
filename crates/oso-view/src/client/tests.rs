//! The client's life with stand-ins for the helper (ADR 0231): shell scripts that hang, end, or
//! answer with bytes of their own at descriptor 3. Each counts its starts in a file, so a test
//! sees when no helper was started again.
//!
//! Must not depend on: the crate root's wiring; the real helper's round trip is in its own
//! crate's tests.

use std::ffi::OsString;
use std::io::Read;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use oso_platform::process::Executable;

use super::{Answer, Ask, Bounds, Job, Unavailable, Viewer, premultiply};

/// Ready (length 1, tag 1), as printf writes it to descriptor 3.
const READY: &str = r"printf '\001\000\000\000\001' >&3";

/// A file that counts a stand-in's starts, removed when dropped.
struct Starts(PathBuf);

impl Starts {
    fn new() -> Self {
        let mut name = [0u8; 8];
        oso_platform::random::fill(&mut name).unwrap();
        let name: String = name.iter().map(|byte| format!("{byte:02x}")).collect();
        Self(std::env::temp_dir().join(format!("oso-view-client-{name}")))
    }

    fn count(&self) -> usize {
        std::fs::read_to_string(&self.0).map_or(0, |text| text.lines().count())
    }
}

impl Drop for Starts {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A viewer whose helper is `script`, run by `sh` after it counts its start in `starts`, and a
/// receiver that hears each wake.
fn viewer(script: &str, starts: &Path, bounds: Bounds) -> (Viewer, mpsc::Receiver<()>) {
    let sh = Executable::absolute("/bin/sh").unwrap();
    let script = format!("echo start >> \"$1\"; {script}");
    let args: Vec<OsString> = vec![
        "-c".into(),
        script.into(),
        "sh".into(),
        starts.as_os_str().into(),
    ];
    let (sender, woken) = mpsc::channel();
    let wake = Box::new(move || {
        let _ = sender.send(());
    });
    (Viewer::start(sh, args, bounds, wake).unwrap(), woken)
}

fn null() -> std::fs::File {
    std::fs::File::open("/dev/null").unwrap()
}

fn probe(slot: u64) -> Job {
    Job {
        slot,
        file: null(),
        ask: Ask::Probe,
    }
}

/// The next `count` answers, waiting up to 10 s for them.
fn answers(viewer: &Viewer, woken: &mpsc::Receiver<()>, count: usize) -> Vec<(u64, Answer)> {
    let mut got = Vec::new();
    while got.len() < count {
        woken.recv_timeout(Duration::from_secs(10)).unwrap();
        got.extend(viewer.take());
    }
    got
}

/// The one answer to `job`, and how long it took.
fn answer(viewer: &Viewer, woken: &mpsc::Receiver<()>, job: Job) -> (Answer, Duration) {
    let started = Instant::now();
    viewer.ask(job);
    let got = answers(viewer, woken, 1);
    (got[0].1.clone(), started.elapsed())
}

/// Runs `case` with a short time for each helper, and again with a longer one while it says that
/// a stand-in was killed before it came as far as the case needs: on a busy machine `sh` can take
/// longer to start than a short time. The last try's word is not asked, so its asserts must hold.
fn with_time_enough(mut case: impl FnMut(Duration, bool) -> bool) {
    for time in [200, 1000] {
        if case(Duration::from_millis(time), false) {
            return;
        }
    }
    case(Duration::from_secs(5), true);
}

fn quick(time: Duration) -> Bounds {
    Bounds {
        time,
        memory: u64::MAX,
    }
}

#[test]
fn a_helper_that_hangs_is_killed_and_three_in_a_row_leave_none_for_a_while() {
    with_time_enough(|time, last| {
        let starts = Starts::new();
        let (viewer, woken) = viewer("exec sleep 60", &starts.0, quick(time));
        for round in 0..2 {
            let (got, took) = answer(&viewer, &woken, probe(0));
            assert_eq!(got, Answer::TimedOut, "round {round}");
            assert!(took >= time, "{took:?}");
            // Killed, not waited for: the stand-in sleeps 60 s.
            assert!(took < Duration::from_secs(30), "{took:?}");
        }
        let (got, _) = answer(&viewer, &woken, probe(0));
        assert_eq!(got, Answer::Unavailable(Unavailable::Broken));
        if starts.count() < 3 && !last {
            return false;
        }
        for _ in 0..5 {
            let (got, _) = answer(&viewer, &woken, probe(0));
            assert_eq!(got, Answer::Unavailable(Unavailable::Broken));
        }
        assert_eq!(starts.count(), 3, "none started while broken");
        true
    });
}

#[test]
fn a_helper_with_no_sandbox_is_never_started_again() {
    let starts = Starts::new();
    let (viewer, woken) = viewer("exit 3", &starts.0, Bounds::default());
    for _ in 0..2 {
        let (got, _) = answer(&viewer, &woken, probe(0));
        assert_eq!(got, Answer::Unavailable(Unavailable::NoSandbox));
    }
    assert_eq!(starts.count(), 1);
}

#[test]
fn a_helper_of_another_build_is_never_started_again() {
    let starts = Starts::new();
    let (viewer, woken) = viewer("exit 5", &starts.0, Bounds::default());
    for _ in 0..2 {
        let (got, _) = answer(&viewer, &woken, probe(0));
        assert_eq!(got, Answer::Unavailable(Unavailable::Mismatch));
    }
    assert_eq!(starts.count(), 1);
}

#[test]
fn a_helper_that_was_ready_may_hang_again_and_again() {
    // Each start adds a second line once it said that it is ready.
    let script = format!("{READY}; echo ready >> \"$1\"; exec sleep 60");
    with_time_enough(|time, last| {
        let starts = Starts::new();
        let (viewer, woken) = viewer(&script, &starts.0, quick(time));
        for round in 1..=4 {
            let (got, _) = answer(&viewer, &woken, probe(0));
            if starts.count() < 2 * round && !last {
                return false;
            }
            assert_eq!(
                got,
                Answer::TimedOut,
                "a death after it was ready is not early"
            );
        }
        assert_eq!(starts.count(), 8, "four starts, each ready");
        true
    });
}

#[test]
fn a_reply_that_names_another_request_kills_the_helper_at_once() {
    let starts = Starts::new();
    // Failed (length 9, tag 5) for request 99, which was never sent.
    let failed = r"printf '\011\000\000\000\005\143\000\000\000\000\000\000\000' >&3";
    let script = format!("{READY}; {failed}; exec sleep 60");
    let (viewer, woken) = viewer(&script, &starts.0, Bounds::default());
    let (got, took) = answer(&viewer, &woken, probe(0));
    assert_eq!(got, Answer::Failed);
    assert!(took < Duration::from_secs(2), "{took:?}");
    let (got, _) = answer(&viewer, &woken, probe(0));
    assert_eq!(got, Answer::Failed);
    assert_eq!(starts.count(), 2, "each turn had a new helper");
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_helper_past_its_memory_is_killed() {
    let starts = Starts::new();
    let bounds = Bounds {
        time: Duration::from_secs(5),
        memory: 1,
    };
    let (viewer, woken) = viewer("exec sleep 60", &starts.0, bounds);
    let (got, took) = answer(&viewer, &woken, probe(0));
    assert_eq!(got, Answer::TooMuchMemory);
    assert!(took < Duration::from_secs(2), "{took:?}");
}

#[test]
fn a_new_request_replaces_one_waiting_in_its_slot_and_closes_its_file() {
    let starts = Starts::new();
    let (viewer, woken) = viewer(
        "exec sleep 60",
        &starts.0,
        quick(Duration::from_millis(300)),
    );
    viewer.ask(probe(0));
    let (mut reader, writer) = std::io::pipe().unwrap();
    viewer.ask(Job {
        slot: 1,
        file: OwnedFd::from(writer).into(),
        ask: Ask::Probe,
    });
    viewer.ask(probe(1));
    // The replaced job's file was its pipe's only writer: the pipe has ended.
    let mut rest = Vec::new();
    assert_eq!(reader.read_to_end(&mut rest).unwrap(), 0);
    let slots: Vec<u64> = answers(&viewer, &woken, 2)
        .into_iter()
        .map(|(slot, _)| slot)
        .collect();
    assert_eq!(slots, [0, 1]);
    assert!(viewer.take().is_empty());
}

#[test]
fn pixels_are_premultiplied_rounding_to_the_nearest() {
    let mut rgba = [200, 100, 0, 255, 200, 100, 3, 128, 255, 255, 255, 0];
    premultiply(&mut rgba);
    assert_eq!(rgba, [200, 100, 0, 255, 100, 50, 2, 128, 0, 0, 0, 0]);
}
