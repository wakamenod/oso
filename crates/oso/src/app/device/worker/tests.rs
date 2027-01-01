//! Tests of the devices' thread against a fake `simctl`: `/bin/sh` runs a script of the test's,
//! which notes each call and answers from files beside it.
//!
//! Must not depend on: Xcode or a real simulator.

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use super::super::emulator::sdk::Places;
use super::super::simctl::Simctl;
use super::super::which::{DeviceId, Udid};
use super::*;

const PHONE: &str = "0A1B2C3D-0000-4000-8000-00000000000A";
const LONG: Duration = Duration::from_secs(60);

/// What each fake does: notes its words, then `list` gives the file `list`, `io` writes `still`
/// or fails, and the others end as the files `boot`, `bootstatus` and `shutdown` say, if there.
const FAKE: &str = r#"
at=${0%/*}
echo "$*" >> "$at/calls"
case $1 in
  list) cat "$at/list" ;;
  io) [ -f "$at/still" ] || { echo "no screen" >&2; exit 1; }
      for into; do :; done; cat "$at/still" > "$into" ;;
  *) [ ! -f "$at/$1" ] || . "$at/$1" ;;
esac
"#;

struct Fake {
    dir: PathBuf,
    worker: Option<Worker>,
    told: Receiver<Told>,
}

impl Fake {
    fn new(name: &str) -> Self {
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-devices-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("state")).unwrap();
        fs::write(dir.join("fake"), FAKE).unwrap();
        let (tell, told) = channel();
        let simctl = Simctl::fake(&dir.join("fake"), LONG);
        // No SDK is looked for.
        let emulators = Emulators::new(None, Places::new());
        let worker = Worker::start((simctl, emulators), Some(dir.join("state")), move |of| {
            let _ = tell.send(of);
        });
        let fake = Self {
            dir,
            worker: Some(worker.unwrap()),
            told,
        };
        fake.lists("Shutdown");
        fake
    }

    /// The list says that the phone is in `state`; with none, that there is no phone.
    fn lists(&self, state: &str) {
        let phone = format!(r#"{{"udid":"{PHONE}","name":"iPhone 17","state":"{state}"}}"#);
        let phone = if state.is_empty() { "" } else { &phone };
        let list =
            format!(r#"{{"devices":{{"com.apple.CoreSimulator.SimRuntime.iOS-26-5":[{phone}]}}}}"#);
        fs::write(self.dir.join("list"), list).unwrap();
    }

    fn does(&self, call: &str, script: &str) {
        fs::write(self.dir.join(call), script).unwrap();
    }

    fn send(&mut self, job: Job) -> Arc<Handle> {
        self.worker.as_mut().unwrap().send(job)
    }

    /// Waits until a call has written `file`.
    fn waits_for(&self, file: &str) {
        let begun = std::time::Instant::now();
        while !self.dir.join(file).exists() {
            assert!(begun.elapsed() < LONG);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn told(&self) -> Told {
        self.told.recv_timeout(LONG).unwrap()
    }

    fn calls(&self) -> Vec<String> {
        let calls = fs::read_to_string(self.dir.join("calls")).unwrap_or_default();
        calls.lines().map(str::to_owned).collect()
    }

    /// What is left under the state directory.
    fn left(&self) -> Vec<PathBuf> {
        let mut left = Vec::new();
        let mut look = vec![self.dir.join("state")];
        while let Some(dir) = look.pop() {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                if entry.file_type().unwrap().is_dir() {
                    look.push(entry.path());
                }
                left.push(entry.path());
            }
        }
        left
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.leave();
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn phone() -> DeviceId {
    DeviceId::Simulator(Udid::parse(PHONE).unwrap())
}

fn text(mut file: File) -> String {
    let mut text = String::new();
    file.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn a_boot_is_told_twice_and_the_other_jobs_go_on_meanwhile() {
    let mut fake = Fake::new("boot");
    fake.does(
        "bootstatus",
        r#"touch "$at/waiting"; while [ ! -f "$at/up" ]; do sleep 0.05; done"#,
    );
    fake.send(Job::Boot(phone()));
    assert!(matches!(fake.told(), Told::TurnedOn(id, None) if id == phone()));
    // Each call is a process that notes itself as it starts: `list` could be there first.
    fake.waits_for("waiting");
    fake.send(Job::List(Asked::All(Whose::Pane, None)));
    assert!(
        matches!(fake.told(), Told::Listed { whose: Whose::Pane, simulators: Some(Ok(list)), emulators: Some(Ok(none)) } if list.len() == 1 && none.is_empty())
    );
    fake.does("up", "");
    assert!(matches!(fake.told(), Told::Up(_, Ok(true))));
    assert_eq!(
        fake.calls(),
        [
            format!("boot {PHONE}"),
            format!("bootstatus {PHONE}"),
            "list -j devices available".into(),
        ]
    );
}

#[test]
fn a_stopped_wait_leaves_the_boot_and_one_that_is_on_already_is_not_osos() {
    let mut fake = Fake::new("stop");
    fake.does("bootstatus", "exec sleep 60");
    let boot = fake.send(Job::Boot(phone()));
    assert!(matches!(fake.told(), Told::TurnedOn(..)));
    boot.stop();
    assert!(matches!(fake.told(), Told::Up(_, Ok(false))));
    fake.does("boot", "echo 'current state: Booted' >&2; exit 149");
    fake.lists("Booted");
    fake.send(Job::Boot(phone()));
    assert!(matches!(fake.told(), Told::Up(_, Ok(true))));
    fake.lists("Shutdown");
    fake.send(Job::Boot(phone()));
    let Told::Up(_, Err(why)) = fake.told() else {
        panic!("it did not turn on");
    };
    assert_eq!(why, "current state: Booted");
    assert!(!fake.calls().iter().any(|call| call.starts_with("shutdown")));
}

#[test]
fn a_wait_stopped_while_the_boot_is_asked_for_leaves_the_boot() {
    let mut fake = Fake::new("asked");
    fake.does("boot", r#"while [ ! -f "$at/asked" ]; do sleep 0.05; done"#);
    let boot = fake.send(Job::Boot(phone()));
    fake.waits_for("calls");
    boot.stop();
    boot.stop();
    // As `k` asks for once it stopped the wait.
    fake.send(Job::ShutDown(phone(), None));
    fake.does("asked", "");
    let told = fake.told();
    assert!(matches!(told, Told::TurnedOn(..)), "{told:?}");
    assert!(matches!(fake.told(), Told::Up(_, Ok(false))));
    assert!(matches!(fake.told(), Told::Down(_, Ok(()))));
    assert_eq!(
        fake.calls(),
        [format!("boot {PHONE}"), format!("shutdown {PHONE}")]
    );
}

#[test]
fn an_exit_ends_the_boot_asked_for_and_starts_none() {
    let mut fake = Fake::new("exit");
    fake.does("boot", r#"echo $$ > "$at/pid"; exec sleep 60"#);
    fake.send(Job::Boot(phone()));
    fake.waits_for("pid");
    fake.send(Job::Boot(phone()));
    let begun = std::time::Instant::now();
    fake.worker.take().unwrap().leave();
    for _ in 0..2 {
        let told = fake.told();
        assert!(matches!(told, Told::Up(_, Err(_))), "{told:?}");
    }
    assert!(begun.elapsed() < LONG / 2);
    assert_eq!(fake.calls(), [format!("boot {PHONE}")]);
}

#[test]
fn a_still_comes_open_and_its_file_is_gone() {
    let mut fake = Fake::new("still");
    fake.does("still", "picture");
    fake.send(Job::Still(phone()));
    let Told::Still(_, Ok(file)) = fake.told() else {
        panic!("a still");
    };
    assert_eq!(text(file), "picture");
    assert!(
        fake.left().iter().all(|path| path.is_dir()),
        "{:?}",
        fake.left()
    );
    let calls = fake.calls();
    assert!(calls[0].starts_with(&format!("io {PHONE} screenshot --type=jpeg --mask=black /")));
    fake.worker.take().unwrap().leave();
    let own = format!("{}", std::process::id());
    let ours = |path: &PathBuf| {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().contains(&own))
    };
    assert!(!fake.left().iter().any(ours), "its directory goes with it");
}

#[test]
fn a_failed_still_says_what_became_of_the_device_after_one_look() {
    let mut fake = Fake::new("lost");
    for (state, lost) in [
        ("Shutdown", Lost::Off),
        ("Booting", Lost::Booting),
        ("", Lost::Gone),
        ("Booted", Lost::Failed("no screen".into())),
    ] {
        fake.lists(state);
        let before = fake.calls().len();
        fake.send(Job::Still(phone()));
        let Told::Still(_, Err(became)) = fake.told() else {
            panic!("no still");
        };
        assert_eq!(became, lost);
        assert_eq!(fake.calls().len(), before + 2, "the still and one list");
    }
}

#[test]
fn a_picture_is_saved_to_a_new_file_only() {
    let mut fake = Fake::new("save");
    fake.does("still", "picture");
    let path = fake.dir.join("saved.png");
    for whole in [true, false] {
        fake.send(Job::Save(phone(), path.clone()));
        let Told::Saved(to, saved) = fake.told() else {
            panic!("saved, or not");
        };
        assert_eq!((to, saved.is_ok()), (path.clone(), whole));
        assert_eq!(fs::read_to_string(&path).unwrap(), "picture");
        fake.does("still", "another");
    }
    let link = fake.dir.join("link.png");
    std::os::unix::fs::symlink(fake.dir.join("elsewhere"), &link).unwrap();
    fake.send(Job::Save(phone(), link));
    assert!(matches!(fake.told(), Told::Saved(_, Err(_))));
    assert!(!fake.dir.join("elsewhere").exists());
    assert!(
        fake.calls()[0].contains("screenshot --type=png /"),
        "no mask"
    );
}

#[test]
fn an_exit_ends_a_wait_at_once() {
    let mut fake = Fake::new("leave");
    fake.does("bootstatus", r#"echo $$ > "$at/pid"; exec sleep 60"#);
    fake.send(Job::Boot(phone()));
    assert!(matches!(fake.told(), Told::TurnedOn(..)));
    fake.waits_for("pid");
    let begun = std::time::Instant::now();
    fake.worker.take().unwrap().leave();
    assert!(begun.elapsed() < LONG / 2);
}

/// Boots are waited for one after another. The second's wait ends as it is stopped, not after the first.
#[test]
fn a_wait_behind_another_is_stopped_at_once() {
    let mut fake = Fake::new("two-boots");
    let other = Udid::parse(&PHONE.replace("00000000000A", "00000000000B")).unwrap();
    let other = DeviceId::Simulator(other);
    fake.does(
        "bootstatus",
        r#"while [ ! -e "$at/go" ]; do sleep 0.02; done"#,
    );
    fake.send(Job::Boot(phone()));
    let second = fake.send(Job::Boot(other.clone()));
    for id in [phone(), other.clone()] {
        assert!(matches!(fake.told(), Told::TurnedOn(on, _) if on == id));
    }
    second.stop();
    assert!(matches!(fake.told(), Told::Up(id, Ok(false)) if id == other));
    fs::write(fake.dir.join("go"), "").unwrap();
    assert!(matches!(fake.told(), Told::Up(id, Ok(true)) if id == phone()));
    let waited = format!("bootstatus {PHONE}");
    let waits = (fake.calls().into_iter()).filter(|call| call.starts_with("bootstatus"));
    assert_eq!(waits.collect::<Vec<_>>(), [waited]);
}
