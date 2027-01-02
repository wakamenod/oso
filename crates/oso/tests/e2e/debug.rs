//! The debugger in the running app (ADR 0371): `debug` asks for the program and its build, starts it by the
//! adapter with the breakpoints, goes to the line where it stops, steps, and shows what it printed once it
//! failed; what the adapter gets of oso's environment and where it runs; and that nothing is left once the
//! output's buffer is killed or oso quits; and what of a stop goes to a session, a fake one, by name. The adapter is the dev-only `fake-debug-adapter`,
//! which a dev build takes from `OSO_DEV_LLDB_DAP` and then looks for no other, on every system: no real
//! debugger and no program is started. A script is `rustc`, by `OSO_DEV_RUSTC`, so that no toolchain is asked.
//!
//! Must not depend on: the app's internals, or what the tests of the client and the editor check.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch, bin, output_of, process_exists};
use super::starts::{project, record_line};
use super::typing;

mod conditions;
mod expressions;
mod failures;
mod go;
mod kept;
mod line_values;
mod lists;
mod python;
#[cfg(unix)]
mod python_terminal;
mod python_tools;
mod settings;
#[cfg(target_os = "macos")]
mod terminal;
#[cfg(not(target_os = "macos"))]
mod terminal_elsewhere;

const SOURCE: &[u8] = b"int main(void) {\n  int a = 1;\n  a += 1;\n  a += 2;\n  return a;\n}\n";

/// A trusted project with a source, plain text so that no language server starts, and a program, the
/// fake, and a developer directory whose own adapter only fails.
struct Flow {
    scratch: Scratch,
    root: PathBuf,
    config: PathBuf,
    /// The file that oso starts at, from the root.
    file: &'static str,
}

impl Flow {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        set_mode(scratch.path(), 0o700);
        let source = scratch.write("proj-debug/main.txt", SOURCE);
        let root = project(&scratch, "proj-debug", &[]);
        let program = scratch.write("proj-debug/prog", b"not started by the fake\n");
        set_mode(&program, 0o755);
        let stack = |line: u32| {
            json!([{"reply": {"stackFrames": [
                {"id": 1, "name": "add", "line": 9, "source": {"path": "/usr/include/stdio.h"}},
                {"id": 2, "name": "main", "line": line, "source": {"path": &source}},
                {"id": 3, "name": "start", "line": 5, "source": {"path": &source}}
            ]}}])
        };
        let script = json!([
            {"on": "configurationDone", "do": [
                {"reply": null},
                {"event": "output", "body": {"category": "stdout", "output": "hello\u{1b}[31m\n"}},
                {"event": "stopped", "body": {"reason": "breakpoint", "threadId": 5}}
            ]},
            {"on": "stackTrace", "nth": 1, "do": stack(3)},
            {"on": "stackTrace", "nth": 2, "do": stack(4)},
            {"on": "stackTrace", "do": stack(5)},
            // As LLDB does: first those from before the program ran on.
            {"on": "threads", "nth": 1, "do": [{"reply": {"threads": [{"id": 5, "name": "Thread 1"}]}}]},
            {"on": "threads", "do": [{"reply": {"threads": [
                {"id": 5, "name": "main"}, {"id": 6, "name": "pool"}
            ]}}]},
            {"on": "scopes", "do": [{"reply": {"scopes": [
                {"name": "Locals", "variablesReference": 1},
                {"name": "Registers", "variablesReference": 3, "expensive": true}
            ]}}]},
            {"on": "variables", "do": [{"reply": {"variables": [
                {"name": "a", "value": "1", "type": "int", "variablesReference": 0},
                {"name": "cart", "value": "", "type": "Cart", "variablesReference": 20}
            ]}}]},
            {"on": "next", "nth": 1, "do": [{"fail": "not now"}]},
            {"on": "next", "do": [
                {"reply": null},
                {"event": "stopped", "body": {"reason": "step", "threadId": 5}}
            ]},
            {"on": "continue", "do": [
                {"reply": null},
                {"event": "output", "body": {"category": "stdout", "output": "bye\n"}},
                {"event": "exited", "body": {"exitCode": 3}},
                {"event": "terminated"}
            ]}
        ]);
        scratch.write("script.json", script.to_string().as_bytes());
        let at = scratch.path().display();
        let fake = bin(env!("CARGO_BIN_EXE_fake-debug-adapter"));
        write_script(
            &scratch,
            "fake/lldb-dap",
            &format!(
                "/usr/bin/env > '{at}/env'\n/bin/pwd > '{at}/cwd'\necho $$ > '{at}/pid'\n\
                 exec '{}' '{at}/script.json' 2>> '{at}/asked'\n",
                fake.display()
            ),
        );
        // What macOS would find if the fake were not taken, so that it is never a real one.
        let other = scratch.write("dev/usr/bin/lldb-dap", b"#!/bin/sh\nexit 1\n");
        set_mode(&other, 0o755);
        no_toolchain_is_real(&scratch);
        let config = scratch.write("conf/config.toml", b"");
        let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
        set_mode(&scratch.path().join("conf"), 0o700);
        set_mode(&config, 0o644);
        set_mode(&record, 0o600);
        Self {
            scratch,
            root,
            config,
            file: "main.txt",
        }
    }

    /// Starts oso at the source, with a breakpoint at its third line, and a token and a session's variables
    /// in its environment.
    fn start(&self) -> App {
        self.start_with(&[])
    }

    /// As [`Flow::start`], with `more` in its environment.
    fn start_with(&self, more: &[(&str, &OsStr)]) -> App {
        let (fake, dev) = (self.at("fake/lldb-dap"), self.at("dev"));
        let rustc = self.at("bin/rustc");
        assert!(fake.is_file() && dev.join("usr/bin/lldb-dap").is_file());
        let mut set = vec![
            ("OSO_DEV_LLDB_DAP", fake.as_os_str()),
            ("OSO_DEV_RUSTC", rustc.as_os_str()),
            ("DEVELOPER_DIR", dev.as_os_str()),
            ("GITHUB_TOKEN", "seen-token".as_ref()),
            ("CLAUDE_CODE_SESSION_ID", "seen-session".as_ref()),
            ("OSO_SEEN", "seen-own".as_ref()),
            ("DATABASE_URL", "seen-shell".as_ref()),
        ];
        set.extend_from_slice(more);
        let mut app = App::start_with_file_config_and_env(
            &self.root.join(self.file),
            self.scratch.path(),
            &self.config,
            &set,
        );
        app.wait_until_ready();
        app.wait_for("the trusted project in the modeline", |state| {
            (state["modeline"].as_str()).is_some_and(|line| line.contains("  proj-debug  1:0"))
        });
        app.send_keys("C-n C-n");
        app.send_keys(&format!("M-x {} RET", typing("debug-toggle-breakpoint")));
        app
    }

    /// Debugs the program after a build that writes it, and waits until it stands at the breakpoint.
    fn debug(&self, app: &mut App) {
        app.send_keys("M-<");
        app.send_keys(&format!("M-x {} RET", typing("debug")));
        prompt(app, "Debug");
        app.send_keys(&format!("{} RET", typing("prog")));
        prompt(app, "Build first");
        app.send_keys(&format!("{} SPC {} RET", typing("touch"), typing("prog")));
        self.stands(app, 2);
    }

    /// Waits until the cursor is on `row` of the source, where the program stands.
    fn stands(&self, app: &mut App, row: u64) {
        app.wait_for("the stop's line", |state| {
            state["buffer"]["name"] == "main.txt" && state["cursor"]["row"] == row
        });
    }

    fn at(&self, name: &str) -> PathBuf {
        self.scratch.path().join(name)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.at(name)).unwrap_or_default()
    }

    /// The arguments of the requests `command` that the fake read.
    fn asked(&self, command: &str) -> Vec<Value> {
        let start = format!("asked {command} ");
        (self.read("asked").lines())
            .filter_map(|line| serde_json::from_str(line.strip_prefix(&start)?).ok())
            .collect()
    }

    fn adapter(&self) -> u32 {
        self.read("pid").trim().parse().expect("the adapter ran")
    }
}

