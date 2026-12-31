//! Tests of the calls against a fake `simctl`. The program started is `/bin/sh`, whose first
//! argument, `simctl`'s place, is a script of the test's, which no test makes executable, so that
//! no test runs a file it just wrote.
//!
//! Must not depend on: Xcode or a real simulator.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use super::*;

const PHONE: &str = "0A1B2C3D-0000-4000-8000-00000000000A";
const LIST: &str = r#"{"devices":{
 "com.apple.CoreSimulator.SimRuntime.iOS-26-5":[
  {"udid":"0A1B2C3D-0000-4000-8000-00000000000A","name":"iPhone 17","state":"Shutdown","isAvailable":true},
  {"udid":"0A1B2C3D-0000-4000-8000-00000000000B","name":"iPad\u202e\n(A16)","state":"Booted","isAvailable":true},
  {"udid":"0A1B2C3D-0000-4000-8000-00000000000C","name":"Gone","state":"Shutdown","isAvailable":false},
  {"udid":"booted","name":"No UUID","state":"Booted","isAvailable":true}],
 "com.apple.CoreSimulator.SimRuntime.iOS-26-10":[
  {"udid":"0A1B2C3D-0000-4000-8000-00000000000D","name":"iPhone 18","state":"Booting","isAvailable":true}]}}"#;

pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn new(name: &str, script: &str) -> Self {
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-simctl-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("fake"), script).unwrap();
        Self(dir)
    }

    pub(super) fn simctl(&self, limit: Duration) -> Simctl {
        Simctl::fake(&self.0.join("fake"), limit)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) const LONG: Duration = Duration::from_secs(60);

pub(super) fn phone() -> Udid {
    Udid::parse(PHONE).unwrap()
}

#[test]
fn only_a_uuid_is_a_udid() {
    for not in [
        "booted",
        "",
        "all",
        "--help",
        "0A1B2C3D-0000-4000-8000-00000000000",
    ] {
        assert_eq!(Udid::parse(not), None, "{not}");
    }
    assert_eq!(Udid::parse(&PHONE.replace('-', "0")), None);
    assert_eq!(Udid::parse(&PHONE.replace('A', "é")), None);
}

#[test]
fn a_list_gives_those_on_first_then_the_newest_system_with_names_cleaned() {
    let devices = parse(LIST.as_bytes()).unwrap();
    let said: Vec<_> = (devices.iter())
        .map(|device| (device.name.as_str(), device.system.as_str(), device.power))
        .collect();
    assert_eq!(
        said,
        [
            ("iPad\\u{202e}\\u{a}(A16)", "iOS 26.5", Power::On),
            ("iPhone 18", "iOS 26.10", Power::Booting),
            ("iPhone 17", "iOS 26.5", Power::Off),
        ]
    );
    assert_eq!(parse(b"{}"), None);
    assert_eq!(parse(b"no list"), None);
}

/// Each call's words, and that all but the list name the device by its UDID.
#[test]
fn each_call_names_its_device_by_its_udid() {
    let script =
        "echo \"$*\" >> \"$0.log\"\n[ \"$1\" = list ] && echo '{\"devices\":{}}'\nexit 0\n";
    let scratch = Scratch::new("words", script);
    let (simctl, handle) = (scratch.simctl(LONG), Handle::default());
    assert_eq!(simctl.list(&handle), Ok(Vec::new()));
    simctl.boot(&phone(), &handle).unwrap();
    simctl.wait_for_boot(&phone(), &handle, &mut || {}).unwrap();
    let into = Path::new("/nowhere/a still");
    simctl.still(&phone(), Kind::Jpeg, into, &handle).unwrap();
    simctl.still(&phone(), Kind::Png, into, &handle).unwrap();
    simctl.turn(&phone(), Way::Sideways, &handle).unwrap();
    simctl.turn(&phone(), Way::Upright, &handle).unwrap();
    simctl.shut_down(&phone(), &handle).unwrap();
    let log = fs::read_to_string(scratch.0.join("fake.log")).unwrap();
    assert_eq!(
        log.lines().collect::<Vec<_>>(),
        [
            "list -j devices available".to_owned(),
            format!("boot {PHONE}"),
            format!("bootstatus {PHONE}"),
            format!("io {PHONE} screenshot --type=jpeg --mask=black /nowhere/a still"),
            format!("io {PHONE} screenshot --type=png /nowhere/a still"),
            format!("device orientation set --device {PHONE} landscapeLeft"),
            format!("device orientation set --device {PHONE} portrait"),
            format!("shutdown {PHONE}"),
        ]
    );
}

