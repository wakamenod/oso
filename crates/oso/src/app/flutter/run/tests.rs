//! A run's thread against scripts that stand for `flutter run --machine`: told of, asked to stop,
//! signalled when it does not, and what it leaves behind. The SDK is made up, and `[flutter] sdk`
//! names it.
//!
//! Must not depend on: a real SDK, or the editor.

use std::fs;
use std::path::Path;

use oso_platform::process;

use super::super::daemon::Project;
use super::super::near::Near;
use super::*;
use crate::git::TrustedRoot;

/// How long a test waits for what must come: long, as a busy computer can take half a minute.
const WAIT: Duration = Duration::from_secs(150);
/// A grace no test waits out: a signal after it would fail the test by its wait.
const NEVER: Times = Times {
    grace: Duration::from_secs(600),
};
/// A grace a test waits out, in which a script on a busy computer can still answer a signal.
const SHORT: Times = Times {
    grace: Duration::from_secs(1),
};

/// Notes how it was started, and in which directory.
const HEAD: &str = "#!/bin/sh\nhere=$(dirname \"$0\")\necho \"$# $*|$(pwd)\" > \"$here/started\"\n";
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
        let what = What::App {
            device: "macos".into(),
            arguments: vec!["--flavor".into(), "a b".into()],
        };
        Self::of(name, script, times, what)
    }

    fn of(name: &str, script: &str, times: Times, what: What) -> Self {
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-run-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("proj/packages/app")).unwrap();
        fs::create_dir_all(dir.join("sdk/bin")).unwrap();
        let program = dir.join("sdk/bin/flutter");
        crate::loopback::script::write_linked(&program, &format!("{HEAD}{script}"));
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
                what,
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
        loop {
            match self.next() {
                Ran::Started => return,
                Ran::Ended(ended) => panic!("it ended before it started: {ended:?}"),
                _ => {}
            }
        }
    }

    /// The text until the end, and the end.
    fn end(&self) -> (String, Ended) {
        let mut text = String::new();
        loop {
            match self.next() {
                Ran::Text(piece) => text.push_str(&piece.text),
                Ran::Ended(ended) => return (text, ended),
                _ => {}
            }
        }
    }

    /// The file `name` that a script writes beside itself, once it has a whole line.
    fn noted(&self, name: &str) -> String {
        let path = self.dir.join("sdk/bin").join(name);
        let whole = || fs::read_to_string(&path).is_ok_and(|text| text.ends_with('\n'));
        wait_until(|| whole() || self.handle.shared.slot().over);
        // What it wrote, it wrote before its end, which waits here unless the test took it.
        assert!(
            whole(),
            "no {name}, and it ended: {:?}",
            self.told.iter().last()
        );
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
            // The words given go last, a blank in one kept in it.
            "8 --suppress-analytics --no-version-check run --machine -d macos --flavor a b|{}",
            run.dir.join(directory).display()
        )
    );
    let asked: serde_json::Value = serde_json::from_str(&run.noted("asked")).unwrap();
    assert_eq!(asked[0]["method"], "app.stop");
    assert_eq!(asked[0]["params"], json!({"appId": "a-1"}));
}

/// What the reload asked for came to, with the text told before it.
fn reloaded(run: &Scratch) -> (String, Reload, Result<(), String>) {
    let mut text = String::new();
    loop {
        match run.next() {
            Ran::Text(piece) => text.push_str(&piece.text),
            Ran::Reloaded { what, result, .. } => return (text, what, result),
            Ran::Ended(ended) => panic!("{ended:?}"),
            _ => {}
        }
    }
}

#[test]
fn a_reload_and_a_restart_are_asked_for_and_their_answers_told_in_order() {
    let answers = r#"
read -r line; echo "$line" > "$here/reload"
echo '[{"id":1,"result":{"code":0,"message":"Reloaded"}}]'
read -r line; echo "$line" > "$here/restart"
while [ ! -s "$here/go" ]; do sleep 0.05; done
echo 'a compile error'
echo '[{"id":99,"error":"another request"}]'
echo '[{"id":2,"result":{"code":1,"message":"it does not compile"}}]'
read -r line; echo "$line" > "$here/asked"
"#;
    let run = Scratch::new("reload", &format!("{APP}{answers}"), NEVER);
    run.until_started();
    run.handle.reload(Reload::ByHand);
    let (_, what, result) = reloaded(&run);
    assert_eq!((what, result), (Reload::ByHand, Ok(())));
    run.handle.reload(Reload::Restart);
    // One at a time: this one is passed over, as the restart is answered only after it.
    run.handle.reload(Reload::ByHand);
    fs::write(run.dir.join("sdk/bin/go"), "go\n").unwrap();
    let (text, what, result) = reloaded(&run);
    let failed = Err("it does not compile".into());
    assert_eq!((what, result), (Reload::Restart, failed));
    assert_eq!(text, "a compile error\nanother request\n");
    let asked = |name| -> Value { serde_json::from_str(&run.noted(name)).unwrap() };
    let params =
        |full| json!({"appId": "a-1", "fullRestart": full, "pause": false, "reason": "manual"});
    for (name, full) in [("reload", false), ("restart", true)] {
        assert_eq!(asked(name)[0]["method"], "app.restart");
        assert_eq!(asked(name)[0]["params"], params(full));
    }
    run.handle.stop();
    assert_eq!(run.end().1, Ended::Stopped);
    assert_eq!(asked("asked")[0]["id"], 3);
    assert_eq!(asked("asked")[0]["method"], "app.stop");
}