fn prompt(app: &mut App, wanted: &str) {
    app.wait_for("the prompt", |state| {
        (state["prompts"][0]["prompt"].as_str()).is_some_and(|label| label.starts_with(wanted))
    });
}

/// Writes the program `name`, a shell script of `lines`, and starts it once: macOS looks a new one over at its
/// first start, which took up to 17 s on a busy Mac, and oso waits 5 s for a toolchain.
fn write_script(scratch: &Scratch, name: &str, lines: &str) -> PathBuf {
    let text = format!("#!/bin/sh\n[ \"$1\" = --first-start ] && exit 0\n{lines}");
    let program = scratch.write(name, text.as_bytes());
    set_mode(&program, 0o755);
    start_once(&program);
    program
}

/// Starts what [`write_script`] wrote, or a copy of it, where it does nothing.
fn start_once(program: &Path) {
    let program = program.to_str().expect("scratch paths are UTF-8");
    output_of("sh", &["-c", "\"$0\" --first-start", program]).expect("the script starts");
}

/// Writes a `rustc` that says it is of the toolchain made beside it, or fails once the file `no-toolchain` is
/// there.
fn no_toolchain_is_real(scratch: &Scratch) {
    for file in ["lldb_lookup.py", "lldb_providers.py", "lldb_commands"] {
        scratch.write(&format!("tool/lib/rustlib/etc/{file}"), b"");
    }
    let at = scratch.path().display();
    let lines = format!(
        "echo \"$(/bin/pwd) $RUSTUP_AUTO_INSTALL $*\" >> '{at}/located'\n\
         [ -e '{at}/no-toolchain' ] && exit 1\necho '{at}/tool'\n"
    );
    write_script(scratch, "bin/rustc", &lines);
}

/// The commands that the start `launch` gives LLDB after oso's settings.
fn loaded(launch: &Value) -> Vec<String> {
    let commands = launch["initCommands"].as_array().unwrap().iter();
    let commands = commands.map(|of| of.as_str().unwrap().to_owned());
    commands
        .filter(|command| !command.starts_with("settings set "))
        .collect()
}

