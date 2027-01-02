//! A Python program under the debugger in a terminal of the running app (ADR 0371): what the adapter gets for it, the file of
//! oso's that runs its launcher, typed lines, a stop, and the ends. The adapter is a stand-in, and this test starts the file as the
//! adapter would. In place of the project's Python stands a script that takes the terminal as oso's lines do; those are tested
//! beside the file. No Python and no debugpy is started.
//!
//! Must not depend on: the app's internals, or what the tests of the session check.

use std::ffi::OsString;
use std::os::unix::fs::MetadataExt as _;

use oso_platform::process::{self, Child, Executable, Sink, Source, Spawn};

use super::conditions::script;
use super::python::stand_ins;
use super::*;

/// Does what oso's lines do in the real Python, and then runs the program that is the last of its words.
const PYTHON: &str = r#"#!/usr/bin/perl
use POSIX (); use Fcntl;
my $name = delete $ENV{OSO_DEBUG_TERMINAL}; delete $ENV{OSO_DEBUG_PYTHON};
die unless $ARGV[0] eq '-I' && $ARGV[1] eq '-c' && $ARGV[3] eq '/a/launcher' && $ARGV[5] eq '--';
POSIX::setsid();
sysopen(my $terminal, $name, O_RDWR) or die;
ioctl($terminal, $^O eq 'darwin' ? 0x20007461 : 0x540E, 0) or die;
POSIX::dup2(fileno($terminal), $_) for 0..2;
close($terminal);
exec '/bin/sh', $ARGV[6];
"#;

fn rows(state: &Value) -> Vec<String> {
    let terminal = (state["terminals"].as_array().into_iter().flatten())
        .find(|of| of["name"] == "*debug terminal: proj-debug*");
    let rows = terminal.and_then(|of| of["rows"].as_array());
    (rows.into_iter().flatten())
        .filter_map(|row| row.as_str().map(|row| row.trim_end().to_owned()))
        .collect()
}

fn shows(state: &Value, text: &str) -> bool {
    rows(state).iter().any(|row| row.contains(text))
}

/// A program that says what it got and reads lines. The stand-in says that the program runs as it is asked to pause, and stops.
fn programs(flow: &Flow) -> PathBuf {
    let debugpy = stand_ins(flow);
    script(
        flow,
        json!([
            {"on": "configurationDone", "do": [{"reply": null}]},
            {"on": "pause", "do": [
                {"reply": null}, {"sleep_ms": 1500}, {"event": "process", "body": {"systemProcessId": 1}},
                {"event": "stopped", "body": {"reason": "pause", "threadId": 5}}
            ]},
            {"on": "stackTrace", "do": [{"reply": {"stackFrames": [
                {"id": 1, "name": "main", "line": 3, "source": {"path": flow.root.join("main.txt")}}
            ]}}]}
        ]),
    );
    let python = (flow.scratch).write("proj-debug/.venv/bin/python", PYTHON.as_bytes());
    set_mode(&python, 0o755);
    (flow.scratch).write("proj-debug/main.py", b"print(1)\n");
    let at = flow.scratch.path().display();
    (flow.scratch).write(
        "program",
        format!(
            "/usr/bin/env > '{at}/own-env'; echo $$ > '{at}/own-pid'; [ -t 0 ] && [ -t 1 ] && echo 'a terminal'\n\
             while read -r line; do echo \"hello $line\"; done\n"
        )
        .as_bytes(),
    );
    debugpy
}

/// The value of `name` among the adapter's variables.
fn variable(flow: &Flow, name: &str) -> String {
    let env = flow.read("env");
    let value = (env.lines()).find_map(|line| line.strip_prefix(&format!("{name}=")));
    value.unwrap_or_else(|| panic!("no {name}")).to_owned()
}

/// As [`begins`], with a program that runs.
fn starts(flow: &Flow, app: &mut App, nth: usize) -> (PathBuf, Child) {
    let started = begins(flow, app, nth);
    app.wait_for("the program in the terminal", |state| {
        shows(state, "a terminal")
    });
    started
}