#[test]
fn a_save_s_reload_says_so_and_has_the_tool_join_it_with_others() {
    let answers = r#"
read -r line; echo "$line" > "$here/reload"
echo '[{"id":1,"result":{"code":0,"message":"Reloaded"}}]'
read -r line
"#;
    let run = Scratch::new("saved", &format!("{APP}{answers}"), NEVER);
    run.until_started();
    run.handle.reload(Reload::Saved);
    let (_, what, result) = reloaded(&run);
    assert_eq!((what, result), (Reload::Saved, Ok(())));
    let asked: Value = serde_json::from_str(&run.noted("reload")).unwrap();
    let params = json!({
        "appId": "a-1", "fullRestart": false, "pause": false, "reason": "save", "debounce": true,
    });
    assert_eq!(asked[0]["params"], params);
    run.handle.stop();
    run.end();
}

#[test]
fn code_that_does_not_compile_is_said_by_its_first_error_and_only_for_that_reload() {
    let answers = r#"
read -r line; echo "lib/main.dart:77:15: Error: Expected an identifier, but got ';'."
echo "lib/two.dart:1:2: Error: Another."
echo '[{"id":1,"result":{"code":1,"message":"DevFS synchronization failed"}}]'
read -r line; echo '[{"id":2,"result":{"code":1,"message":"DevFS synchronization failed"}}]'
read -r line
"#;
    // Words from before the reload are not of it.
    let old = "echo 'lib/old.dart:1:1: Error: Old.'\n";
    let run = Scratch::new("in-code", &format!("{old}{APP}{answers}"), NEVER);
    run.until_started();
    run.handle.reload(Reload::Saved);
    let (_, _, result) = reloaded(&run);
    let said = "lib/main.dart:77:15: Expected an identifier, but got ';'.";
    assert_eq!(result, Err(said.to_owned()));
    run.handle.reload(Reload::Saved);
    let (_, _, result) = reloaded(&run);
    assert_eq!(result, Err("DevFS synchronization failed".to_owned()));
    run.handle.stop();
    run.end();
}

#[test]
fn whether_a_save_may_reload_the_app_is_told_as_it_begins() {
    let begun = |params: &str| {
        let line = format!(r#"[{{"event":"app.start","params":{{"appId":"a-1"{params}}}}}]"#);
        let run = Scratch::new("begun", &format!("echo '{line}'\n"), NEVER);
        loop {
            match run.next() {
                Ran::Begun { on_save } => return on_save,
                Ran::Ended(ended) => panic!("{ended:?}"),
                _ => {}
            }
        }
    };
    assert!(begun(""));
    assert!(begun(r#","mode":"debug","supportsRestart":true"#));
    assert!(!begun(r#","mode":"profile","supportsRestart":true"#));
    assert!(!begun(r#","mode":"debug","supportsRestart":false"#));
}

#[test]
fn an_app_that_cannot_take_new_code_is_not_asked() {
    let script = r#"
echo '[{"event":"app.start","params":{"appId":"a-1","supportsRestart":false}}]'
while [ ! -s "$here/go" ]; do sleep 0.05; done
echo '[{"event":"app.started","params":{"appId":"a-1"}}]'
read -r line; echo "$line" > "$here/asked"
"#;
    let run = Scratch::new("fixed", script, NEVER);
    run.noted("started");
    run.handle.reload(Reload::ByHand);
    let early = reloaded(&run).2;
    assert_eq!(early, Err("it does not run yet".into()));
    fs::write(run.dir.join("sdk/bin/go"), "go\n").unwrap();
    run.until_started();
    run.handle.reload(Reload::ByHand);
    let why = reloaded(&run).2;
    assert_eq!(why, Err("this device takes no new code".into()));
    run.handle.stop();
    run.end();
    let asked: Value = serde_json::from_str(&run.noted("asked")).unwrap();
    assert_eq!(asked[0]["method"], "app.stop");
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
            what: What::PubGet,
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
fn pub_get_reads_words_alone_and_is_terminated_at_once() {
    // What looks like the protocol means nothing there, and its input is closed.
    let message = r#"[{"event":"app.started","params":{"appId":"a-1"}}]"#;
    let script = format!("cat\necho '{message}'\necho 'no such package' >&2\nexit 65\n");
    let run = Scratch::of("pub-get", &script, NEVER, What::PubGet);
    let (text, ended) = run.end();
    assert!(
        text.contains(message) && text.contains("no such package"),
        "{text}"
    );
    assert!(matches!(ended, Ended::Failed(_)), "{ended:?}");
    let started = run.noted("started");
    let words = "4 --suppress-analytics --no-version-check pub get|";
    assert!(
        started.starts_with(words) && started.trim_end().ends_with("packages/app"),
        "{started}"
    );

    let run = Scratch::of("pub-get-stop", "exec sleep 600\n", NEVER, What::PubGet);
    run.noted("started");
    run.handle.stop();
    assert_eq!(run.end().1, Ended::Stopped);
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
    let shared = &run.handle.shared;
    wait_until(|| shared.in_flight.load(Ordering::SeqCst) >= IN_FLIGHT || shared.slot().over);
    let (text, ended) = run.end();
    assert_eq!(ended, Ended::Done);
    assert_eq!(text.lines().count(), lines);
    assert!(text.ends_with(&format!("line {}\n", lines - 1)));
}
