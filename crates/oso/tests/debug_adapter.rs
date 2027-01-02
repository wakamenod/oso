//! A debugging session against the fake adapter (ADR 0371): `oso-dap`'s thread starts it in its own
//! group, goes through the start, a stop and the end, keeps to its waits, refuses what it asks, and
//! leaves no process, however the adapter behaves. The fake is a binary of this crate's dev builds, so
//! these tests are here.
//!
//! Must not depend on: the app, the editor or the configuration; these drive the client's `Session`
//! directly. No test starts a real debugger.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use std::{env, fs};

use oso_dap::answer::OutputKind;
use oso_dap::ask::{Breakpoint, FileBreakpoints, Launch};
use oso_dap::session::{
    Answer, Found, Gate, News, Order, Over, Report, Session, Speaks, Stand, State, Waits,
};
use oso_platform::process::Executable;
use serde_json::{Value, json};

/// A shorter end than `limits`', for the tests that reach its waits. A start is never hurried but where
/// it is what is tested: a busy machine takes seconds for one.
const SHORT: Waits = Waits {
    call: Duration::from_secs(60),
    initialize: Duration::from_secs(60),
    answer: Duration::from_secs(10),
    end: Duration::from_millis(500),
};

/// How long a test waits for what must come.
const LIMIT: Duration = Duration::from_secs(30);

struct Seen {
    session: Session,
    woken: Receiver<()>,
    state: State,
    news: Vec<News>,
    errors: Vec<String>,
    dir: PathBuf,
}

/// A fresh directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = fs::canonicalize(env::temp_dir())
        .unwrap()
        .join(format!("oso-debug-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir(&dir).unwrap();
    dir
}

fn fake() -> &'static str {
    env!("CARGO_BIN_EXE_fake-debug-adapter")
}

/// The fake, with the script that [`started`] wrote.
fn found(dir: &Path, program: &str, args: &[&str]) -> Found {
    Found {
        adapter: Executable::absolute(program).unwrap(),
        args: args.iter().map(Into::into).collect(),
        cwd: dir.to_owned(),
        root: dir.to_owned(),
        inherit: Vec::new(),
        set: Vec::new(),
        speaks: Speaks::Streams,
        launch: Launch::lldb(&dir.join("prog"), &["a b".into()], dir).unwrap(),
        starts: None,
        begun: None,
        after: None,
    }
}

fn started(name: &str, script: &Value, waits: Waits) -> Seen {
    gated(name, script, waits, |dir| {
        Box::new(move || Ok(found(&dir, fake(), &["script.json"])))
    })
}

/// The fake, started by a shell that does `first` before it becomes it.
#[cfg(unix)]
fn started_after(name: &str, first: &str, script: &Value, waits: Waits) -> Seen {
    let line = format!("{first}\nexec \"$0\" script.json");
    gated(name, script, waits, |dir| {
        Box::new(move || Ok(found(&dir, "/bin/sh", &["-c", &line, fake()])))
    })
}

fn gated(name: &str, script: &Value, waits: Waits, gate: impl FnOnce(PathBuf) -> Gate) -> Seen {
    let dir = scratch(name);
    fs::write(dir.join("script.json"), script.to_string()).unwrap();
    let (wake, woken) = mpsc::channel();
    let wake = Box::new(move || {
        let _ = wake.send(());
    });
    Seen {
        session: Session::start(1, gate(dir.clone()), wake, waits).unwrap(),
        woken,
        state: State::Starting,
        news: Vec::new(),
        errors: Vec::new(),
        dir,
    }
}

