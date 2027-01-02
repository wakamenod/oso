//! The daemon's thread against a script that stands for `flutter daemon`: asked, stopped when
//! idle, ended by itself, and an emulator waited for. The SDK is made up, and `[flutter] sdk`
//! names it.
//!
//! Must not depend on: a real SDK, or the editor.

use std::fs;
use std::path::Path;
use std::sync::mpsc::Receiver;

use oso_platform::process;

use super::super::near::Near;
use super::super::simulators::Simulator;
use super::super::wire::{Device, Emulator};
use super::*;
use crate::git::TrustedRoot;

/// How long a test waits for what must come.
const WAIT: Duration = Duration::from_secs(20);

/// The start of every script: notes that it started, and how it was started.
const HEAD: &str = "#!/bin/sh\nhere=$(dirname \"$0\")\necho \"$$ $*\" >> \"$here/started\"\n";

/// Answers each request by its method, and says when its input closed.
const ANSWERS: &str = r#"
echo 'Welcome to a made-up tool'
while read -r line; do
  id=$(echo "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')
  case "$line" in
    *getDevices*) echo "[{\"id\":$id,\"result\":[{\"id\":\"macos\",\"name\":\"macOS\",\"platform\":\"darwin\"}]}]" ;;
    *getEmulators*) echo "[{\"id\":$id,\"result\":[{\"id\":\"Pixel\",\"name\":\"Pixel 8\",\"platformType\":\"android\"}]}]" ;;
    *launch*) echo "[{\"id\":$id}]"
      echo '[{"event":"device.added","params":{"id":"emulator-5554","name":"Pixel 8","emulatorId":"Pixel"}}]' ;;
    *) echo "[{\"id\":$id}]" ;;
  esac
done
echo closed >> "$here/closed"
"#;

struct Scratch {
    dir: PathBuf,
    daemon: Daemon,
    told: Receiver<Told>,
}