/// The start `launch` loads the toolchain's formatters and then oso's own, which is there and not empty.
fn shows_rust(flow: &Flow, launch: &Value) {
    let etc = fs::canonicalize(flow.at("tool/lib/rustlib/etc")).unwrap();
    let commands = loaded(launch);
    assert_eq!(commands.len(), 3, "{commands:?}");
    let etc = etc.display();
    let lookup = format!("command script import \"{etc}/lldb_lookup.py\"");
    assert_eq!(commands[0], lookup);
    let source = format!("command source -s 0 \"{etc}/lldb_commands\"");
    assert_eq!(commands[1], source);
    let own = commands[2].strip_prefix("command script import \"");
    let own = Path::new(own.unwrap().strip_suffix('"').unwrap());
    assert!(own.ends_with("debug/rust/oso_rust_enums.py"), "{own:?}");
    let text = fs::read_to_string(own).unwrap();
    assert!(text.contains("def __lldb_init_module("));
    // Beside this setting LLDB shows an enum's text only if it is given for the type itself.
    keeps_real_types_unasked(launch);
    assert!(text.contains("lldb.eFormatterMatchCallback"));
    assert!(flow.read("env").contains("PYTHONDONTWRITEBYTECODE=1"));
}

/// The start `launch` tells LLDB not to look for a value's real type, which hung a program (ADR 0371).
fn keeps_real_types_unasked(launch: &Value) {
    let setting = json!("settings set target.prefer-dynamic-value no-dynamic-values");
    let first = launch["initCommands"].as_array().unwrap();
    assert!(first.contains(&setting), "{first:?}");
}

