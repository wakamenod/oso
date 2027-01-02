//! A program under the debugger in a terminal of the running app (ADR 0371): oso starts it there itself, halted, and the
//! adapter, a stand-in, is told its number. This test sets it going, as a debugger does. What is typed reaches it, a stop takes the
//! person back to the code, and its last screen stays. And an adapter that may not have the program. On macOS alone;
//! `terminal_elsewhere` has the other systems.
//!
//! Must not depend on: the app's internals, or what the tests of the session check.

use super::conditions::script;
use super::*;

/// What macOS's debugger says of a program that it may not have.
const REFUSED: &str = "attach failed (Not allowed to attach to process.)";

/// Makes `prog` a program that says what it got, reads a line, and waits, deaf to what asks it to end. The stand-in answers
/// `attach` with `answer`, and stops a while after it is asked to pause.
fn programs(flow: &Flow, answer: Value) {
    let at = flow.scratch.path().display();
    let program = format!(
        "#!/bin/sh\n/usr/bin/env > '{at}/own-env'; /bin/pwd > '{at}/own-cwd'; echo $$ > '{at}/own-pid'\n\
         [ -t 0 ] && [ -t 1 ] && echo 'a terminal'; printf 'name? '\n\
         read -r line; echo \"hello $line\"; trap '' HUP TERM; trap 'echo resized' WINCH; while :; do /bin/sleep 1; done\n"
    );
    let program = (flow.scratch).write("proj-debug/prog", program.as_bytes());
    set_mode(&program, 0o755);
    script(
        flow,
        json!([
            {"on": "attach", "do": [answer, {"event": "initialized"}]},
            {"on": "configurationDone", "do": [{"reply": null}]},
            {"on": "pause", "do": [
                {"reply": null}, {"sleep_ms": 1500},
                {"event": "stopped", "body": {"reason": "pause", "threadId": 5}}
            ]},
            {"on": "stackTrace", "do": [{"reply": {"stackFrames": [
                {"id": 1, "name": "main", "line": 3, "source": {"path": flow.root.join("main.txt")}}
            ]}}]}
        ]),
    );
}

fn rows(state: &Value) -> Vec<String> {
    let terminal = (state["terminals"].as_array().into_iter().flatten())
        .find(|of| of["name"] == "*debug terminal: proj-debug*");
    let rows = terminal.and_then(|of| of["rows"].as_array());
    (rows.into_iter().flatten())
        .filter_map(|row| row.as_str().map(|row| row.trim_end().to_owned()))
        .collect()
}

/// Starts `prog` by `keys`, after a build. The session before is over a moment after its processes are gone, and until then
/// oso asks whether to end it: then it is asked once more.
fn starts_by(app: &mut App, keys: &str, asked: &str) {
    starts_to_build(app, keys, asked);
    app.send_keys(&format!("{} SPC {} RET", typing("touch"), typing("prog")));
}

