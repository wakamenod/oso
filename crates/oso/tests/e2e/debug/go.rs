//! A Go program in the running app (ADR 0371): `go run` is built by a stand-in for `go` into oso's own directory,
//! and started by a stand-in for delve that connects to oso; what both get, a stop at a panic, and that nothing
//! is left; and the test at the cursor of a Go file. No Go and no delve is started.
//!
//! Must not depend on: the app's internals, or what the tests of the line, the place and the client check.

use super::conditions::{begins, script};
use super::*;

const PANIC: &str = "runtime error: index out of range [5] with length 3";

/// Writes the stand-ins `bin/go` and `fake/dlv`, and has the program stop at a panic.
fn stand_ins(flow: &Flow) -> (PathBuf, PathBuf) {
    let filters = [
        ("unrecovered-panic", "Unrecovered Panics"),
        ("runtime-fatal-throw", "Fatal Throws"),
    ];
    let filters = filters.map(|(id, label)| json!({"filter": id, "label": label, "default": true}));
    let stopped = json!({
        "reason": "exception", "description": "panic", "text": PANIC, "threadId": 5
    });
    script(
        flow,
        json!([
            {"on": "initialize", "do": [{"reply": {
                "supportsConfigurationDoneRequest": true, "supportsEvaluateForHovers": true,
                "exceptionBreakpointFilters": filters
            }}]},
            {"on": "configurationDone", "do": [
                {"reply": null}, {"stdout": "from the program"},
                {"event": "stopped", "body": stopped}
            ]},
            {"on": "variables", "do": [{"reply": {"variables": [
                {"name": "", "value": "shop.Cart {}", "evaluateName": "(*cart)", "variablesReference": 0},
                {"name": "lost", "value": "1", "variablesReference": 0}
            ]}}]},
            {"on": "evaluate", "do": [{"reply": {"result": "shop.Cart {}", "variablesReference": 0}}]}
        ]),
    );
    let at = flow.scratch.path().display();
    // The word after `-o` is the file to write.
    let go = write_script(
        &flow.scratch,
        "bin/go",
        &format!(
            "echo \"$(/bin/pwd) $*\" >> '{at}/built'\n/usr/bin/env > '{at}/go-env'\n\
             while [ \"$1\" != -o ]; do shift; done\n\
             printf '#!/bin/sh\\n' > \"$2\" && chmod 755 \"$2\"\n"
        ),
    );
    let fake = bin(env!("CARGO_BIN_EXE_fake-debug-adapter"));
    let dlv = write_script(
        &flow.scratch,
        "fake/dlv",
        &format!(
            "/usr/bin/env > '{at}/env'\n/bin/pwd > '{at}/cwd'\necho $$ > '{at}/pid'\necho \"$*\" > '{at}/words'\n\
             exec '{}' '{at}/script.json' \"$2\" 2>> '{at}/asked'\n",
            fake.display()
        ),
    );
    (go, dlv)
}

/// The messages of delve 1.28.0 at a deadlock, as a trial of 2027-01-01 kept them: its stop names no thread.
fn deadlock(flow: &Flow) {
    let said = "\"all goroutines are asleep - deadlock!\"";
    let stopped = json!({
        "reason": "exception", "description": "fatal error", "text": said,
        "allThreadsStopped": true, "hitBreakpointIds": [-2]
    });
    let at_go = "/opt/homebrew/Cellar/go/1.27.1/libexec/src/runtime/panic.go";
    let source = flow.root.join("main.txt");
    script(
        flow,
        json!([
            {"on": "configurationDone", "do": [{"reply": null}, {"event": "stopped", "body": stopped}]},
            {"on": "threads", "do": [{"reply": {"threads": [{"id": 1, "name": "[Go 1] main.main"}]}}]},
            {"on": "stackTrace", "nth": 1, "do": [{"reply": {"stackFrames": [
                {"id": 1000, "name": "runtime.throw", "line": 1, "source": {"path": at_go}},
                {"id": 1001, "name": "main.main", "line": 4, "source": {"path": source}}
            ], "totalFrames": 2}}]}
        ]),
    );
}