fn is_gone(pid: u32) {
    let started = Instant::now();
    while process_exists(pid) {
        assert!(started.elapsed() < Duration::from_secs(20), "it is left");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The name of the buffer in the window after the selected one. `state` lists no buffer of oso's own, so the flow goes there
/// and back: back by name, as the debugger's window can open meanwhile, and one key more would then end in that.
#[track_caller]
fn beside(app: &mut App) -> String {
    let name = |app: &mut App| {
        let state = app.state();
        (state["buffer"]["name"].as_str().unwrap_or_default()).to_owned()
    };
    let here = name(app);
    app.send_keys("C-x o");
    let there = name(app);
    for _ in 0..4 {
        if name(app) == here {
            return there;
        }
        app.send_keys("C-x o");
    }
    panic!("no window shows {here}");
}

/// Whether the other window shows the programs' output.
fn shows_output(app: &mut App) -> bool {
    beside(app) == "*debug output: proj-debug*"
}

/// Waits until no program is being debugged, by the header. What is said of the end withholds the header until the next key.
#[track_caller]
fn session_is_over(app: &mut App) {
    let started = Instant::now();
    loop {
        app.send_keys("C-g");
        let state = app.state();
        if (state["modeline"].as_str())
            .is_some_and(|line| !line.contains("debug 0:") && !line.contains("debug: "))
        {
            return;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "it goes on");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Waits until the other window shows the buffer `name`.
#[track_caller]
fn beside_is(app: &mut App, name: &str) {
    let started = Instant::now();
    loop {
        let shown = beside(app);
        if shown == name {
            return;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{shown}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn output_opens(app: &mut App) {
    let started = Instant::now();
    while !shows_output(app) {
        assert!(started.elapsed() < Duration::from_secs(20), "no output");
        std::thread::sleep(Duration::from_millis(100));
    }
    // In the build's window, not in one more.
    assert_eq!(app.state()["windows"].as_array().map(Vec::len), Some(2));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_program_is_built_stops_at_a_breakpoint_steps_and_its_failure_shows_the_output() {
    let flow = Flow::new("debug-whole");
    let mut app = flow.start();
    flow.debug(&mut app);

    let placed = flow.asked("setBreakpoints");
    assert_eq!(placed.len(), 1, "{placed:?}");
    assert_eq!(placed[0]["breakpoints"], json!([{"line": 3}]));
    let source = fs::canonicalize(flow.root.join("main.txt")).unwrap();
    assert_eq!(placed[0]["source"]["path"], json!(source));
    let launch = &flow.asked("launch")[0];
    keeps_real_types_unasked(launch);
    let root = fs::canonicalize(&flow.root).unwrap();
    assert_eq!(launch["program"], json!(root.join("prog")));
    assert_eq!(launch["cwd"], json!(root));
    // Nothing of oso's own, of an agent's session or of the person's shell reaches it.
    let env = flow.read("env");
    assert!(env.contains("DEVELOPER_DIR="), "{env}");
    assert!(!env.contains("seen-"), "{env}");
    assert!(!env.contains("OSO_"), "{env}");
    // Neither a Rust program nor one with Objective-C: no toolchain is asked, and nothing is loaded.
    assert!(!flow.at("located").exists() && loaded(launch).is_empty());
    assert!(!env.contains("PYTHON"), "{env}");
    let cwd = flow.read("cwd");
    let cwd = Path::new(cwd.trim());
    assert!(cwd.ends_with("debug/empty"), "{cwd:?}");
    assert_eq!(fs::read_dir(cwd).unwrap().count(), 0);

    // A step that the adapter refuses leaves the program where it is, and the next one goes on.
    app.send_keys(&format!("M-x {} RET", typing("debug-next")));
    let started = Instant::now();
    while flow.asked("next").len() < 2 {
        assert!(started.elapsed() < Duration::from_secs(20), "no step");
        std::thread::sleep(Duration::from_millis(300));
        app.send_keys(&format!("M-x {} RET", typing("debug-next")));
    }
    flow.stands(&mut app, 3);
    // A key first: what is said of a stop is withheld from `state`, and the header with it.
    app.send_keys("C-a");
    app.wait_for("the stop in the header", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("  stopped"))
    });
    assert!(!shows_output(&mut app), "it is shown while nothing failed");
    app.send_keys(&format!("M-x {} RET", typing("debug-continue")));
    output_opens(&mut app);
    is_gone(flow.adapter());
}

/// The window of the calls takes the build's at the first stop, goes to a caller and back, gives its place to
/// the output, and stays closed over a step once it was closed. An agent is told none of its text.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_calls_show_beside_the_code_and_are_gone_to_and_stay_closed() {
    const CALLS: &str = "*debug: proj-debug*";
    let flow = Flow::new("debug-calls");
    let mut app = flow.start();
    flow.debug(&mut app);
    beside_is(&mut app, CALLS);
    let windows = |app: &mut App| app.state()["windows"].as_array().map(Vec::len);
    assert_eq!(windows(&mut app), Some(2));

    app.send_keys("C-x o u C-x o");
    flow.stands(&mut app, 4);
    app.send_keys("C-x o j C-x o");
    flow.stands(&mut app, 2);
    app.send_keys(&format!("M-x {} RET", typing("debug-up")));
    flow.stands(&mut app, 4);
    // `RET` on the call where the program stands goes there.
    app.send_keys("C-x o M-< C-n C-n C-n RET");
    flow.stands(&mut app, 2);

    app.send_keys("C-x o o C-x o");
    beside_is(&mut app, "*debug output: proj-debug*");
    app.send_keys("C-x o o C-x o");
    beside_is(&mut app, CALLS);
    // Closed, it shows the build again, and one is back in the code.
    app.send_keys("C-x o q");
    beside_is(&mut app, "*run: proj-debug*");

    let started = Instant::now();
    while flow.asked("next").len() < 2 {
        assert!(started.elapsed() < Duration::from_secs(20), "no step");
        app.send_keys(&format!("M-x {} RET", typing("debug-next")));
        std::thread::sleep(Duration::from_millis(300));
    }
    flow.stands(&mut app, 3);
    beside_is(&mut app, "*run: proj-debug*");
    app.send_keys(&format!("M-x {} RET", typing("debug-show-window")));
    beside_is(&mut app, CALLS);
    // It opens on the call where the program stands: `RET` goes there from another line.
    app.send_keys("M-< C-x o RET");
    flow.stands(&mut app, 3);
}

/// Waits until the debugger was asked `command` at least `times` times, and says the last one's `key`.
#[track_caller]
fn asked_last(flow: &Flow, command: &str, times: usize, key: &str) -> Value {
    let started = Instant::now();
    loop {
        let asked = flow.asked(command);
        if let Some(last) = asked.last().filter(|_| asked.len() >= times) {
            return last[key].clone();
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{asked:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Goes from the code to the row of `cart` in the window of the calls, once it is drawn: that the debugger was
/// asked for the variables does not say that they are there. The rows: the state, the stack's four, `Variables`,
/// `a`, and `cart`.
#[track_caller]
fn to_cart(app: &mut App) {
    app.send_keys("C-x o M-<");
    app.wait_for("the row of `cart`", |state| {
        (state["text"]["rows"][7].as_str()).is_some_and(|row| row.contains("cart"))
    });
    app.send_keys("C-n C-n C-n C-n C-n C-n C-n");
}

/// At a stop the call's first scope is asked for and no slow one, a value's parts only once it is opened, and
/// again at the next stop; a caller's values as one goes to it; and a thread chosen is the one stepped.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn values_are_asked_for_as_they_are_opened_and_a_chosen_thread_is_stepped() {
    let flow = Flow::new("debug-values");
    let mut app = flow.start();
    flow.debug(&mut app);
    assert_eq!(asked_last(&flow, "scopes", 1, "frameId"), 2);
    assert_eq!(asked_last(&flow, "variables", 1, "variablesReference"), 1);
    beside_is(&mut app, "*debug: proj-debug*");

    to_cart(&mut app);
    app.send_keys("RET");
    assert_eq!(asked_last(&flow, "variables", 2, "variablesReference"), 20);
    app.send_keys("u");
    assert_eq!(asked_last(&flow, "scopes", 2, "frameId"), 3);
    app.send_keys("j");
    assert_eq!(asked_last(&flow, "scopes", 3, "frameId"), 2);

    // The adapter refuses the first step.
    let started = Instant::now();
    while flow.asked("next").len() < 2 {
        assert!(started.elapsed() < Duration::from_secs(20), "no step");
        app.send_keys("n");
        std::thread::sleep(Duration::from_millis(300));
    }
    asked_last(&flow, "scopes", 4, "frameId");
    // The code follows, and one is still in the window.
    beside_is(&mut app, "main.txt");
    app.send_keys("C-x o");
    flow.stands(&mut app, 3);
    app.send_keys("C-x o");
    let opened = flow.asked("variables");
    let again = opened.iter().filter(|of| of["variablesReference"] == 20);
    assert!(again.count() >= 2, "{opened:?}");
    assert!(opened.iter().all(|of| of["variablesReference"] != 3));

    let stacks = flow.asked("stackTrace").len();
    // Apart, as the list is there only once the first key is done.
    app.send_keys("t");
    app.send_keys("C-n RET");
    assert_eq!(asked_last(&flow, "stackTrace", stacks + 1, "threadId"), 6);
    app.send_keys("C-x o");
    flow.stands(&mut app, 4);
    app.send_keys("C-x o n");
    let steps = flow.asked("next").len();
    let started = Instant::now();
    while flow
        .asked("next")
        .last()
        .is_none_or(|of| of["threadId"] != 6)
    {
        assert!(started.elapsed() < Duration::from_secs(20), "{steps} steps");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// All threads are there to choose from at the first stop, though the debugger's first list has only one.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn another_thread_can_be_chosen_at_the_first_stop() {
    let flow = Flow::new("debug-first");
    let mut app = flow.start();
    flow.debug(&mut app);
    beside_is(&mut app, "*debug: proj-debug*");
    asked_last(&flow, "variables", 1, "variablesReference");
    app.send_keys("C-x o t");
    app.send_keys("C-n RET");
    assert_eq!(asked_last(&flow, "stackTrace", 2, "threadId"), 6);
}

/// A step that the debugger refuses only after the window has said that the program runs: it says again where the
/// program stands, and a value opened right before the step, whose parts came meanwhile, is asked for again.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_step_refused_late_leaves_the_window_as_it_was() {
    let flow = Flow::new("debug-late");
    let mut script: Vec<Value> = serde_json::from_str(&flow.read("script.json")).unwrap();
    script.retain(|step| step["on"] != "next" || step["nth"].is_null());
    let late = json!([{"sleep_ms": 1200}, {"fail": "not now"}]);
    for nth in [1, 2] {
        script.insert(0, json!({"on": "next", "nth": nth, "do": late}));
    }
    // The parts of `cart`, the second values asked for, come a second late, so after the step is asked for on a busy
    // machine too. With them there oso has nothing to ask for again.
    let parts = json!([{"name": "a", "value": "1", "type": "int", "variablesReference": 0}]);
    let slowly = json!([{"sleep_ms": 1000}, {"reply": {"variables": parts}}]);
    script.insert(0, json!({"on": "variables", "nth": 2, "do": slowly}));
    let script = Value::from(script).to_string();
    flow.scratch.write("script.json", script.as_bytes());
    let mut app = flow.start();
    flow.debug(&mut app);
    asked_last(&flow, "variables", 1, "variablesReference");
    beside_is(&mut app, "*debug: proj-debug*");
    let parts = |of: u64| {
        let asked = flow.asked("variables").into_iter();
        asked
            .filter(|asked| asked["variablesReference"] == of)
            .count()
    };
    let asked = |of: u64, times: usize| {
        let started = Instant::now();
        while parts(of) < times {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "{of} is not asked"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    };

    // On `cart`, whose parts are told only once the step was asked for.
    to_cart(&mut app);
    app.send_keys("RET n");
    asked(20, 2);

    // Nothing is on its way at the second step. The closed scope below can be opened after it.
    std::thread::sleep(Duration::from_millis(500));
    app.send_keys("n");
    asked_last(&flow, "next", 2, "threadId");
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(parts(3), 0);
    app.send_keys("C-n C-n C-n RET");
    asked(3, 1);
    assert_eq!(parts(20), 2, "it was asked for once more than needed");
}

/// Keeps each message in `sent.N` of `DIR` and answers it. Never a real `claude`.
const FAKE_CLAUDE: &str = r#"#!/bin/sh
printf '{"type":"system","subtype":"init","cwd":"/w","session_id":"s","model":"m"}\n'
n=0
while IFS= read -r line; do
  case "$line" in *'"control_request"'*) continue ;; esac
  n=$((n+1))
  printf '%s\n' "$line" > 'DIR/tmp'
  mv 'DIR/tmp' "DIR/sent.$n"
  printf '{"type":"result","subtype":"success","duration_ms":10}\n'
done
"#;

/// Types `@` and `name` in the composer, and takes the name from the list, or closes that and leaves the name
/// as typed.
fn name_in_draft(app: &mut App, name: &str, take: bool) {
    let listing = |state: &Value| state["prompts"][0]["prompt"] == "Reference:";
    app.send_keys("@");
    app.wait_for("the list of names", listing);
    app.send_keys(&typing(name));
    let started = Instant::now();
    while listing(&app.state()) {
        assert!(started.elapsed() < Duration::from_secs(20), "it stays open");
        app.send_keys(if take { "RET" } else { "C-g" });
    }
}

/// `@variables` sends what the debugger's window shows, told by the place and the outer names; `@stack`, typed
/// and not chosen, stops the first press; and a name of a program that ended sends nothing.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_stop_goes_to_a_session_by_name_and_not_once_the_program_ended() {
    let flow = Flow::new("debug-hand");
    let at = flow.scratch.path().display().to_string();
    let fake = (flow.scratch).write("fake-claude", FAKE_CLAUDE.replace("DIR", &at).as_bytes());
    set_mode(&fake, 0o700);
    let sessions = format!(
        "[sessions]\nhost = false\nclaude = \"{}\"\n",
        fake.display()
    );
    fs::write(&flow.config, sessions).unwrap();
    let home = flow.at("home");
    fs::create_dir_all(&home).unwrap();
    let mut app = flow.start_with(&[("HOME", home.as_os_str())]);
    flow.debug(&mut app);
    asked_last(&flow, "variables", 1, "variablesReference");
    beside_is(&mut app, "*debug: proj-debug*");
    // `cart` is opened, and the one in it is not.
    to_cart(&mut app);
    app.send_keys("RET");
    assert_eq!(asked_last(&flow, "variables", 2, "variablesReference"), 20);
    app.send_keys("C-x o");
    flow.stands(&mut app, 2);

    let sent = |nth: usize| {
        let started = Instant::now();
        loop {
            let text = flow.read(&format!("sent.{nth}"));
            if !text.is_empty() {
                return text;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "no {nth}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let drafts = |state: &Value, draft: &str| {
        let rows = state["text"]["rows"].as_array();
        state["buffer"]["name"] == "*compose: proj-debug*"
            && rows.is_some_and(|rows| rows.iter().any(|row| row == draft))
    };
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", |state| {
        state["buffer"]["name"] == "*compose: proj-debug*"
    });
    app.send_keys(&format!("{} SPC", typing("why")));
    name_in_draft(&mut app, "variables", true);
    app.wait_for("the row", |state| {
        (state["composer"]["goes"].as_str())
            .is_some_and(|goes| goes.contains("main.txt:3: 4 values (a, cart)"))
    });
    app.send_keys("C-c C-c");
    let first = sent(1);
    assert!(first.contains("why the variables at main.txt:3"), "{first}");
    let values = r"a = 1\ncart: Cart\n  a = 1\n  cart: Cart  (not opened)\n";
    assert!(first.contains(values), "{first}");
    assert!(!first.contains("Registers"), "{first}");

    name_in_draft(&mut app, "stack", false);
    app.send_keys("C-c C-c");
    app.wait_for("the draft kept", |state| drafts(state, "@stack"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!flow.at("sent.2").exists(), "nothing told what goes");
    app.send_keys("C-c C-c");
    let second = sent(2);
    let calls = r"(1 call outside the project)\nmain  main.txt:3\nstart  main.txt:5\n";
    assert!(second.contains(calls), "{second}");

    app.send_keys(&format!("M-x {} RET", typing("debug-continue")));
    is_gone(flow.adapter());
    name_in_draft(&mut app, "variables", false);
    for _ in 0..2 {
        app.send_keys("C-c C-c");
        app.wait_for("the draft kept", |state| drafts(state, "@variables"));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !flow.at("sent.3").exists(),
        "values of a program that ended"
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_build_that_fails_starts_nothing() {
    let flow = Flow::new("debug-build");
    let mut app = flow.start();
    app.send_keys(&format!("M-x {} RET", typing("debug")));
    prompt(&mut app, "Debug");
    app.send_keys(&format!("{} RET", typing("prog")));
    prompt(&mut app, "Build first");
    let command = format!("{} SPC {}", typing("touch"), typing("built;false"));
    app.send_keys(&format!("{command} RET"));
    let started = Instant::now();
    while !flow.root.join("built").exists() {
        assert!(started.elapsed() < Duration::from_secs(20), "no build");
        std::thread::sleep(Duration::from_millis(50));
    }
    // No start waits any more: `debug` asks from its beginning.
    std::thread::sleep(Duration::from_secs(1));
    app.send_keys(&format!("M-x {} RET", typing("debug-quit")));
    app.wait_for("nothing to end", |state| {
        state["echo"] == "No program is debugged here"
    });
    assert!(!flow.at("env").exists(), "the adapter was started");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_program_ends_with_its_output_s_buffer_and_with_oso() {
    let flow = Flow::new("debug-ends");
    let mut app = flow.start();
    flow.debug(&mut app);
    let first = flow.adapter();
    assert!(process_exists(first));
    app.send_keys(&format!("M-x {} RET", typing("debug-show-output")));
    output_opens(&mut app);
    app.send_keys("C-x o C-x k RET");
    app.wait_for("the question", |state| {
        (state["prompts"][0]["prompt"].as_str()).is_some_and(|label| label.contains("(y or n)"))
    });
    app.send_keys("y");
    is_gone(first);
    assert_eq!(flow.asked("disconnect").len(), 1);

    // Back to the code: a stop moves nobody who is elsewhere.
    app.send_keys("C-x o");
    flow.debug(&mut app);
    let second = flow.adapter();
    assert_ne!(first, second);
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
    // Asked to end its program, not only signalled.
    assert_eq!(flow.asked("disconnect").len(), 2);
    is_gone(second);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_unknown_program_gets_no_breakpoint_one_runs_a_project_and_trust_taken_back_ends_it() {
    let flow = Flow::new("debug-trust");
    let mut app = flow.start();
    app.send_keys("M-<");
    app.send_keys(&format!("M-x {} RET", typing("debug")));
    prompt(&mut app, "Debug");
    app.send_keys(&format!("{} RET", typing("prog")));
    prompt(&mut app, "Build first");
    // It passes, and did not write the program.
    app.send_keys(&format!("{} RET", typing("true")));
    prompt(&mut app, "prog was not written by this build");
    app.send_keys("n");
    flow.stands(&mut app, 2);
    let first = flow.adapter();
    assert_eq!(flow.asked("setBreakpoints"), Vec::<Value>::new());

    app.send_keys(&format!("M-x {} RET", typing("debug")));
    prompt(&mut app, "Debug");
    app.send_keys(&format!("{} RET", typing("prog")));
    prompt(&mut app, "prog is being debugged here");
    assert!(process_exists(first));
    app.send_keys("y");
    prompt(&mut app, "Build first");
    is_gone(first);
    // The command that ran before is filled in: the build is the same.
    app.send_keys("RET");
    prompt(&mut app, "prog was not written by this build");
    app.send_keys("y");
    let started = Instant::now();
    while flow.asked("setBreakpoints").is_empty() {
        assert!(started.elapsed() < Duration::from_secs(20), "none is sent");
        std::thread::sleep(Duration::from_millis(50));
    }
    let second = flow.adapter();
    assert_ne!(first, second);

    app.send_keys(&format!("M-x {} RET", typing("untrust-project")));
    is_gone(second);
}

/// Types `line` at the debugger's prompt.
fn debug_line(app: &mut App, line: &str) {
    app.send_keys("M-<");
    app.send_keys(&format!("M-x {} RET", typing("debug")));
    prompt(app, "Debug");
    let words: Vec<String> = line.split(' ').map(typing).collect();
    app.send_keys(&format!("{} RET", words.join(" SPC ")));
}

/// Takes the one row `row` that the debugger's prompt lists, and types `more` after it.
fn debug_row(app: &mut App, row: &str, more: &str) {
    app.send_keys("M-<");
    app.send_keys(&format!("M-x {} RET", typing("debug")));
    app.wait_for("the program's row", |state| {
        state["prompts"][0]["completion"]["rows"] == json!([row])
    });
    let words: Vec<String> = more.split(' ').map(typing).collect();
    app.send_keys(&format!("C-n TAB SPC {} RET", words.join(" SPC ")));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_cargo_run_is_built_and_its_program_starts_where_a_shell_would_run_it() {
    let flow = Flow::new("debug-cargo");
    let at = flow.scratch.path().display();
    flow.scratch.write("proj-debug/tools/x/main.rs", b"");
    let package = b"[package]\nname = \"shop\"\nedition = \"2024\"\n";
    flow.scratch.write("proj-debug/Cargo.toml", package);
    flow.scratch.write("proj-debug/src/main.rs", b"");
    flow.scratch.write(
        "proj-debug/.cargo/config.toml",
        b"[env]\nA = \"1\"\n[target.x]\nrunner = \"wrap\"\n",
    );
    // The keys in cargo's own order: a line of its for programs is known by its first one.
    let artifact = |name: &str| {
        format!(
            r#"{{"reason":"compiler-artifact","target":{{"kind":["bin"],"name":"{name}"}},"executable":"{}","fresh":false}}"#,
            flow.root.join("prog").display()
        )
    };
    // Its first build compiles the program, the next one does not, and one with no `--bin` has two.
    let (one, two) = (artifact("shop"), artifact("other"));
    let lines = format!(
        "echo \"$(/bin/pwd) $CARGO_PROFILE_DEV_DEBUG $*\" >> '{at}/built'\n\
         echo '{one}' | if [ -e '{at}/fresh' ]; then sed 's/\"fresh\":false/\"fresh\":true/'; else cat; fi\n\
         : > '{at}/fresh'\ncase \"$*\" in *--bin=*) ;; *) echo '{two}' ;; esac\n"
    );
    let cargo = write_script(&flow.scratch, "bin/cargo", &lines);
    failures::stops_at_a_panic(&flow);
    let mut app = flow.start_with(&[("OSO_DEV_CARGO", cargo.as_os_str())]);

    debug_line(&mut app, "cargo run --config x");
    // What is said holds what the person typed, so it is withheld.
    app.wait_for("the word refused", |state| {
        state["prompts"].as_array().is_none_or(Vec::is_empty) && state.get("echo").is_none()
    });
    assert!(!flow.at("built").exists());

    debug_line(&mut app, "cd tools/x && cargo run --bin shop -- --port 80");
    flow.stands(&mut app, 2);
    let first = flow.adapter();
    let place = flow.root.join("tools/x");
    let built = format!(
        "{} true build --message-format=json-render-diagnostics --bin=shop\n",
        place.display()
    );
    assert_eq!(flow.read("built"), built);
    let launch = &flow.asked("launch")[0];
    keeps_real_types_unasked(launch);
    shows_rust(&flow, launch);
    let located = format!("{} 0 --print sysroot\n", place.display());
    assert_eq!(flow.read("located"), located);
    assert_eq!(launch["program"], json!(flow.root.join("prog")));
    assert_eq!(launch["args"], json!(["--port", "80"]));
    assert_eq!(launch["cwd"], json!(place));
    assert_eq!(flow.asked("setBreakpoints").len(), 1);
    failures::panics_are_asked_for(&flow, 1);
    failures::stands_at_a_panic(&mut app);

    // Cargo compiled nothing, and the program is known from the first start: no question but the one about
    // the session that goes on. The project's program is a row, taken to add an argument. With no toolchain it
    // starts as well, with nothing loaded.
    flow.scratch.write("no-toolchain", b"");
    debug_row(&mut app, "cargo run --bin shop", "-- 81");
    prompt(&mut app, "prog is being debugged here");
    app.send_keys("y");
    is_gone(first);
    let started = Instant::now();
    while flow.asked("setBreakpoints").len() < 2 {
        assert!(started.elapsed() < Duration::from_secs(20), "none is sent");
        std::thread::sleep(Duration::from_millis(50));
    }
    let second = flow.adapter();
    let launch = &flow.asked("launch")[1];
    assert_eq!(launch["args"], json!(["81"]));
    assert_eq!(loaded(launch), [""; 0]);
    assert_eq!(launch["cwd"], json!(flow.root));
    // It is Rust's without a toolchain too.
    failures::panics_are_asked_for(&flow, 2);
    app.send_keys(&format!("M-x {} RET", typing("debug-quit")));
    is_gone(second);

    // Two programs: none is started, and no start waits any more.
    debug_line(&mut app, "cargo run");
    let started = Instant::now();
    while flow.read("built").lines().count() < 3 {
        assert!(started.elapsed() < Duration::from_secs(20), "no build");
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_secs(1));
    app.send_keys(&format!("M-x {} RET", typing("debug-quit")));
    app.wait_for("nothing to end", |state| {
        state["echo"] == "No program is debugged here"
    });
    assert_eq!(flow.adapter(), second);
}

/// `debug-test-at-point` shows its line the first time, builds the test with cargo, debugs the one program that
/// has it, and runs it alone, where its package is. Once agreed to, another test of the project shows no line.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_test_at_the_cursor_is_built_and_debugged() {
    const LINE: &str = "cargo test --lib -- tests::adds --exact --include-ignored";
    let mut flow = Flow::new("debug-test");
    let source = "#[test]\nfn first() {}\n\nmod tests {\n    #[test]\n    fn adds() {\n        assert!(true);\n    }\n}\n";
    let at = flow.scratch.path().display().to_string();
    for (file, text) in [
        (
            "Cargo.toml",
            "[package]\nname = \"shop\"\nedition = \"2024\"\n",
        ),
        ("src/lib.rs", source),
    ] {
        (flow.scratch).write(&format!("proj-debug/{file}"), text.as_bytes());
    }
    tells_of_a_test(&flow);
    let cargo = cargo_of_tests(&flow, &at);
    // No language server is asked for the source.
    fs::write(&flow.config, "[lsp]\nstart = \"manual\"\n").unwrap();
    flow.file = "src/lib.rs";
    let mut app = flow.start_with(&[("OSO_DEV_CARGO", cargo.as_os_str())]);

    app.send_keys("M-< C-n C-n C-n C-n C-n");
    // The tests are known once the file was read by its grammar.
    let started = Instant::now();
    loop {
        app.send_keys(&format!("M-x {} RET", typing("debug-test-at-point")));
        std::thread::sleep(Duration::from_millis(300));
        let state = app.state();
        if state["prompts"][0]["completion"]["rows"] == json!([LINE]) {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{state}");
    }
    assert!(!flow.at("built").exists(), "nothing runs before the answer");
    app.send_keys("RET");
    let args = || {
        flow.asked("launch")
            .last()
            .map(|launch| launch["args"].clone())
    };
    let harness = json!([
        "tests::adds",
        "--exact",
        "--include-ignored",
        "--nocapture",
        "--test-threads=1"
    ]);
    starts(&flow, 1);
    assert_eq!(args(), Some(harness.clone()));
    let built = format!(
        "{} true test --no-run --message-format=json-render-diagnostics --lib\n",
        flow.root.display()
    );
    assert_eq!(flow.read("built"), built);
    let launch = &flow.asked("launch")[0];
    assert_eq!(launch["program"], json!(flow.root.join("prog")));
    assert_eq!(launch["cwd"], json!(flow.root));
    let variable = format!("CARGO_MANIFEST_DIR={}", flow.root.display());
    assert_eq!(launch["env"], json!([variable]));
    is_gone(flow.adapter());

    // Agreed to: no prompt, for another test too.
    app.send_keys("M-< C-n");
    app.send_keys(&format!("M-x {} RET", typing("debug-test-at-point")));
    starts(&flow, 2);
    assert_eq!(args().unwrap()[0], "first");
    is_gone(flow.adapter());
}

/// Has the fake's program tell of one test that passed, and end.
fn tells_of_a_test(flow: &Flow) {
    let said = "\nrunning 1 test\ntest tests::adds ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored\n";
    let script = json!([{"on": "configurationDone", "do": [
        {"reply": null},
        {"event": "output", "body": {"category": "stdout", "output": said}},
        {"event": "exited", "body": {"exitCode": 0}},
        {"event": "terminated"}
    ]}]);
    (flow.scratch).write("script.json", script.to_string().as_bytes());
}

/// A stand-in for cargo that notes how it was run, and tells of a program of tests beside an ordinary one.
fn cargo_of_tests(flow: &Flow, at: &str) -> PathBuf {
    let artifact = |test: bool| {
        format!(
            r#"{{"reason":"compiler-artifact","manifest_path":"{root}/Cargo.toml","target":{{"kind":["lib"],"name":"shop","src_path":"{root}/src/lib.rs"}},"profile":{{"test":{test}}},"executable":"{root}/prog","fresh":false}}"#,
            root = flow.root.display()
        )
    };
    let lines = format!(
        "echo \"$(/bin/pwd) $CARGO_PROFILE_TEST_DEBUG $*\" >> '{at}/built'\n\
         echo '{}'\necho '{}'\n",
        artifact(false).replace("\"lib\"]", "\"bin\"]"),
        artifact(true)
    );
    write_script(&flow.scratch, "bin/cargo", &lines)
}

/// Waits until the debugger was started `times` times.
#[track_caller]
fn starts(flow: &Flow, times: usize) {
    let started = Instant::now();
    while flow.asked("launch").len() < times {
        assert!(started.elapsed() < Duration::from_secs(20), "no start");
        std::thread::sleep(Duration::from_millis(50));
    }
}