impl Scratch {
    fn new(name: &str, script: &str, times: Times) -> Self {
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-daemon-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("proj")).unwrap();
        fs::write(dir.join("proj/pubspec.yaml"), "name: x\n").unwrap();
        fs::create_dir_all(dir.join("sdk/bin")).unwrap();
        let program = dir.join("sdk/bin/flutter");
        crate::loopback::script::write_linked(&program, &format!("{HEAD}{script}"));
        let (tell, told) = mpsc::channel();
        let daemon = Daemon::start(times, move |event| {
            let _ = tell.send(event);
        })
        .unwrap();
        Self { dir, daemon, told }
    }

    fn trust(&self) -> TrustedRoot {
        TrustedRoot::for_tests(self.dir.join("proj"))
    }

    fn project(&self, trust: TrustedRoot) -> Project {
        Project {
            trust,
            near: Near::default(),
            sdk: Some(self.dir.join("sdk").display().to_string()),
            env: Vec::new(),
        }
    }

    fn ask(&self, number: u64, trust: TrustedRoot) {
        self.daemon.send(Job::Ask {
            number,
            project: Box::new(self.project(trust)),
        });
    }

    /// What `pick` makes of what is told, once it makes anything.
    fn until<T>(&self, mut pick: impl FnMut(Told) -> Option<T>) -> T {
        let until = Instant::now() + WAIT;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let told = self.told.recv_timeout(left).expect("told in time");
            if let Some(picked) = pick(told) {
                return picked;
            }
        }
    }

    fn whole(&self) -> (Vec<Device>, Vec<Emulator>) {
        self.until(|told| match told {
            Told::Listed {
                devices,
                emulators,
                whole: true,
            } => Some((devices?, emulators?)),
            Told::Failed { why, .. } => panic!("{why}"),
            _ => None,
        })
    }

    /// Asks again and again until both lists are told: each question starts the idle time anew,
    /// so a daemon slow to start on a busy machine is not stopped before it answers.
    fn ask_until_whole(&self) {
        let until = Instant::now() + WAIT;
        while Instant::now() < until {
            self.ask(1, self.trust());
            let again = Instant::now() + Duration::from_millis(200);
            while let Ok(told) = (self.told).recv_timeout(again - Instant::now().min(again)) {
                match told {
                    Told::Listed { whole: true, .. } => return,
                    Told::Failed { why, .. } => panic!("{why}"),
                    _ => {}
                }
            }
        }
        panic!("the lists are not told in time");
    }

    fn failed(&self) -> (u64, String) {
        self.until(|told| match told {
            Told::Failed { number, why } => Some((number, why)),
            _ => None,
        })
    }

    fn started(&self) -> usize {
        read(&self.dir.join("sdk/bin/started")).lines().count()
    }

    /// Waits until every daemon was reaped.
    fn reaped(&self) {
        let until = Instant::now() + WAIT;
        while !locked(&self.daemon.children).is_empty() {
            assert!(Instant::now() < until, "a daemon goes on");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        self.daemon.leave();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn short() -> Times {
    Times {
        idle: Duration::from_secs(60),
        grace: Duration::from_millis(200),
        launch: Duration::from_secs(60),
        listed: Duration::from_secs(60),
        look: Duration::from_millis(50),
    }
}

#[test]
fn it_tells_the_package_and_the_lists_and_one_daemon_serves_again() {
    let s = Scratch::new("asks", ANSWERS, Times::default());
    s.ask(1, s.trust());
    let name = s.until(|told| match told {
        Told::Placed { number: 1, place } => Some(place.unwrap().name),
        _ => None,
    });
    assert_eq!(name, "proj");
    let (devices, emulators) = s.whole();
    assert_eq!((&*devices[0].id, &*emulators[0].id), ("macos", "Pixel"));
    s.ask(2, s.trust());
    s.whole();
    assert_eq!(s.started(), 1);
    let args = read(&s.dir.join("sdk/bin/started"));
    assert!(
        args.ends_with(" --suppress-analytics --no-version-check daemon\n"),
        "{args}"
    );
}

#[test]
fn an_idle_daemon_ends_by_its_input_s_end_and_the_next_question_starts_another() {
    let idle = Times {
        idle: Duration::from_secs(1),
        grace: WAIT,
        ..short()
    };
    let s = Scratch::new("idle", ANSWERS, idle);
    s.ask_until_whole();
    s.reaped();
    assert_eq!(read(&s.dir.join("sdk/bin/closed")), "closed\n");
    // What the first one told is not the second's answer.
    while s.told.try_recv().is_ok() {}
    s.ask_until_whole();
    assert_eq!(s.started(), 2);
}

#[test]
fn one_that_ignores_its_input_and_sigterm_is_killed() {
    let deaf = "trap '' TERM\nexec 0</dev/null\nwhile :; do sleep 0.05; done\n";
    let s = Scratch::new("deaf", deaf, short());
    s.ask(1, s.trust());
    s.until(|told| matches!(told, Told::Listed { .. }).then_some(()));
    s.daemon.send(Job::Stop);
    s.reaped();
}

/// What the daemon started, as an Android emulator is, stays: signals go to it alone.
#[test]
fn what_it_started_outlives_it() {
    let parent = "sleep 30 >/dev/null 2>&1 </dev/null &\necho $! > \"$here/child\"\ntrap '' TERM\nwhile :; do sleep 0.05; done\n";
    let s = Scratch::new("child", parent, short());
    s.ask(1, s.trust());
    let child = s.dir.join("sdk/bin/child");
    let until = Instant::now() + WAIT;
    while !read(&child).ends_with('\n') {
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(5));
    }
    s.daemon.send(Job::Stop);
    s.reaped();
    let pid: u32 = read(&child).trim().parse().unwrap();
    let started = process::start_time(pid)
        .unwrap()
        .expect("the child goes on");
    process::Carried::new(pid, started)
        .signal(process::Signal::Kill)
        .unwrap();
}

#[test]
fn one_that_ends_by_itself_says_why_and_another_can_start() {
    let broken = "echo 'no git\u{1b}[0m' >&2\nexit 3\n";
    let s = Scratch::new("ends", broken, short());
    s.ask(7, s.trust());
    let (number, why) = s.failed();
    assert_eq!(number, 7);
    assert_eq!(why, "flutter daemon ended: no git\\u{1b}[0m");
    s.ask(8, s.trust());
    assert_eq!(s.failed().0, 8);
    assert_eq!(s.started(), 2);
}

/// One that ended before its first question was written: the one who asked is told all the same.
#[test]
fn one_that_ends_before_it_is_asked_anything_fails_the_job_it_was_started_for() {
    let s = Scratch::new("ends-first", "echo 'no git' >&2\nexit 3\n", short());
    let (input, _waiting) = mpsc::channel();
    let (tell, told) = mpsc::channel();
    let mut keeper = Keeper {
        input,
        children: Children::default(),
        times: short(),
        tell: Box::new(move |event| drop(tell.send(event))),
        started: 0,
        running: None,
        ending: Vec::new(),
    };
    let project = s.project(s.trust());
    let found = project.flutter().unwrap();
    keeper.running = Some(keeper.spawn(&found, &project, 8).unwrap());
    let until = Instant::now() + WAIT;
    while (locked(&keeper.children)[0].1.try_wait().unwrap()).is_none() {
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(5));
    }
    keeper.write(Question::Enable);
    assert!(keeper.running.is_none(), "it took nothing");
    while !keeper.ending.is_empty() {
        assert!(Instant::now() < until);
        keeper.look_at_ending(Instant::now());
        thread::sleep(Duration::from_millis(5));
    }
    let failed = told.try_iter().find_map(|told| match told {
        Told::Failed { number, why } => Some((number, why)),
        _ => None,
    });
    assert_eq!(failed, Some((8, "flutter daemon ended: no git".into())));
}