/// Starts `main.py` in a terminal, and then, as the adapter does, the file that it was told. The file. What the file says itself is
/// dropped, as by debugpy's adapter.
fn begins(flow: &Flow, app: &mut App, nth: usize) -> (PathBuf, Child) {
    app.send_keys("M-< C-c b D");
    prompt(app, "Debug in a terminal in");
    app.send_keys(&format!(
        "{} SPC {} RET",
        typing("python"),
        typing("main.py")
    ));
    let started = Instant::now();
    let launch = loop {
        if let Some(launch) = flow.asked("launch").get(nth - 1) {
            break launch.clone();
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "no launch: {} {}",
            app.state()["prompts"],
            app.state()["echo"]
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(launch["console"], "internalConsole");
    assert_eq!(launch["redirectOutput"], false);
    assert_eq!(launch["env"]["TERM"], "xterm-256color");
    let file = PathBuf::from(launch["debugLauncherPython"].as_str().unwrap());
    let found = fs::symlink_metadata(&file).unwrap();
    assert!(found.is_file());
    assert_eq!(found.mode() & 0o777, 0o700);
    let root = fs::canonicalize(&flow.root).unwrap();
    let python = variable(flow, "OSO_DEBUG_PYTHON");
    assert_eq!(Path::new(&python), root.join(".venv/bin/python"));
    let program = flow.at("program");
    let args = ["/a/launcher", "12345", "--", program.to_str().unwrap()].map(OsString::from);
    let (python, terminal) = (
        OsString::from(python),
        OsString::from(variable(flow, "OSO_DEBUG_TERMINAL")),
    );
    let child = process::spawn(&Spawn {
        executable: &Executable::absolute(&file).unwrap(),
        args: &args,
        cwd: None,
        project: None,
        inherit: &[],
        set: &[
            ("OSO_DEBUG_PYTHON", python.as_os_str()),
            ("OSO_DEBUG_TERMINAL", terminal.as_os_str()),
        ],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    (file, child)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_python_program_runs_in_a_terminal_that_oso_opened_for_it() {
    let flow = Flow::new("debug-python-terminal");
    let debugpy = programs(&flow);
    let mut app = flow.start_with(&[("OSO_DEV_DEBUGPY", debugpy.as_os_str())]);
    let (file, mut child) = starts(&flow, &mut app, 1);

    // The adapter was told that oso takes no order of its, and the program got nothing of oso's.
    let claimed = flow.asked("initialize")[0].clone();
    assert_eq!(claimed["supportsRunInTerminalRequest"], false);
    let env = flow.read("own-env");
    assert!(!env.contains("OSO_DEBUG_"), "{env}");

    app.send_keys("C-x o");
    app.wait_for("the terminal's window", |state| {
        state["buffer"]["name"] == "*debug terminal: proj-debug*"
    });
    app.send_keys(&format!("{} RET", typing("tea")));
    app.wait_for("the answer", |state| shows(state, "hello tea"));

    // At a stop the keyboard is the code's again, and the file is gone, as the program runs.
    assert!(file.exists());
    // The key is the code's: in the terminal `C-c` is the program's.
    app.send_keys("C-x o C-c b z C-g C-x o");
    assert_eq!(
        app.state()["buffer"]["name"],
        "*debug terminal: proj-debug*"
    );
    app.wait_for("the code", |state| state["buffer"]["name"] == "main.txt");
    assert!(!file.exists());

    // The end takes the program, leaves its last screen, and the file's directory goes.
    app.send_keys("C-c b k");
    assert!(!child.wait().unwrap().success());
    let started = Instant::now();
    while file.parent().unwrap().exists() {
        assert!(started.elapsed() < Duration::from_secs(20), "{file:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
    let state = app.state();
    assert!(shows(&state, "hello tea"), "{:?}", rows(&state));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_python_program_that_ends_leaves_its_last_screen() {
    let flow = Flow::new("debug-python-terminal-end");
    let debugpy = programs(&flow);
    let mut app = flow.start_with(&[("OSO_DEV_DEBUGPY", debugpy.as_os_str())]);
    let (file, mut child) = starts(&flow, &mut app, 1);
    app.send_keys("C-x o");
    app.wait_for("the terminal's window", |state| {
        state["buffer"]["name"] == "*debug terminal: proj-debug*"
    });
    app.send_keys(&format!("{} RET C-d", typing("last")));
    assert!(child.wait().unwrap().success());
    app.wait_for("the last screen", |state| shows(state, "hello last"));

    // The stand-in does not say that it ended. The session is over once its file's directory is gone.
    app.send_keys("C-x o C-c b k C-g C-x o");
    let started = Instant::now();
    while file.parent().unwrap().exists() {
        assert!(started.elapsed() < Duration::from_secs(20), "{file:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
    // Started once more from the window that showed the terminal: the code stays there, and the header does not say that the program
    // of before ended.
    app.send_keys(&format!(
        "C-x 1 C-x C-f C-a C-k {} RET",
        typing(flow.root.join("main.txt").to_str().unwrap())
    ));
    app.wait_for("the code", |state| state["buffer"]["name"] == "main.txt");
    let (_, mut child) = starts(&flow, &mut app, 2);
    assert_eq!(app.state()["buffer"]["name"], "main.txt");
    app.send_keys("C-x o");
    let state = app.wait_for("the terminal's window", |state| {
        state["buffer"]["name"] == "*debug terminal: proj-debug*"
    });
    let header = state["modeline"].as_str().unwrap();
    assert!(
        header.contains("debug") && !header.contains("ended"),
        "{header}"
    );
    app.send_keys("C-d");
    assert!(child.wait().unwrap().success());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_start_that_the_debugger_never_answers_is_ended_by_the_key() {
    let flow = Flow::new("debug-python-terminal-hangs");
    let debugpy = programs(&flow);
    script(&flow, json!([{"on": "launch", "do": []}]));
    let mut app = flow.start_with(&[("OSO_DEV_DEBUGPY", debugpy.as_os_str())]);
    app.send_keys("M-< C-c b D");
    prompt(&mut app, "Debug in a terminal in");
    app.send_keys(&format!(
        "{} SPC {} RET",
        typing("python"),
        typing("main.py")
    ));
    let started = Instant::now();
    while flow.asked("launch").is_empty() {
        assert!(started.elapsed() < Duration::from_secs(20), "no launch");
        std::thread::sleep(Duration::from_millis(50));
    }
    // A key first: what was said of the start is withheld, and the header with it.
    app.send_keys("C-g");
    app.wait_for("the header", |state| {
        (state["modeline"].as_str()).is_some_and(|header| header.contains("debug: starting"))
    });
    let file = flow.asked("launch")[0]["debugLauncherPython"].clone();
    let place = Path::new(file.as_str().unwrap())
        .parent()
        .unwrap()
        .to_owned();
    assert!(place.exists());
    let pid: u32 = flow.read("pid").trim().parse().unwrap();
    app.send_keys("C-c b k C-g");
    let asked = Instant::now();
    while process::start_time(pid).is_ok_and(|at| at.is_some()) || place.exists() {
        assert!(asked.elapsed() < Duration::from_secs(30), "it is there");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What of the two windows shows, the selected one first, once the session is over.
fn windows_after(app: &mut App) -> [String; 2] {
    session_is_over(app);
    let here = app.state()["buffer"]["name"].as_str().unwrap().to_owned();
    [here, beside(app)]
}

/// Has the stand-in do `end` once it is asked to pause.
fn ends_by(flow: &Flow, end: Value) {
    script(
        flow,
        json!([{"on": "configurationDone", "do": [{"reply": null}]}, {"on": "pause", "do": end}]),
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_python_program_that_ends_with_a_code_opens_no_output() {
    let flow = Flow::new("debug-python-terminal-code");
    let debugpy = programs(&flow);
    ends_by(
        &flow,
        json!([
            {"reply": null}, {"event": "exited", "body": {"exitCode": 1}}, {"event": "terminated"}
        ]),
    );
    let mut app = flow.start_with(&[("OSO_DEV_DEBUGPY", debugpy.as_os_str())]);
    let (_, mut child) = starts(&flow, &mut app, 1);
    app.send_keys("C-c b z");
    child.wait().unwrap();
    assert_eq!(
        windows_after(&mut app),
        ["main.txt", "*debug terminal: proj-debug*"]
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_debugger_that_fails_says_why_and_leaves_the_code_its_window() {
    let flow = Flow::new("debug-python-terminal-fails");
    let debugpy = programs(&flow);
    ends_by(&flow, json!([{"sleep_ms": 1500}, {"exit": 7}]));
    let mut app = flow.start_with(&[("OSO_DEV_DEBUGPY", debugpy.as_os_str())]);
    // With the keyboard in the terminal, and no window that showed the output before: the other one is the code's, and stays so.
    let (_, mut child) = starts(&flow, &mut app, 1);
    app.send_keys("C-c b z C-g C-x o");
    assert_eq!(
        app.state()["buffer"]["name"],
        "*debug terminal: proj-debug*"
    );
    child.wait().unwrap();
    app.wait_for("why", |state| {
        state["buffer"]["name"] == "*debug output: proj-debug*"
    });
    beside_is(&mut app, "main.txt");

    // And in the code.
    app.send_keys("C-x o");
    session_is_over(&mut app);
    let (_, mut child) = starts(&flow, &mut app, 2);
    assert_eq!(app.state()["buffer"]["name"], "main.txt");
    app.send_keys("C-c b z");
    child.wait().unwrap();
    beside_is(&mut app, "*debug output: proj-debug*");
    assert_eq!(app.state()["buffer"]["name"], "main.txt");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_python_that_cannot_begin_says_why_in_the_terminal() {
    let flow = Flow::new("debug-python-terminal-old");
    let debugpy = programs(&flow);
    let python = (flow.scratch).write(
        "proj-debug/.venv/bin/python",
        b"#!/bin/sh\necho \"Unknown option: $1\" >&2\nexit 2\n",
    );
    set_mode(&python, 0o755);
    let mut app = flow.start_with(&[("OSO_DEV_DEBUGPY", debugpy.as_os_str())]);
    let (_, mut child) = begins(&flow, &mut app, 1);
    app.wait_for("its words", |state| shows(state, "Unknown option: -I"));
    assert!(!child.wait().unwrap().success());
}
