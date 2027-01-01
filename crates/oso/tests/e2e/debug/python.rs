//! A Python program in the running app (ADR 0371): `python` is started by a stand-in for debugpy, with the project's
//! own Python, once its files are saved, and nothing is built; what the adapter gets, a stop at an exception that
//! nothing catches, and which looks go to it. No Python and no debugpy is started.
//!
//! Must not depend on: the app's internals, or what the tests of the line, the look and the client check.

use super::conditions::{begins, script};
use super::*;

/// Writes the stand-in `fake/debugpy-adapter` and the project's environment, whose Python only fails.
fn stand_ins(flow: &Flow) -> PathBuf {
    let filters = json!([
        {"filter": "raised", "label": "Raised Exceptions", "default": false},
        {"filter": "uncaught", "label": "Uncaught Exceptions", "default": true}
    ]);
    let stopped = json!({
        "reason": "exception", "description": "'tea'", "text": "KeyError", "threadId": 5
    });
    script(
        flow,
        json!([
            {"on": "initialize", "do": [{"reply": {
                "supportsConfigurationDoneRequest": true, "supportsEvaluateForHovers": true,
                "exceptionBreakpointFilters": filters
            }}]},
            {"on": "configurationDone", "do": [
                {"reply": null}, {"event": "stopped", "body": stopped}
            ]},
            {"on": "variables", "do": [{"reply": {"variables": [
                {"name": "'tea'", "value": "7", "evaluateName": "prices['tea']", "variablesReference": 0},
                {"name": "made", "value": "1", "evaluateName": "make().made", "variablesReference": 0}
            ]}}]},
            {"on": "evaluate", "do": [{"reply": {"result": "7", "variablesReference": 0}}]}
        ]),
    );
    (flow.scratch).write("proj-debug/.venv/pyvenv.cfg", b"home = /made/up\n");
    let python = (flow.scratch).write("proj-debug/.venv/bin/python", b"#!/bin/sh\nexit 1\n");
    set_mode(&python, 0o755);
    // As a person's own would be: one that others can change is not taken.
    for (path, mode) in [
        ("", 0o755),
        (".venv", 0o755),
        (".venv/bin", 0o755),
        (".venv/pyvenv.cfg", 0o644),
    ] {
        set_mode(&flow.root.join(path), mode);
    }
    let at = flow.scratch.path().display();
    let fake = bin(env!("CARGO_BIN_EXE_fake-debug-adapter"));
    write_script(
        &flow.scratch,
        "fake/debugpy-adapter",
        &format!(
            "/usr/bin/env > '{at}/env'\n/bin/pwd > '{at}/cwd'\necho $$ > '{at}/pid'\necho \"$#\" > '{at}/words'\n\
             exec '{}' '{at}/script.json' 2>> '{at}/asked'\n",
            fake.display()
        ),
    )
}

/// With the debugger's window selected: a look at a part goes by the name that debugpy gave it, and none at one that
/// a call would be made for.
fn looks_at_no_call(flow: &Flow, app: &mut App) {
    let rows = app.state()["text"]["rows"].clone();
    let rows: Vec<&str> = (rows.as_array().unwrap().iter())
        .filter_map(Value::as_str)
        .collect();
    for wanted in ["made", "'tea'"] {
        let row = rows.iter().position(|row| row.trim().starts_with(wanted));
        let down = "C-n ".repeat(row.unwrap_or_else(|| panic!("no {wanted}: {rows:?}")));
        app.send_keys(&format!("M-< {down}e"));
    }
    let started = Instant::now();
    while flow.asked("evaluate").is_empty() {
        assert!(started.elapsed() < Duration::from_secs(20), "no look");
        std::thread::sleep(Duration::from_millis(50));
    }
    let looks = flow.asked("evaluate");
    assert_eq!(looks.len(), 1, "{looks:?}");
    assert_eq!(looks[0]["expression"], "prices['tea']");
    assert_eq!(looks[0]["context"], "hover");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_python_program_is_saved_and_started_and_stops_where_nothing_catches() {
    let flow = Flow::new("debug-python");
    (flow.scratch).write("proj-debug/tools/x/main.py", b"print(1)\n");
    let debugpy = stand_ins(&flow);
    let settings = format!(
        "[lsp]\nstart = \"manual\"\n[debug.projects.{:?}]\nenv = [\"DATABASE_URL\"]\n",
        flow.root.display().to_string()
    );
    fs::write(&flow.config, settings).unwrap();
    let mut app = flow.start_with(&[("OSO_DEV_DEBUGPY", debugpy.as_os_str())]);

    debug_line(&mut app, "python -c pass");
    app.wait_for("the flag refused", |state| {
        state["prompts"].as_array().is_none_or(Vec::is_empty) && state.get("echo").is_none()
    });

    // What is not saved yet is asked about, as before a run.
    app.send_keys(&format!("M-< {}", typing("x")));
    debug_line(&mut app, "cd tools/x && python -X dev main.py --port 80");
    prompt(&mut app, "Save main.txt before the run?");
    assert!(flow.asked("launch").is_empty());
    app.send_keys("y");
    flow.stands(&mut app, 2);
    assert!(
        fs::read(flow.root.join("main.txt"))
            .unwrap()
            .starts_with(b"x")
    );

    let root = fs::canonicalize(&flow.root).unwrap();
    let launch = &flow.asked("launch")[0];
    assert_eq!(
        *launch,
        json!({
            "python": [root.join(".venv/bin/python")], "pythonArgs": ["-X", "dev"],
            "program": root.join("tools/x/main.py"), "args": ["--port", "80"],
            "cwd": root.join("tools/x"), "console": "internalConsole", "subProcess": false
        })
    );
    assert_eq!(flow.read("words").trim(), "0");
    let cwd = flow.read("cwd");
    assert!(Path::new(cwd.trim()).ends_with("debug/empty"), "{cwd}");
    // The variable that the person named, by the environment alone, and no other of theirs.
    let env = flow.read("env");
    assert!(env.contains("DATABASE_URL=seen-shell"), "{env}");
    assert_eq!(env.matches("seen-").count(), 1, "{env}");
    assert!(
        env.contains("PYDEVD_UNBLOCK_THREADS_ON_VARIABLES_TIMEOUT=-1"),
        "{env}"
    );
    let filters = asked_last(&flow, "setExceptionBreakpoints", 1, "filters");
    assert_eq!(filters, json!(["uncaught"]));

    beside_is(&mut app, "*debug: proj-debug*");
    app.send_keys("C-x o");
    begins(&mut app, "stopped  an exception that nothing catches");
    let rows = app.state()["text"]["rows"].clone();
    assert_eq!(rows[1], "  KeyError: 'tea'");
    looks_at_no_call(&flow, &mut app);

    app.send_keys("C-c b p");
    prompt(&mut app, "Stop at");
    app.send_keys(&format!("{} RET", typing("Python")));
    let filters = asked_last(&flow, "setExceptionBreakpoints", 2, "filters");
    assert_eq!(filters, json!([]));

    let adapter = flow.adapter();
    app.send_keys(&format!("M-x {} RET", typing("debug-quit")));
    is_gone(adapter);
}