#[test]
fn a_failure_says_why_in_its_last_line_cleaned_and_cut() {
    let scratch = Scratch::new(
        "fails",
        "echo 'An error was encountered'\nprintf 'Bad \\033[31mstate\\n\\n' >&2\nexit 4\n",
    );
    let failed = scratch.simctl(LONG).boot(&phone(), &Handle::default());
    assert_eq!(failed, Err(Failed::Said("Bad \\u{1b}[31mstate".into())));
    let failed = scratch.simctl(LONG).list(&Handle::default());
    assert!(matches!(failed, Err(Failed::Said(_))), "{failed:?}");
}

#[test]
fn a_list_without_end_is_ended() {
    let scratch = Scratch::new("endless", "exec yes '{\"devices\":'\n");
    let failed = scratch.simctl(LONG).list(&Handle::default());
    let over = Failed::Said("xcrun wrote more than oso reads".into());
    assert_eq!(failed, Err(over));
}

#[test]
fn a_call_ends_at_its_limit_and_when_stopped() {
    let scratch = Scratch::new("slow", "exec sleep 600\n");
    let limit = Duration::from_millis(200);
    let failed = scratch.simctl(limit).boot(&phone(), &Handle::default());
    assert_eq!(failed, Err(Failed::TimedOut(limit)));

    let handle = Arc::new(Handle::default());
    let stops = Arc::clone(&handle);
    let stopper = std::thread::spawn(move || {
        // Once it runs.
        while stops.ender.lock().unwrap().is_none() {
            std::thread::sleep(Duration::from_millis(5));
        }
        stops.stop();
    });
    let simctl = scratch.simctl(LONG);
    assert_eq!(
        simctl.wait_for_boot(&phone(), &handle, &mut || {}),
        Err(Failed::Stopped)
    );
    stopper.join().unwrap();
    // Stopped before it starts, nothing runs.
    assert_eq!(simctl.boot(&phone(), &handle), Err(Failed::Stopped));
    // A boot that goes on when it is stopped has its limit too.
    let failed = scratch.simctl(limit).boot_whole(&phone(), &handle);
    assert_eq!(failed, Err(Failed::TimedOut(limit)));
}

/// The text comes on standard input, whole, and in no argument.
#[test]
fn a_paste_is_on_standard_input_and_in_no_argument() {
    let script = "echo \"$* $LC_ALL\" > \"$0.log\"\ncat > \"$0.text\"\n";
    let scratch = Scratch::new("pastes", script);
    // Past what a pipe holds, with what another encoding would break.
    for text in [
        "\u{3042}\u{1f600} 'q' \"$HOME\" \\ \n-x".to_owned(),
        "abcdefg\n".repeat(100_000),
    ] {
        let pasted = (scratch.simctl(LONG)).copy(&phone(), text.clone(), &Handle::default());
        assert_eq!(pasted, Ok(()));
        let read = |name| fs::read_to_string(scratch.0.join(name)).unwrap();
        assert_eq!(read("fake.log"), format!("pbcopy {PHONE} en_US.UTF-8\n"));
        assert!(read("fake.text") == text, "whole");
    }
}

#[test]
fn a_paste_that_fails_says_nothing_of_what_was_written() {
    for (name, script, said) in [
        ("paste-prints", "cat\ncat >&2\nexit 1\n", "simctl failed"),
        // It reads none of it.
        ("paste-shut", "echo SECRET >&2\nexit 3\n", "simctl failed"),
        ("paste-hangs", "exec sleep 600\n", "xcrun took too long"),
    ] {
        let limit = if name == "paste-hangs" {
            Duration::from_millis(300)
        } else {
            LONG
        };
        let text = "SECRET ".repeat(50_000);
        let failed =
            (Scratch::new(name, script).simctl(limit)).copy(&phone(), text, &Handle::default());
        assert_eq!(failed, Err(said), "{name}");
    }
}