/// With the debugger's window selected: a look at a part goes by the name that delve gave it, and none at one with none.
fn looks_by_delve_s_name(flow: &Flow, app: &mut App) {
    let row = |app: &mut App, wanted: &str| {
        let rows = app.state()["text"]["rows"].clone();
        let mut rows = rows.as_array().unwrap().iter().filter_map(Value::as_str);
        rows.position(|row| row.contains(wanted))
            .unwrap_or_else(|| panic!("no {wanted}"))
    };
    for wanted in ["lost", "(no name)"] {
        let down = "C-n ".repeat(row(app, wanted));
        app.send_keys(&format!("M-< {down}e"));
    }
    let started = Instant::now();
    while flow.asked("evaluate").is_empty() {
        assert!(started.elapsed() < Duration::from_secs(20), "no look");
        std::thread::sleep(Duration::from_millis(50));
    }
    let looks = flow.asked("evaluate");
    assert_eq!(looks.len(), 1, "{looks:?}");
    assert_eq!(looks[0]["expression"], "(*cart)");
    assert_eq!(looks[0]["context"], "hover");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_go_run_is_built_into_oso_s_own_place_and_stops_at_a_panic() {
    let flow = Flow::new("debug-go");
    flow.scratch.write("proj-debug/go.mod", b"module shop\n");
    flow.scratch.write("proj-debug/tools/x/main.txt", b"");
    let (go, dlv) = stand_ins(&flow);
    let more = [
        ("OSO_DEV_GO", go.as_os_str()),
        ("OSO_DEV_DLV", dlv.as_os_str()),
        ("GOFLAGS", "-toolexec=seen-flags".as_ref()),
    ];
    let mut app = flow.start_with(&more);

    debug_line(&mut app, "go run -exec=wrap .");
    app.wait_for("the flag refused", |state| {
        state["prompts"].as_array().is_none_or(Vec::is_empty) && state.get("echo").is_none()
    });
    assert!(!flow.at("built").exists());

    debug_line(&mut app, "cd tools/x && go run -race . --port 80");
    flow.stands(&mut app, 2);
    let place = flow.root.join("tools/x");
    let launch = &flow.asked("launch")[0];
    let program = PathBuf::from(launch["program"].as_str().unwrap());
    assert_eq!(program.file_name().unwrap(), "x");
    let own = program.parent().unwrap();
    assert!(!program.starts_with(&flow.root) && program.is_file());
    let named = own.file_name().unwrap().to_str().unwrap();
    assert!(named.starts_with(&format!("{}-", app.pid())), "{named}");
    let built = flow.read("built");
    let (at, words) = built.trim_end().split_once(' ').unwrap();
    assert_eq!(Path::new(at), place);
    let to = words.strip_prefix("build -o ").unwrap();
    let flags = " -gcflags=all=-N -l -buildvcs=false -race .";
    let to = to.strip_suffix(flags).unwrap();
    assert_eq!(fs::canonicalize(to).unwrap(), program);
    assert_eq!(
        *launch,
        json!({
            "mode": "exec", "program": program, "args": ["--port", "80"], "cwd": place,
            "stopOnEntry": false, "hideSystemGoroutines": true, "env": {}
        })
    );
    let words = flow.read("words");
    assert!(words.starts_with("dap --client-addr=unix:/"), "{words}");
    // Neither gets what the person's shell has.
    for env in [flow.read("go-env"), flow.read("env")] {
        assert!(!env.is_empty() && !env.contains("seen-"), "{env}");
    }
    let filters = asked_last(&flow, "setExceptionBreakpoints", 1, "filters");
    assert_eq!(filters, json!(["unrecovered-panic", "runtime-fatal-throw"]));

    beside_is(&mut app, "*debug: proj-debug*");
    app.send_keys("C-x o");
    begins(&mut app, "stopped  a panic");
    let rows = app.state()["text"]["rows"].clone();
    assert_eq!(rows[1], format!("  {PANIC}"));

    looks_by_delve_s_name(&flow, &mut app);

    // A panic stops the program no more.
    app.send_keys("C-c b p");
    prompt(&mut app, "Stop at");
    app.send_keys(&format!("{} RET", typing("Go")));
    let filters = asked_last(&flow, "setExceptionBreakpoints", 2, "filters");
    assert_eq!(filters, json!([]));

    let adapter = flow.adapter();
    app.send_keys(&format!("M-x {} RET", typing("debug-quit")));
    is_gone(adapter);
    let started = Instant::now();
    while own.exists() {
        assert!(started.elapsed() < Duration::from_secs(20), "it is left");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Delve names no thread at a fatal error of the runtime: the window says all the same what it is, and where.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_fatal_error_is_shown_though_delve_names_no_thread_for_it() {
    let flow = Flow::new("debug-go-fatal");
    flow.scratch.write("proj-debug/go.mod", b"module shop\n");
    let (go, dlv) = stand_ins(&flow);
    deadlock(&flow);
    let more = [
        ("OSO_DEV_GO", go.as_os_str()),
        ("OSO_DEV_DLV", dlv.as_os_str()),
    ];
    let mut app = flow.start_with(&more);
    debug_line(&mut app, "go run .");
    flow.stands(&mut app, 3);
    assert_eq!(flow.asked("stackTrace")[0]["threadId"], 1);
    beside_is(&mut app, "*debug: proj-debug*");
    app.send_keys("C-x o");
    begins(&mut app, "stopped  a fatal error");
    let rows = app.state()["text"]["rows"].clone();
    assert_eq!(rows[1], "  \"all goroutines are asleep - deadlock!\"");

    let adapter = flow.adapter();
    app.send_keys("C-c b k");
    is_gone(adapter);
}

/// A debugger that tells of no thread, or of no call: the window opens and says that the program stands.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_stop_with_no_thread_and_no_call_is_shown_too() {
    let one = json!([{"id": 1, "name": "x"}]);
    for (name, threads) in [("debug-go-none", json!([])), ("debug-go-lost", one.clone())] {
        let flow = Flow::new(name);
        flow.scratch.write("proj-debug/go.mod", b"module shop\n");
        let (go, dlv) = stand_ins(&flow);
        let stopped = json!({"reason": "exception", "description": "fatal error", "text": "why"});
        script(
            &flow,
            json!([
                {"on": "configurationDone", "do": [{"reply": null}]},
                // The first two lists lead to the pause.
                {"on": "threads", "nth": 1, "do": [{"reply": {"threads": one}}]},
                {"on": "threads", "nth": 2, "do": [{"reply": {"threads": one}}]},
                {"on": "threads", "do": [{"reply": {"threads": threads}}]},
                {"on": "pause", "do": [{"reply": null}, {"event": "stopped", "body": stopped}]},
                {"on": "stackTrace", "do": [{"fail": "no such goroutine"}]}
            ]),
        );
        let more = [
            ("OSO_DEV_GO", go.as_os_str()),
            ("OSO_DEV_DLV", dlv.as_os_str()),
        ];
        let mut app = flow.start_with(&more);
        debug_line(&mut app, "go run .");
        starts(&flow, 1);
        // Without the build's window, so that the one that opens is seen.
        app.send_keys("C-x 1");
        let shown = |app: &mut App| app.state()["windows"].as_array().map(Vec::len);
        assert_eq!(shown(&mut app), Some(1));
        let started = Instant::now();
        while flow.asked("pause").is_empty() {
            app.send_keys("C-c b z C-g");
            assert!(started.elapsed() < Duration::from_secs(20), "no pause");
            std::thread::sleep(Duration::from_millis(100));
        }
        while shown(&mut app) != Some(2) {
            assert!(started.elapsed() < Duration::from_secs(40), "no window");
            std::thread::sleep(Duration::from_millis(50));
        }
        app.send_keys("C-x o");
        begins(&mut app, "stopped  a fatal error");
        let adapter = flow.adapter();
        app.send_keys("C-c b k");
        is_gone(adapter);
    }
}

/// The test at the cursor of a Go file: its line shows the first time, and it is run alone where its package is.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_test_at_the_cursor_of_a_go_file_is_built_and_debugged() {
    const LINE: &str = "go test -run '^TestAdd$' ./cart";
    let mut flow = Flow::new("debug-go-test");
    let source =
        "package cart\n\nimport \"testing\"\n\nfunc TestAdd(t *testing.T) {\n\tt.Log(1)\n}\n";
    (flow.scratch).write("proj-debug/go.mod", b"module shop\n");
    (flow.scratch).write("proj-debug/cart/cart_test.go", source.as_bytes());
    let (go, dlv) = stand_ins(&flow);
    let said = "=== RUN   TestAdd\n--- PASS: TestAdd (0.00s)\nPASS";
    script(
        &flow,
        json!([{"on": "configurationDone", "do": [
            {"reply": null}, {"stdout": said}, {"sleep_ms": 300},
            {"event": "exited", "body": {"exitCode": 0}}, {"event": "terminated"}
        ]}]),
    );
    // No language server is asked for the source.
    fs::write(&flow.config, "[lsp]\nstart = \"manual\"\n").unwrap();
    flow.file = "cart/cart_test.go";
    let more = [
        ("OSO_DEV_GO", go.as_os_str()),
        ("OSO_DEV_DLV", dlv.as_os_str()),
    ];
    let mut app = flow.start_with(&more);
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
    starts(&flow, 1);
    is_gone(flow.adapter());
    app.send_keys("C-c b o");
    beside_is(&mut app, "*debug output: proj-debug*");
    app.send_keys("C-x o");
    app.wait_for("how the test did", |state| {
        let mut rows = state["text"]["rows"].as_array().into_iter().flatten();
        rows.any(|row| row == "TestAdd passed")
    });
    let built = flow.read("built");
    let start = format!("{} test -c -o ", flow.root.display());
    assert!(built.starts_with(&start), "{built}");
    assert!(
        built.ends_with(" -gcflags=all=-N -l -buildvcs=false ./cart\n"),
        "{built}"
    );
    let launch = &flow.asked("launch")[0];
    assert_eq!(launch["args"], json!(["-test.v", "-test.run=^TestAdd$"]));
    assert_eq!(launch["cwd"], json!(flow.root.join("cart")));
}
