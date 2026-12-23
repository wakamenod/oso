//! A run's thread against scripts that stand for `flutter run --machine`: told of, asked to stop,
//! signalled when it does not, and what it leaves behind. The SDK is made up, and `[flutter] sdk`
//! names it.
//!
//! Must not depend on: a real SDK, or the editor.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use oso_platform::process;

use super::super::near::Near;
use super::*;
use crate::git::TrustedRoot;

/// How long a test waits for what must come.
const WAIT: Duration = Duration::from_secs(20);
/// A grace no test waits out: a signal after it would fail the test by its wait.
const NEVER: Times = Times {
    grace: Duration::from_secs(600),
};
const SHORT: Times = Times {
    grace: Duration::from_millis(100),
};

/// Notes how it was started, and in which directory.
const HEAD: &str = "#!/bin/sh\nhere=$(dirname \"$0\")\necho \"$*|$(pwd)\" > \"$here/started\"\n";
/// An app on its way, then running.
const APP: &str = r#"
echo 'Launching a made-up app'
echo '[{"event":"app.start","params":{"appId":"a-1"}}]'
echo '[{"event":"app.started","params":{"appId":"a-1"}}]'
"#;

struct Scratch {
    dir: PathBuf,
    handle: Handle,
    told: Receiver<Ran>,
    trust: TrustedRoot,
}

impl Scratch {
    fn new(name: &str, script: &str, times: Times) -> Self {
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-run-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("proj/packages/app")).unwrap();
        fs::create_dir_all(dir.join("sdk/bin")).unwrap();
        let program = dir.join("sdk/bin/flutter");
        fs::write(&program, format!("{HEAD}{script}")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let trust = TrustedRoot::for_tests(dir.join("proj"));
        let (tell, told) = mpsc::channel();
        let handle = start(
            Start {
                project: Project {
                    trust: trust.clone(),
                    near: Near::default(),
                    sdk: Some(dir.join("sdk").display().to_string()),
                    env: Vec::new(),
                },
                directory: dir.join("proj/packages/app"),
                device: "macos".into(),
            },
            times,
            move |ran| {
                let _ = tell.send(ran);
            },
        )
        .unwrap();
        Self {
            dir,
            handle,
            told,
            trust,
        }
    }

    fn next(&self) -> Ran {
        let ran = self.told.recv_timeout(WAIT).expect("told in time");
        if matches!(ran, Ran::Text(_)) {
            self.handle.taken();
        }
        ran
    }

    fn until_started(&self) {
        while !matches!(self.next(), Ran::Started) {}
    }

    /// The text until the end, and the end.
    fn end(&self) -> (String, Ended) {
        let mut text = String::new();
        loop {
            match self.next() {
                Ran::Text(piece) => text.push_str(&piece),
                Ran::Ended(ended) => return (text, ended),
                Ran::Started => {}
            }
        }
    }