impl Seen {
    /// Takes reports until `done`.
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + LIMIT;
        while !done(self) {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                self.woken.recv_timeout(left).is_ok(),
                "no {what}: {:?} {:?}",
                self.state,
                self.news
            );
            if let Some(report) = self.session.take_report() {
                let Report {
                    state,
                    news,
                    errors,
                    ..
                } = report;
                self.state = state;
                self.news.extend(news);
                self.errors.extend(errors);
            }
        }
    }

    fn runs(&mut self) {
        self.until("running program", |seen| seen.state == State::Running);
    }

    fn stands(&mut self) -> Stand {
        self.until("stop", |seen| matches!(seen.state, State::Standing(_)));
        match &self.state {
            State::Standing(stand) => stand.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[cfg(target_os = "macos")]
    fn until_file(&self, name: &str) {
        let deadline = Instant::now() + LIMIT;
        while !self.dir.join(name).exists() {
            assert!(Instant::now() < deadline, "no {name}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// How it was over, and the commands the adapter was asked, in order.
    fn ended(&mut self) -> (Over, Vec<String>) {
        self.until("end", |seen| matches!(seen.state, State::Ended(_)));
        let State::Ended(over) = &self.state else {
            unreachable!()
        };
        let asked = (self.errors.iter())
            .filter_map(|line| line.strip_prefix("asked "))
            .filter_map(|line| line.split(' ').next())
            .map(str::to_owned)
            .collect();
        (over.clone(), asked)
    }
}

impl Drop for Seen {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn what_only_the_start_needed_goes_once_the_program_runs() {
    let script = json!([
        {"on": "configurationDone", "do": [
            {"reply": null},
            {"event": "stopped", "body": {"reason": "breakpoint", "threadId": 5}}
        ]},
        {"on": "next", "do": [
            {"reply": null},
            {"event": "process", "body": {"systemProcessId": 1}},
            {"event": "process", "body": {"systemProcessId": 1}},
            {"event": "stopped", "body": {"reason": "step", "threadId": 5}}
        ]}
    ]);
    let (begun, began) = mpsc::channel();
    let mut seen = gated("begun", &script, Waits::default(), |dir| {
        Box::new(move || {
            Ok(Found {
                begun: Some(Box::new(move || begun.send(()).unwrap())),
                ..found(&dir, fake(), &["script.json"])
            })
        })
    });
    assert_eq!(seen.stands().number, 1);
    assert!(began.try_recv().is_err(), "before the adapter said so");
    seen.session.order(1, Order::Next { thread: 5 });
    seen.until(
        "the step",
        |seen| matches!(&seen.state, State::Standing(stand) if stand.number == 2),
    );
    assert_eq!(began.iter().count(), 1);
}

#[test]
fn a_program_is_started_stopped_looked_at_and_ended() {
    // With a drive on Windows, where a path without one is not absolute.
    let source = std::path::absolute("/p/a.c").unwrap();
    let script = json!([
        {"on": "configurationDone", "do": [
            {"reply": null},
            {"event": "process", "body": {"systemProcessId": 1}},
            {"event": "output", "body": {"category": "stdout", "output": "hello\n"}},
            {"event": "stopped", "body": {"reason": "breakpoint", "threadId": 5}}
        ]},
        {"on": "stackTrace", "do": [{"reply": {"stackFrames": [
            {"id": 1, "name": "main", "line": 4, "source": {"path": source}}]}}]},
        {"on": "next", "do": [
            {"event": "stopped", "body": {"reason": "step", "threadId": 5}},
            {"reply": null}
        ]}
    ]);
    let mut seen = started("whole", &script, Waits::default());
    let at = Breakpoint {
        row: 3,
        condition: None,
    };
    let file = FileBreakpoints::new(&source, &[at]).unwrap();
    seen.session.breakpoints(file.clone());
    assert_eq!(seen.stands().number, 1);
    seen.session.order(1, Order::Frames { thread: 5, from: 0 });
    seen.until("frames", |seen| {
        matches!(seen.news.last(), Some(News::Told(_)))
    });
    let Some(News::Told(told)) = seen.news.pop() else {
        unreachable!()
    };
    let Answer::Frames(frames) = told.answer else {
        panic!("{told:?}");
    };
    assert_eq!(frames.frames[0].row, Some(3));
    let output = News::Output(OutputKind::Program, "hello\n".into());
    assert!(seen.news.contains(&output), "{:?}", seen.news);
    let placed = |news: &News| {
        matches!(news, News::Placed(told, Ok(placed))
            if *told == file && placed[0].verified && placed[0].row == Some(3))
    };
    assert!(seen.news.iter().any(placed), "{:?}", seen.news);

    seen.session.order(1, Order::Next { thread: 5 });
    seen.until(
        "second stop",
        |seen| matches!(&seen.state, State::Standing(stand) if stand.number == 2),
    );
    seen.session.end();
    let (over, asked) = seen.ended();
    assert_eq!(over, Over::Asked);
    assert_eq!(
        asked,
        [
            "initialize",
            "launch",
            "setBreakpoints",
            "configurationDone",
            "threads",
            "stackTrace",
            "next",
            "disconnect"
        ]
    );
}

#[test]
fn an_adapter_that_ends_when_asked_is_waited_for_no_longer() {
    let waits = Waits {
        end: Duration::from_secs(60),
        ..Waits::default()
    };
    let mut seen = started("prompt", &json!([]), waits);
    seen.runs();
    let began = Instant::now();
    seen.session.end();
    assert_eq!(seen.ended().0, Over::Asked);
    assert!(began.elapsed() < waits.end);
}

#[test]
fn a_program_that_ends_ends_the_session_with_its_code() {
    let script = json!([{"on": "configurationDone", "do": [
        {"reply": null},
        {"event": "exited", "body": {"exitCode": 3}},
        {"event": "terminated"}
    ]}]);
    let mut seen = started("code", &script, Waits::default());
    let (over, asked) = seen.ended();
    assert_eq!(over, Over::Program(Some(3)));
    assert_eq!(asked.last().unwrap(), "disconnect");
}

#[test]
fn a_gate_that_says_no_starts_nothing() {
    let mut seen = gated("gate", &json!([]), SHORT, |_| {
        Box::new(|| Err("the project is not trusted".into()))
    });
    let no = Over::Failed("the project is not trusted".into());
    assert_eq!(seen.ended(), (no, Vec::new()));
}

#[cfg(unix)]
#[test]
fn an_adapter_that_is_no_program_is_told() {
    use std::os::unix::fs::PermissionsExt;
    let mut seen = gated("none", &json!([]), SHORT, |dir| {
        let none = dir.join("none");
        fs::write(&none, "no program").unwrap();
        fs::set_permissions(&none, fs::Permissions::from_mode(0o700)).unwrap();
        Box::new(move || Ok(found(&dir, none.to_str().unwrap(), &[])))
    });
    let (over, _) = seen.ended();
    assert!(
        matches!(&over, Over::Failed(why) if why.contains("did not start")),
        "{over:?}"
    );
}

#[test]
fn an_end_while_the_gate_looks_starts_nothing() {
    let (go, gone) = mpsc::channel::<()>();
    let mut seen = gated("early", &json!([]), SHORT, |dir| {
        Box::new(move || {
            gone.recv().unwrap();
            Ok(found(&dir, fake(), &["script.json"]))
        })
    });
    seen.session.end();
    go.send(()).unwrap();
    let (over, asked) = seen.ended();
    assert_eq!((over, asked.len()), (Over::Asked, 0));
}

#[test]
fn what_an_adapter_asks_is_refused() {
    let script = json!([{"on": "configurationDone", "do": [
        {"request": "runInTerminal"}, {"request": "startDebugging"}, {"reply": null}
    ]}]);
    let mut seen = started("refused", &script, Waits::default());
    seen.runs();
    seen.until("refusals", |seen| seen.news.len() >= 2);
    seen.session.end();
    seen.ended();
    for command in ["runInTerminal", "startDebugging"] {
        assert!(seen.news.contains(&News::Refused(command.into())));
        let no = format!("answered {command} false");
        assert!(seen.errors.contains(&no), "{:?}", seen.errors);
    }
}

#[test]
fn an_adapter_that_misbehaves_ends_the_session_and_says_why() {
    let flood = json!({"event": "module", "times": 10_001});
    for (name, script, why) in [
        (
            "exits",
            json!([{"on": "launch", "do": [{"stderr": "oh no"}, {"exit": 9}]}]),
            "ended|closed",
        ),
        (
            "silent",
            json!([{"on": "initialize", "do": []}]),
            "no answer",
        ),
        (
            "raw",
            json!([{"on": "launch", "do": [{"raw": "what?\r\n\r\n"}]}]),
            "output",
        ),
        (
            "no json",
            json!([{"on": "launch", "do": [{"raw": "Content-Length: 2\r\n\r\n{]"}]}]),
            "JSON",
        ),
        (
            "flood",
            json!([{"on": "launch", "do": [flood]}]),
            "more than",
        ),
    ] {
        let mut waits = SHORT;
        if name == "silent" {
            waits.initialize = Duration::from_millis(300);
        }
        let mut seen = started(&name.replace(' ', "-"), &script, waits);
        let (over, _) = seen.ended();
        let Over::Failed(said) = &over else {
            panic!("{name}: {over:?}");
        };
        assert!(
            why.split('|').any(|why| said.contains(why)),
            "{name}: {said}"
        );
        if name == "exits" {
            assert!(seen.errors.contains(&"oh no".into()), "{:?}", seen.errors);
        }
    }
}

#[test]
fn a_program_that_prints_without_end_does_not_end_the_session() {
    let line = json!({"category": "stdout", "output": "x".repeat(1000)});
    let script = json!([{"on": "configurationDone", "do": [
        {"reply": null}, {"event": "output", "times": 30_000, "body": line},
        {"event": "stopped", "body": {"reason": "pause", "threadId": 1}}
    ]}]);
    let mut seen = started("prints", &script, Waits::default());
    seen.stands();
    let bytes: usize = (seen.news.iter())
        .map(|news| match news {
            News::Output(_, text) => text.len(),
            _ => 0,
        })
        .sum();
    assert!(bytes > 0);
    seen.session.end();
    assert_eq!(seen.ended().0, Over::Asked);
}

/// The processes the tests below look for, by a number of seconds no other test sleeps.
#[cfg(unix)]
mod left {
    use super::*;
    use oso_platform::process::{Carried, Signal, Sink, Source, Spawn, spawn, start_time};

    /// Runs until the test ended, for one started in a group of its own as a debugger does with its
    /// program: `set -m` gives each job of a shell one.
    const PROGRAM: &str = "set -m; sleep 97 & echo $! > program; set +m";

    /// The process whose number the shell wrote into `file`, known by its start too, so that nothing
    /// is asked or signalled that took its number later.
    fn process(seen: &Seen, file: &str) -> Carried {
        let path = seen.dir.join(file);
        let deadline = Instant::now() + LIMIT;
        loop {
            let read = fs::read_to_string(&path).unwrap_or_default();
            if let (true, Ok(pid)) = (read.ends_with('\n'), read.trim().parse()) {
                return Carried::new(pid, start_time(pid).unwrap().unwrap());
            }
            assert!(Instant::now() < deadline, "no {file}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Whether it ends in time. One that does not is ended, so that a failed test leaves nothing.
    fn gone(process: Carried) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);
        while process.runs().unwrap() {
            if Instant::now() >= deadline {
                let _ = process.signal(Signal::Kill);
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }

    #[test]
    fn an_adapter_that_ignores_every_ask_to_end_is_killed() {
        let script = json!([{"on": "disconnect", "do": []}, {"on": "end", "do": []}]);
        let first = "trap '' TERM; echo $$ > adapter";
        let mut seen = started_after("stubborn", first, &script, SHORT);
        seen.runs();
        let adapter = process(&seen, "adapter");
        assert!(adapter.runs().unwrap());
        seen.session.end();
        assert_eq!(seen.ended().0, Over::Asked);
        assert!(
            !adapter.runs().unwrap(),
            "it is waited for before the end is told"
        );
    }

    /// macOS alone lists a process's children.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_program_that_the_adapter_leaves_is_ended_however_the_adapter_ends() {
        // The first question for the threads is the session's own, at the start.
        let died = json!([{"on": "threads", "nth": 2, "do": [{"exit": 9}]}]);
        for (name, script, dies) in [("left", json!([]), false), ("orphan", died, true)] {
            let stops = json!({"on": "configurationDone", "do": [{"reply": null},
                {"event": "stopped", "body": {"reason": "step", "threadId": 1}}]});
            let mut script = script;
            script.as_array_mut().unwrap().push(stops);
            let mut seen = started_after(name, PROGRAM, &script, Waits::default());
            seen.stands();
            let program = process(&seen, "program");
            assert!(program.runs().unwrap());
            if dies {
                seen.session.order(1, Order::Threads);
            } else {
                seen.session.end();
            }
            let (over, _) = seen.ended();
            assert_eq!(matches!(over, Over::Failed(_)), dies, "{over:?}");
            assert!(gone(program), "{name}");
        }
    }

    /// macOS alone lists a process's children.
    #[cfg(target_os = "macos")]
    #[test]
    fn what_an_adapter_leaves_in_its_group_gets_its_time_to_end() {
        // It takes a second to tidy up, far more than something not noted has.
        let first = "(trap 'sleep 1; echo > tidied; exit' TERM; echo > ready
            while :; do sleep 0.05; done) & echo $! > helper";
        let mut seen = started_after("helper", first, &json!([]), Waits::default());
        seen.runs();
        let helper = process(&seen, "helper");
        seen.until_file("ready");
        seen.session.end();
        assert_eq!(seen.ended().0, Over::Asked);
        assert!(seen.dir.join("tidied").exists());
        assert!(gone(helper));
    }

    #[test]
    fn a_quit_and_a_drop_end_all_there_is() {
        // As the debugger that ignores its closed input would stay.
        let script = json!([{"on": "end", "do": []}]);
        for quits in [true, false] {
            let first = format!("echo $$ > adapter\n{PROGRAM}");
            let name = if quits { "quit" } else { "drop" };
            // The thread's own end comes too late to be what ends them at a quit.
            let mut waits = SHORT;
            if quits {
                waits.end = Duration::from_secs(60);
            }
            let mut seen = started_after(name, &first, &script, waits);
            seen.runs();
            let (adapter, program) = (process(&seen, "adapter"), process(&seen, "program"));
            if quits {
                // It answers, and stays: its input closed is nothing to it.
                Session::quit(&[&seen.session], Duration::from_millis(300));
            }
            drop(seen);
            assert!(gone(adapter), "{name}");
            // Elsewhere the system does not say what the adapter started.
            assert!(gone(program) || !cfg!(target_os = "macos"), "{name}");
        }
    }

    /// As a debugger does with its program: the stand-in ends it when it is asked to, and leaves it when
    /// it is signalled while it holds it. The program does not mind `SIGTERM`, so nobody else ends it.
    #[test]
    fn a_quit_lets_the_adapter_end_its_program() {
        let holds = "trap 'exit 1' TERM; set -m; (trap '' TERM; exec sleep 96) & echo $! > program
            set +m; \"$0\" script.json; kill -9 $!; wait; exit";
        let mut both: Vec<Seen> = ["holds-1", "holds-2"]
            .map(|name| started_after(name, holds, &json!([]), Waits::default()))
            .into();
        let mut programs = Vec::new();
        for seen in &mut both {
            seen.runs();
            programs.push(process(seen, "program"));
        }
        let sessions: Vec<&Session> = both.iter().map(|seen| &seen.session).collect();
        let began = Instant::now();
        Session::quit(&sessions, LIMIT);
        assert!(began.elapsed() < LIMIT, "it waits no longer than it takes");
        for program in programs {
            assert!(gone(program));
        }
    }

    #[test]
    fn a_quit_waits_once_for_all_the_adapters_that_do_not_answer() {
        const WAIT: Duration = Duration::from_secs(4);
        let script = json!([{"on": "disconnect", "do": []}, {"on": "end", "do": []}]);
        let mut all: Vec<Seen> = ["mute-1", "mute-2", "mute-3"]
            .map(|name| started_after(name, "echo $$ > adapter", &script, Waits::default()))
            .into();
        let mut adapters = Vec::new();
        for seen in &mut all {
            seen.runs();
            adapters.push(process(seen, "adapter"));
        }
        let sessions: Vec<&Session> = all.iter().map(|seen| &seen.session).collect();
        let began = Instant::now();
        Session::quit(&sessions, WAIT);
        let took = began.elapsed();
        assert!(took >= WAIT && took < WAIT * 2, "{took:?}");
        for adapter in adapters {
            assert!(gone(adapter));
        }
        let began = Instant::now();
        Session::quit(&[], LIMIT);
        assert!(began.elapsed() < LIMIT, "there is nothing to wait for");
    }

    #[test]
    fn nothing_of_oso_s_signals_goes_to_a_number_an_adapter_names() {
        let mut other = spawn(&Spawn {
            executable: &Executable::from_path("sleep", None).unwrap(),
            args: &["98".into()],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Null,
            own_process_group: true,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let script = json!([{"on": "configurationDone", "do": [{"reply": null},
            {"event": "process", "body": {"systemProcessId": other.id()}}]}]);
        let mut seen = started("named", &script, Waits::default());
        seen.runs();
        seen.session.end();
        seen.ended();
        let still = other.try_wait().unwrap().is_none();
        let _ = other.signal_group(Signal::Kill);
        let _ = other.wait();
        assert!(still);
    }
}

/// A program that the caller starts itself, halted, for the adapter to attach to. `sleep` stands for it.
#[cfg(unix)]
mod halted {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use oso_dap::session::Halted;
    use oso_platform::process::{Carried, start_time};

    use super::*;

    /// Says when it is dropped.
    struct Held(Arc<AtomicBool>);

    impl Drop for Held {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    /// A session whose program is a `sleep` of this test's, with its number, and whether that was let go of.
    fn halted(name: &str, script: &Value) -> (Seen, Arc<Mutex<Option<Carried>>>, Arc<AtomicBool>) {
        let (let_go, program) = (Arc::new(AtomicBool::new(false)), Arc::default());
        let (held, started) = (let_go.clone(), Arc::clone(&program));
        let seen = gated(name, script, Waits::default(), |dir| {
            Box::new(move || {
                let starts = move |command: oso_dap::ask::Command| {
                    assert_eq!(command.args, ["a b"]);
                    let mut sleeps = sleeps();
                    let number = sleeps.id();
                    let at = start_time(number).unwrap().unwrap();
                    *Mutex::lock(&started).unwrap() = Some(Carried::new(number, at));
                    std::thread::spawn(move || sleeps.wait());
                    let held = Box::new(Held(held));
                    Ok(Halted { number, held })
                };
                Ok(Found {
                    starts: Some(Box::new(starts)),
                    ..found(&dir, fake(), &["script.json"])
                })
            })
        });
        (seen, program, let_go)
    }

    fn sleeps() -> oso_platform::process::Child {
        let sleep = Executable::absolute("/bin/sleep").unwrap();
        let args = ["600".into()];
        oso_platform::process::spawn(&oso_platform::process::Spawn {
            executable: &sleep,
            args: &args,
            cwd: None,
            project: None,
            inherit: &[],
            set: &[],
            stdin: oso_platform::process::Source::Closed,
            stdout: oso_platform::process::Sink::Null,
            stderr: oso_platform::process::Sink::Null,
            own_process_group: true,
            own_session: false,
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap()
    }

    fn is_gone(program: &Mutex<Option<Carried>>) {
        let program = program.lock().unwrap().unwrap();
        let deadline = Instant::now() + LIMIT;
        while program.runs().unwrap() {
            assert!(Instant::now() < deadline, "the program is there");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn the_adapter_attaches_to_it_and_it_ends_with_the_session() {
        let script = json!([
            {"on": "attach", "do": [{"event": "initialized"}, {"reply": null}]},
            {"on": "launch", "do": [{"fail": "it is started already"}]},
            {"on": "disconnect", "do": []}
        ]);
        let (mut seen, program, let_go) = halted("halted", &script);
        seen.runs();
        assert!(
            let_go.load(Ordering::Acquire),
            "its number is held no longer"
        );
        seen.session.end();
        assert_eq!(seen.ended().0, Over::Asked);
        is_gone(&program);
    }

    #[test]
    fn one_that_the_adapter_may_not_have_is_ended_too() {
        let script =
            json!([{"on": "attach", "do": [{"fail": "not allowed"}, {"event": "initialized"}]}]);
        let (mut seen, program, let_go) = halted("halted-refused", &script);
        assert_eq!(seen.ended().0, Over::Failed("not allowed".into()));
        assert!(let_go.load(Ordering::Acquire));
        is_gone(&program);
    }

    #[test]
    fn one_that_does_not_start_ends_the_adapter() {
        let mut seen = gated("halted-none", &json!([]), Waits::default(), |dir| {
            Box::new(move || {
                Ok(Found {
                    starts: Some(Box::new(|_| Err("it has no terminal".into()))),
                    ..found(&dir, fake(), &["script.json"])
                })
            })
        });
        assert_eq!(seen.ended().0, Over::Failed("it has no terminal".into()));
    }
}

/// An adapter that connects to oso, as one that speaks over a socket alone does.
#[cfg(unix)]
mod calling {
    use std::io::Read;

    use oso_dap::session::Calls;
    use oso_platform::control::{ControlDir, Socket};

    use super::*;

    /// The fake over a socket, started by a shell that runs `line`, in which `"$0" "$@"` is the fake.
    fn calls(name: &str, line: &'static str, script: &Value, waits: Waits) -> Seen {
        gated(name, script, waits, |dir| {
            Box::new(move || {
                let args = ["-c", line, fake(), "script.json"];
                Ok(Found {
                    speaks: Speaks::Calls(Calls {
                        argument: "--client-addr=unix:",
                        dir: Some(dir.join("s")),
                    }),
                    ..found(&dir, "/bin/sh", &args)
                })
            })
        })
    }

    const AS_IT_IS: &str = "exec \"$0\" \"$@\"";

    /// The socket's directory, once the session has made it.
    fn sockets(seen: &Seen) -> ControlDir {
        let path = seen.dir.join("s");
        let deadline = Instant::now() + LIMIT;
        while !path.exists() {
            assert!(Instant::now() < deadline, "no directory");
            std::thread::sleep(Duration::from_millis(5));
        }
        ControlDir::at(path).unwrap()
    }

    fn left(seen: &Seen) -> usize {
        fs::read_dir(seen.dir.join("s")).unwrap().count()
    }

    fn printed(seen: &Seen, wanted: OutputKind) -> String {
        (seen.news.iter())
            .filter_map(|news| match news {
                News::Output(kind, text) if *kind == wanted => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_adapter_that_connects_is_driven_as_any_and_what_it_prints_is_the_program_s() {
        let script = json!([
            {"on": "launch", "do": [
                {"reply": null}, {"event": "initialized"}, {"stdout": "one"}, {"stdout": "two é"}
            ]},
        ]);
        // As it is, and below the process that oso started.
        for (name, line) in [("calls", AS_IT_IS), ("low", "\"$0\" \"$@\"; exit 0")] {
            let mut seen = calls(name, line, &script, Waits::default());
            seen.runs();
            assert_eq!(left(&seen), 0, "the socket is gone once it is in");
            seen.session.order(0, Order::Pause);
            seen.stands();
            seen.session.end();
            let (over, _) = seen.ended();
            assert_eq!(over, Over::Asked);
            assert_eq!(printed(&seen, OutputKind::Program), "one\ntwo é\n");
            assert!(printed(&seen, OutputKind::ProgramErrors).contains("asked initialize"));
        }
    }

    #[test]
    fn a_foreign_knock_is_closed_and_the_adapter_that_comes_late_is_taken() {
        let script = json!([{"on": "connect", "do": [{"sleep_ms": 400}]}]);
        let mut seen = calls("knock", AS_IT_IS, &script, Waits::default());
        let dir = sockets(&seen);
        // This process started the adapter, so it is above it and not below.
        let deadline = Instant::now() + LIMIT;
        let (_, mut knock) = loop {
            match dir.connect(Socket::Debug(1), Some(std::process::id())) {
                Ok(line) => break line,
                Err(error) => assert!(Instant::now() < deadline, "{error}"),
            }
        };
        assert_eq!(knock.read(&mut [0; 8]).unwrap(), 0);
        seen.runs();
        assert!(
            dir.connect(Socket::Debug(1), Some(std::process::id()))
                .is_err()
        );
        seen.session.end();
        assert_eq!(seen.ended().0, Over::Asked);
    }

    #[test]
    fn an_adapter_that_does_not_connect_ends_the_session_and_says_why() {
        let never = json!([{"on": "connect", "do": [{"stderr": "no way"}, {"sleep_ms": 60_000}]}]);
        let short = Waits {
            call: Duration::from_secs(1),
            ..SHORT
        };
        let mut seen = calls("never", AS_IT_IS, &never, short);
        let (over, _) = seen.ended();
        let Over::Failed(why) = over else {
            panic!("{over:?}")
        };
        assert!(
            why.ends_with("did not connect to oso within 1 seconds"),
            "{why}"
        );
        assert_eq!(left(&seen), 0);

        let ends = json!([{"on": "connect", "do": [{"stderr": "no way"}, {"exit": 3}]}]);
        let mut seen = calls("ends", AS_IT_IS, &ends, Waits::default());
        let (over, _) = seen.ended();
        let Over::Failed(why) = over else {
            panic!("{over:?}")
        };
        assert!(why.ends_with("ended before it connected to oso"), "{why}");
        assert_eq!(seen.errors, ["no way"]);
        assert_eq!(left(&seen), 0);
    }

    #[test]
    fn an_end_while_the_adapter_is_waited_for_ends_it_at_once() {
        let never = json!([{"on": "connect", "do": [{"sleep_ms": 60_000}]}]);
        // Long, so that a wait for the adapter to end by itself would show.
        let waits = Waits {
            end: Duration::from_secs(20),
            ..SHORT
        };
        let mut seen = calls("asked", AS_IT_IS, &never, waits);
        sockets(&seen);
        let asked = Instant::now();
        seen.session.end();
        assert_eq!(seen.ended().0, Over::Asked);
        assert!(asked.elapsed() < waits.end, "{:?}", asked.elapsed());
        assert_eq!(left(&seen), 0);
    }
}
