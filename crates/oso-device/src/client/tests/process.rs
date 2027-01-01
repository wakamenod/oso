//! Tests of a helper's process, with a shell in its place: how it ends, and what it started with it.
//!
//! Must not depend on: the helper itself.

use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_platform::process::{Executable, start_time};

use super::{PATIENCE, TIMES, fakes};
use crate::client::launch;
use crate::message::PROTOCOL_VERSION;

#[test]
fn a_helpers_process_is_killed_and_reaped_when_its_picture_goes() {
    // Its hello, and a sleep that reads nothing and so does not see its channel close. The second
    // takes touches too, so it gets a moment to end by itself, which it does not.
    let hello = format!(r"\005\000\000\000\001\{PROTOCOL_VERSION:03o}\000\000\000");
    for (hands, says) in [(None, ""), (Some(true), r"\002\000\000\000\010\001")] {
        let script = format!("printf '{hello}{says}' >&3; exec sleep 60");
        let mut fakes = fakes(TIMES, |_, _| {});
        fakes.lives.launch = Arc::new(move |udid, xcode, _| {
            let sh = Executable::absolute("/bin/sh").unwrap();
            let args = [
                "-c".into(),
                script.clone().into(),
                udid.into(),
                xcode.unwrap().to_owned(),
            ];
            launch(&sh, &args).map(|(child, stream)| (Some(child), stream))
        });
        let live = fakes.live();
        let until = Instant::now() + PATIENCE;
        let pid = loop {
            let seen = live.0.0.seen();
            let child = (seen.running.as_ref()).and_then(|running| running.child.as_ref());
            if let Some(child) = child.filter(|_| seen.hands == hands) {
                break child.id();
            }
            drop(seen);
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(start_time(pid).unwrap().is_some());
        drop(live);
        while start_time(pid).is_ok_and(|started| started.is_some()) {
            assert!(Instant::now() < until, "it runs on");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn what_a_helper_started_ends_with_it() {
    let at = std::env::temp_dir().join(format!("oso-device-group-{}", std::process::id()));
    std::fs::create_dir_all(&at).unwrap();
    // The first is killed when its picture goes. The second ends by itself, and leaves its child, which
    // does not have the channel, as curl does not.
    for (name, then) in [("killed", "exec sleep 60"), ("ended", "exit 0")] {
        let file = at.join(name);
        let path = file.display();
        let script =
            format!("sleep 60 3>&- & echo $! > '{path}.new'; mv '{path}.new' '{path}'; {then}");
        let mut fakes = fakes(TIMES, |_, _| {});
        fakes.lives.launch = Arc::new(move |_, _, _| {
            let sh = Executable::absolute("/bin/sh").unwrap();
            let args = ["-c".into(), script.clone().into()];
            launch(&sh, &args).map(|(child, stream)| (Some(child), stream))
        });
        let live = fakes.live();
        let until = Instant::now() + PATIENCE;
        let wait = || {
            assert!(Instant::now() < until, "{name}");
            std::thread::sleep(Duration::from_millis(5));
        };
        let started = loop {
            if let Ok(pid) = std::fs::read_to_string(&file) {
                break pid.trim().parse::<u32>().unwrap();
            }
            wait();
        };
        if name == "killed" {
            assert!(start_time(started).unwrap().is_some());
            drop(live);
        }
        while start_time(started).is_ok_and(|started| started.is_some()) {
            wait();
        }
    }
    let _ = std::fs::remove_dir_all(&at);
}