    /// The file `name` that a script writes beside itself, once it has a whole line.
    fn noted(&self, name: &str) -> String {
        let path = self.dir.join("sdk/bin").join(name);
        wait_until(|| fs::read_to_string(&path).is_ok_and(|text| text.ends_with('\n')));
        fs::read_to_string(path).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        self.handle.shared.signal(Signal::Kill);
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn wait_until(mut done: impl FnMut() -> bool) {
    let until = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < until, "in time");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Whether the process that a script noted the id of still runs.
fn runs(pid: &str) -> bool {
    process::start_time(pid.trim().parse().unwrap()).is_ok_and(|started| started.is_some())
}

#[test]
fn an_app_starts_in_its_package_writes_and_ends_when_asked() {
    // It ends at `app.stop` alone: `NEVER` is its grace.
    let script = format!(
        "{APP}echo oops >&2\nread -r line; echo \"$line\" > \"$here/asked\"\nprintf 'last words'\n"
    );
    let run = Scratch::new("app", &script, NEVER);
    run.until_started();
    run.handle.stop();
    run.handle.stop();
    let (text, ended) = run.end();
    assert_eq!(ended, Ended::Stopped);
    assert!(text.ends_with("last words\n"), "{text}");
    let started = run.noted("started");
    let directory = Path::new("proj/packages/app");
    assert_eq!(
        started.trim_end(),
        format!(
            "--suppress-analytics --no-version-check run --machine -d macos|{}",
            run.dir.join(directory).display()
        )
    );
    let asked: serde_json::Value = serde_json::from_str(&run.noted("asked")).unwrap();
    assert_eq!(asked[0]["method"], "app.stop");
    assert_eq!(asked[0]["params"], json!({"appId": "a-1"}));
}

#[test]
fn what_it_writes_is_told_and_so_is_a_failure() {
    let run = Scratch::new("fails", "echo one\necho two >&2\nexit 3\n", NEVER);
    let (text, ended) = run.end();
    assert!(text.contains("one\n") && text.contains("two\n"), "{text}");
    assert_eq!(ended, Ended::Failed("exit status: 3".into()));
    let run = Scratch::new("done", "exit 0\n", NEVER);
    assert_eq!(run.end().1, Ended::Done);
}

#[test]
fn a_build_is_ended_at_once_with_what_it_started() {
    // Begun but not started: a build goes on, in a child of the tool's.
    let script = r#"
echo '[{"event":"app.start","params":{"appId":"a-1"}}]'
sleep 300 &
echo $! > "$here/child"
wait
"#;
    let run = Scratch::new("build", script, NEVER);
    let child = run.noted("child");
    assert!(runs(&child));
    run.handle.stop();
    assert_eq!(run.end().1, Ended::Stopped);
    wait_until(|| !runs(&child));
}

#[test]
fn an_app_that_does_not_stop_is_terminated_and_then_killed() {
    let script = format!("trap 'echo got it' TERM\n{APP}while :; do sleep 0.05; done\n");
    let run = Scratch::new("stubborn", &script, SHORT);
    run.until_started();
    let asked = Instant::now();
    run.handle.stop();
    let (text, ended) = run.end();
    assert_eq!(ended, Ended::Stopped);
    assert!(text.contains("got it"), "SIGTERM came first: {text}");
    assert!(asked.elapsed() >= SHORT.grace * 2, "each after its grace");
}

#[test]
fn what_the_tool_leaves_behind_does_not_hold_its_end_and_is_left_running() {
    let script = "sleep 300 &\necho $! > \"$here/child\"\necho over\n";
    let run = Scratch::new("left", script, NEVER);
    let (text, ended) = run.end();
    assert_eq!((text.as_str(), ended), ("over\n", Ended::Done));
    let child = run.noted("child");
    assert!(runs(&child));
    let pid = child.trim().parse().unwrap();
    let started = process::start_time(pid).unwrap().unwrap();
    process::Carried::new(pid, started)
        .signal(Signal::Kill)
        .unwrap();
}

#[test]
fn a_project_no_longer_trusted_starts_nothing() {
    let run = Scratch::new("trusted", "exit 0\n", NEVER);
    run.end();
    let _ = fs::remove_file(run.dir.join("sdk/bin/started"));
    run.trust.revoke();
    let (tell, told) = mpsc::channel();
    let _again = start(
        Start {
            project: Project {
                trust: run.trust.clone(),
                near: Near::default(),
                sdk: Some(run.dir.join("sdk").display().to_string()),
                env: Vec::new(),
            },
            directory: run.dir.join("proj"),
            device: "macos".into(),
        },
        NEVER,
        move |ran| drop(tell.send(ran)),
    )
    .unwrap();
    let told = told.recv_timeout(WAIT).unwrap();
    assert!(matches!(told, Ran::Ended(Ended::NotStarted(_))), "{told:?}");
    assert!(!run.dir.join("sdk/bin/started").exists());
}

#[test]
fn at_oso_s_exit_an_app_is_asked_and_one_that_goes_on_is_terminated() {
    // One that ends as asked is not waited for past its end.
    let run = Scratch::new("leave", &format!("{APP}read -r line\n"), NEVER);
    run.until_started();
    run.handle.leave();
    let left = Instant::now();
    run.handle.end(left + WAIT);
    assert!(left.elapsed() < WAIT);
    assert!(run.handle.shared.slot().over);
    // One that does not gets its signal when the wait is over.
    let script =
        format!("trap 'echo > \"$here/term\"; exit' TERM\n{APP}while :; do sleep 0.05; done\n");
    let run = Scratch::new("goes-on", &script, NEVER);
    run.until_started();
    run.handle.leave();
    run.handle.end(Instant::now() + Duration::from_millis(50));
    run.noted("term");
}

#[test]
fn an_app_that_writes_faster_than_it_is_shown_waits_and_loses_nothing() {
    let lines = 200_000;
    let script =
        format!("i=0\nexec awk 'BEGIN {{ for (i = 0; i < {lines}; i++) print \"line \" i }}'\n");
    let run = Scratch::new("fast", &script, NEVER);
    wait_until(|| run.handle.shared.in_flight.load(Ordering::SeqCst) >= IN_FLIGHT);
    let (text, ended) = run.end();
    assert_eq!(ended, Ended::Done);
    assert_eq!(text.lines().count(), lines);
    assert!(text.ends_with(&format!("line {}\n", lines - 1)));
}