/// As [`starts_by`], up to the question for the build.
fn starts_to_build(app: &mut App, keys: &str, asked: &str) {
    let started = Instant::now();
    loop {
        app.send_keys(&format!("M-< {keys}"));
        prompt(app, asked);
        app.send_keys(&format!("{} RET", typing("prog")));
        let state = app.wait_for("a question", |state| {
            (state["prompts"][0]["prompt"].as_str()).is_some_and(|label| !label.starts_with(asked))
        });
        let label = state["prompts"][0]["prompt"].as_str().unwrap();
        if label.starts_with("Build first") {
            break;
        }
        assert!(label.contains("is being debugged here"), "{label}");
        assert!(started.elapsed() < Duration::from_secs(20), "{label}");
        app.send_keys("n");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Waits for what the adapter was asked as `command` for the time `nth`, from 1.
fn asked(flow: &Flow, command: &str, nth: usize) -> Value {
    let started = Instant::now();
    loop {
        if let Some(asked) = flow.asked(command).get(nth - 1) {
            return asked.clone();
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "no {command} {nth}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Sets the program of the attach `nth` going, once the adapter was told that all is placed. Its number.
fn goes(flow: &Flow, nth: usize) -> u32 {
    let attach = asked(flow, "attach", nth);
    asked(flow, "configurationDone", nth);
    let number = attach["pid"].as_u64().unwrap().try_into().unwrap();
    assert!(!flow.at("own-pid").exists(), "it ran before");
    output_of("kill", &["-CONT", &format!("{number}")]).unwrap();
    number
}

/// It is oso's own child, with the number that the adapter was given, and was started as a terminal's program is.
fn is_oso_s_own(flow: &Flow, number: u32) {
    let claimed = flow.asked("initialize")[0].clone();
    assert_eq!(claimed["supportsRunInTerminalRequest"], false);
    assert!(flow.asked("launch").is_empty());
    assert_eq!(flow.read("own-pid").trim(), number.to_string());
    let root = fs::canonicalize(&flow.root).unwrap();
    assert_eq!(Path::new(flow.read("own-cwd").trim()), root);
    let env = flow.read("own-env");
    assert!(env.contains("TERM=xterm-256color"), "{env}");
    assert!(!env.contains("SHELL="), "{env}");
}

/// At the stop, with the code selected.
fn the_window_opens_and_the_size_waits(app: &mut App) {
    // The calls and the values show too, and the terminal keeps its window.
    let shown = app.wait_for("the debugger's window", |state| {
        (state["windows"].as_array()).is_some_and(|windows| windows.len() == 3)
    });
    assert_eq!(shown["buffer"]["name"], "main.txt");
    app.send_keys("C-x o");
    assert_eq!(app.state()["buffer"]["name"], "*debug: proj-debug*");
    app.send_keys("C-x o");
    assert_eq!(
        app.state()["buffer"]["name"],
        "*debug terminal: proj-debug*"
    );
    // That window left the terminal's less high. The program is not told while it stands: LLDB would stop it at the same
    // place once more, as its handler for that runs first.
    let told = |state: &Value| rows(state).iter().any(|row| row == "resized");
    std::thread::sleep(Duration::from_millis(2500));
    assert!(!told(&app.state()), "it was told of its new size");
    app.send_keys("C-x o C-c b c C-g");
    app.wait_for("the new size, as it goes on", told);
    // Closed, the window stays closed until the next start.
    app.send_keys("C-x o q");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_program_reads_keys_in_a_terminal_and_a_stop_goes_back_to_the_code() {
    let flow = Flow::new("debug-terminal");
    programs(&flow, json!({"reply": null}));
    let mut app = flow.start();
    starts_by(&mut app, "C-c b D", "Debug in a terminal in");
    let number = goes(&flow, 1);
    app.wait_for("the program's question", |state| {
        let rows = rows(state);
        ["a terminal", "name?"]
            .iter()
            .all(|wanted| rows.iter().any(|row| row == wanted))
    });
    is_oso_s_own(&flow, number);

    // It stands beside the code, and keys reach it. A stop that comes meanwhile goes back to the code.
    app.send_keys("C-c b z C-g C-x o");
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "*debug terminal: proj-debug*");
    app.send_keys(&format!("{} RET", typing("tama")));
    app.wait_for("what it read", |state| {
        rows(state).iter().any(|row| row.ends_with("hello tama"))
    });
    flow.stands(&mut app, 2);

    the_window_opens_and_the_size_waits(&mut app);

    // No agent ever reads it.
    app.send_keys("C-c b o");
    beside_is(&mut app, "*debug terminal: proj-debug*");
    app.send_keys("C-x o");
    let refused = app
        .run_command("terminal-allow-agent-read", None)
        .unwrap_err();
    assert!(
        refused.contains("Agents never read the terminal of a program"),
        "{refused}"
    );

    // The end takes the program with it, and leaves the last screen.
    app.send_keys("C-x o");
    let adapter = flow.adapter();
    app.send_keys(&format!("M-x {} RET", typing("debug-quit")));
    is_gone(adapter);
    is_gone(number);
    assert!(
        rows(&app.state())
            .iter()
            .any(|row| row.ends_with("hello tama"))
    );

    // The same line goes there again by the plain key.
    fs::remove_file(flow.at("own-pid")).unwrap();
    starts_by(&mut app, "C-c b d", "Debug in");
    let number = goes(&flow, 2);
    app.wait_for("the question again, on an empty screen", |state| {
        let rows = rows(state);
        rows.iter().any(|row| row == "name?") && !rows.iter().any(|row| row.ends_with("hello tama"))
    });
    // Closing the terminal ends the program.
    let adapter = flow.adapter();
    app.send_keys("C-x o C-x k RET");
    is_gone(adapter);
    is_gone(number);

    // With a prefix the plain key starts it without one.
    starts_by(&mut app, "C-u C-c b d", "Debug without a terminal in");
    asked(&flow, "launch", 1);
    assert_eq!(flow.asked("attach").len(), 2);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_program_that_the_debugger_may_not_have_never_runs_and_oso_says_why() {
    let flow = Flow::new("debug-terminal-refused");
    programs(&flow, json!({"fail": REFUSED}));
    let mut app = flow.start();
    starts_by(&mut app, "C-c b D", "Debug in a terminal in");
    let number = asked(&flow, "attach", 1)["pid"].as_u64().unwrap();
    output_opens(&mut app);
    is_gone(flow.adapter());
    is_gone(number.try_into().unwrap());
    assert!(!flow.at("own-pid").exists(), "it never ran");
    app.send_keys("C-x o");
    app.wait_for("why", |state| {
        let mut rows = state["text"]["rows"].as_array().into_iter().flatten();
        rows.any(|row| {
            (row.as_str()).is_some_and(|row| row.contains("macOS does not let prog be debugged"))
        })
    });
}

/// Started once more from the one window, which showed the terminal before: the code stays there, and the header does not say that
/// the program of before ended.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_second_start_leaves_the_code_its_window_and_says_no_end() {
    let flow = Flow::new("debug-terminal-again");
    programs(&flow, json!({"reply": null}));
    let mut app = flow.start();
    // With no build: its output takes a window by the rule of every run.
    starts_to_build(&mut app, "C-c b D", "Debug in a terminal in");
    app.send_keys("RET");
    prompt(&mut app, "Was prog built");
    app.send_keys("y");
    let number = goes(&flow, 1);
    let asks = |state: &Value| rows(state).iter().any(|row| row == "name?");
    app.wait_for("the program's question", asks);
    let adapter = flow.adapter();
    app.send_keys(&format!("M-x {} RET", typing("debug-quit")));
    is_gone(adapter);
    is_gone(number);
    app.send_keys("C-g C-x o");
    let in_terminal = |state: &Value, ended: bool| {
        let says = |line: &str| line.contains("killed by signal");
        state["buffer"]["name"] == "*debug terminal: proj-debug*"
            && (state["modeline"].as_str()).is_some_and(|line| says(line) == ended)
    };
    app.wait_for("the end in the header", |state| in_terminal(state, true));

    let code = flow.root.join("main.txt");
    app.send_keys("C-x 1 C-x C-f");
    prompt(&mut app, "Find file");
    app.send_keys(&format!("C-a C-k {} RET", typing(code.to_str().unwrap())));
    app.wait_for("the code", |state| state["buffer"]["name"] == "main.txt");
    fs::remove_file(flow.at("own-pid")).unwrap();
    starts_to_build(&mut app, "C-c b D", "Debug in a terminal in");
    // It is the program that was said to be right, so that is not asked again.
    app.send_keys("RET");
    goes(&flow, 2);
    let state = app.wait_for("the question again", asks);
    assert_eq!(state["buffer"]["name"], "main.txt");
    app.send_keys("C-g C-x o");
    app.wait_for("a header with no end", |state| in_terminal(state, false));
}

/// As the one window showed a build before, which every other run would take again (ADR 0247).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_build_for_the_debugger_leaves_the_code_its_window() {
    let flow = Flow::new("debug-terminal-build");
    programs(&flow, json!({"reply": null}));
    let mut app = flow.start();
    starts_by(&mut app, "C-c b D", "Debug in a terminal in");
    let number = goes(&flow, 1);
    let asks = |state: &Value| rows(state).iter().any(|row| row == "name?");
    app.wait_for("the program's question", asks);
    let adapter = flow.adapter();
    app.send_keys(&format!("M-x {} RET", typing("debug-quit")));
    is_gone(adapter);
    is_gone(number);

    // The window of the code shows the build's output, and then the code again.
    app.send_keys("C-g C-x 1 C-x b");
    prompt(&mut app, "Switch to buffer");
    app.send_keys(&format!(
        "{} SPC {} RET",
        typing("*run:"),
        typing("proj-debug*")
    ));
    app.wait_for("the build's output", |state| {
        state["buffer"]["name"] == "*run: proj-debug*"
    });
    app.send_keys("C-x b");
    prompt(&mut app, "Switch to buffer");
    app.send_keys(&format!("{} RET", typing("main.txt")));
    app.wait_for("the code", |state| state["buffer"]["name"] == "main.txt");
    fs::remove_file(flow.at("own-pid")).unwrap();
    starts_by(&mut app, "C-c b D", "Debug in a terminal in");
    goes(&flow, 2);
    let state = app.wait_for("the question again", asks);
    assert_eq!(state["buffer"]["name"], "main.txt");
}

/// What it said stands in the terminal, so the debugger's output does not open by itself.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_program_in_a_terminal_that_ends_with_a_code_opens_no_output() {
    let flow = Flow::new("debug-terminal-code");
    programs(&flow, json!({"reply": null}));
    let mut rules: Vec<Value> = serde_json::from_str(&flow.read("script.json")).unwrap();
    rules.retain(|rule| rule["on"] != "pause");
    rules.push(json!({"on": "pause", "do": [
        {"reply": null}, {"event": "exited", "body": {"exitCode": 3}}, {"event": "terminated"}
    ]}));
    script(&flow, json!(rules));
    let mut app = flow.start();
    starts_by(&mut app, "C-c b D", "Debug in a terminal in");
    goes(&flow, 1);
    app.wait_for("the program's question", |state| {
        rows(state).iter().any(|row| row == "name?")
    });
    let adapter = flow.adapter();
    app.send_keys("C-c b z");
    is_gone(adapter);
    session_is_over(&mut app);
    assert_eq!(beside(&mut app), "*debug terminal: proj-debug*");
    assert_eq!(app.state()["buffer"]["name"], "main.txt");
    app.send_keys("C-c b o");
    assert_eq!(app.state()["buffer"]["name"], "main.txt");
}

/// The size that oso's terminal draws at, as `stty size` says one.
fn drawn_at(state: &Value) -> String {
    let terminal = (state["terminals"].as_array().into_iter().flatten())
        .find(|of| of["name"] == "*debug terminal: proj-debug*");
    terminal.map_or_else(String::new, |of| {
        format!("{} {}", of["size"]["rows"], of["size"]["columns"])
    })
}

/// Starts `lines` as the program of a flow, waits for its word `ready`, goes to its terminal and makes that higher. Gives
/// the sizes before and after.
fn made_higher(flow: &Flow, app: &mut App, lines: &str) -> (String, String) {
    programs(flow, json!({"reply": null}));
    let at = flow.scratch.path().display();
    let program = format!("#!/bin/sh\necho $$ > '{at}/own-pid'\n{lines}");
    fs::write(flow.root.join("prog"), program).unwrap();
    starts_by(app, "C-c b D", "Debug in a terminal in");
    goes(flow, 1);
    let state = app.wait_for("its word", |state| {
        rows(state).iter().any(|row| row == "ready")
    });
    let before = drawn_at(&state);
    app.send_keys("C-x o C-x ^");
    let state = app.wait_for("a higher terminal", |state| drawn_at(state) != before);
    (before, drawn_at(&state))
}

/// macOS breaks off a read of a program under a debugger as it is told of a new size, if it has no handler for that. So it
/// is told once it has one, though it writes nothing then.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_program_with_no_handler_for_a_new_size_is_told_once_it_has_one() {
    let flow = Flow::new("debug-terminal-size");
    let mut app = flow.start();
    let lines = "echo ready; read -r line; echo \"$line $(stty size)\"; read -r line; trap 'stty size' WINCH\n\
                 while :; do /bin/sleep 0.2; done\n";
    let (before, after) = made_higher(&flow, &mut app, lines);
    std::thread::sleep(Duration::from_millis(1500));
    app.send_keys("w a s RET");
    let was = format!("was {before}");
    app.wait_for("the size that it was told", |state| {
        rows(state).contains(&was)
    });
    app.send_keys("RET");
    app.wait_for("the new size, once it listens", |state| {
        rows(state).contains(&after)
    });
}

/// The signal goes to the group in the foreground. With another one there it does not reach the program.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_program_s_child_in_the_foreground_is_told_a_new_size() {
    let flow = Flow::new("debug-terminal-child");
    let mut app = flow.start();
    let lines = "set -m\n/bin/sh -c 'trap \"stty size\" WINCH; echo ready; while :; do /bin/sleep 0.2; done'\n";
    let (_, after) = made_higher(&flow, &mut app, lines);
    app.wait_for("the child's new size", |state| rows(state).contains(&after));
}