#[test]
fn nothing_starts_once_the_trust_is_taken_back() {
    let s = Scratch::new("trust", ANSWERS, short());
    let trust = s.trust();
    trust.revoke();
    s.ask(1, trust);
    assert_eq!(s.failed(), (1, "the project is no longer trusted".into()));
    assert_eq!(s.started(), 0);
}

#[test]
fn an_emulator_is_told_of_once_it_is_up() {
    let s = Scratch::new("launch", ANSWERS, short());
    s.ask(1, s.trust());
    s.whole();
    let launch = |number, emulator: &str| Job::Launch {
        number,
        trust: s.trust(),
        emulator: emulator.into(),
    };
    s.daemon.send(launch(2, "Pixel"));
    let up = s.until(|told| match told {
        Told::Up { number: 2, device } => Some(device),
        _ => None,
    });
    assert_eq!(up.id, "emulator-5554");
}

#[test]
fn an_emulator_that_never_comes_up_is_given_up() {
    let times = Times {
        launch: Duration::from_millis(300),
        ..short()
    };
    let s = Scratch::new("late", ANSWERS, times);
    s.ask(1, s.trust());
    s.whole();
    s.daemon.send(Job::Launch {
        number: 2,
        trust: s.trust(),
        emulator: "Other".into(),
    });
    assert_eq!(s.failed(), (2, "The emulator did not come up".into()));
}

/// Lists the simulator `UDID` from the third question on.
const LATE_SIMULATOR: &str = r#"
asked=0
while read -r line; do
  id=$(echo "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')
  case "$line" in
    *getDevices*) asked=$((asked + 1)); list=
      [ $asked -lt 3 ] || list='{"id":"UDID","name":"iPhone 17","platform":"ios","emulatorId":"apple_ios_simulator"}'
      echo "[{\"id\":$id,\"result\":[$list]}]" ;;
    *getEmulators*) echo "[{\"id\":$id,\"result\":[]}]" ;;
    *) echo "[{\"id\":$id}]" ;;
  esac
done
"#;

fn awaits(s: &Scratch, device: &str) {
    s.daemon.send(Job::Await {
        number: 2,
        trust: s.trust(),
        simulator: Simulator {
            id: device.into(),
            name: "iPhone 17".into(),
            system: "iOS 26.5".into(),
            on: true,
            android: false,
        },
    });
}

#[test]
fn a_simulator_is_told_of_once_flutter_lists_it() {
    let s = Scratch::new("simulator", LATE_SIMULATOR, short());
    s.ask(1, s.trust());
    s.whole();
    awaits(&s, "UDID");
    let up = s.until(|told| match told {
        Told::Up { number: 2, device } => Some(device),
        _ => None,
    });
    assert_eq!((&*up.id, &*up.name), ("UDID", "iPhone 17"));
}

#[test]
fn a_simulator_that_flutter_never_lists_is_given_up_and_nothing_is_launched() {
    let times = Times {
        listed: Duration::from_millis(300),
        ..short()
    };
    let s = Scratch::new("unlisted", ANSWERS, times);
    s.ask(1, s.trust());
    s.whole();
    awaits(&s, "UDID");
    let why = "iPhone 17 is on, but Flutter does not list it";
    assert_eq!(s.failed(), (2, why.into()));
}
