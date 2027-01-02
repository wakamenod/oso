//! Each request as it goes out, and what can never go out.
//!
//! Must not depend on: a process or a real adapter.

use std::path::absolute;

use super::*;

fn said(ask: &Ask) -> Value {
    serde_json::from_slice(&ask.body(5)).unwrap()
}

fn launch() -> Launch {
    let (program, cwd) = (absolute("prog").unwrap(), absolute("dir").unwrap());
    Launch::lldb(&program, &["--port".into(), "$(id) `id`".into()], &cwd)
        .unwrap_or_else(|_| panic!("a name"))
}

fn value(how: How) -> Ask {
    Ask::Evaluate {
        frame: 4,
        text: Expression::new(" `id` a->b ").unwrap(),
        how,
    }
}

fn plain(rows: &[u32]) -> Vec<Breakpoint> {
    let point = |&row| Breakpoint {
        row,
        condition: None,
    };
    rows.iter().map(point).collect()
}

/// Every request there is.
fn all() -> Vec<Ask> {
    let file = FileBreakpoints::new(&absolute("a.rs").unwrap(), &plain(&[0, 9]))
        .unwrap_or_else(|_| panic!("a name"));
    vec![
        Ask::Initialize,
        Ask::Launch(launch()),
        Ask::SetBreakpoints(file),
        Ask::ConfigurationDone,
        Ask::Threads,
        Ask::Frames {
            thread: 1,
            from: 50,
        },
        Ask::Scopes { frame: 2 },
        Ask::Variables { of: 3, from: 100 },
        Ask::Continue { thread: 1 },
        Ask::Next { thread: 1 },
        Ask::StepIn { thread: 1 },
        Ask::StepOut { thread: 1 },
        Ask::Pause { thread: 1 },
        Ask::Disconnect,
        value(How::Look),
        value(How::WorkOut),
        Ask::Locations { of: 8 },
    ]
}

#[test]
fn a_request_has_its_number_its_name_and_its_arguments() {
    let named: Vec<&str> = all().iter().map(Ask::command).collect();
    assert_eq!(
        named,
        [
            "initialize",
            "launch",
            "setBreakpoints",
            "configurationDone",
            "threads",
            "stackTrace",
            "scopes",
            "variables",
            "continue",
            "next",
            "stepIn",
            "stepOut",
            "pause",
            "disconnect",
            "evaluate",
            "evaluate",
            "locations"
        ]
    );
    for ask in all() {
        let said = said(&ask);
        assert_eq!(
            (&said["seq"], &said["type"]),
            (&json!(5), &json!("request"))
        );
        assert_eq!(said["command"], ask.command());
    }
    let of = |index: usize| said(&all()[index])["arguments"].clone();
    assert_eq!(
        of(2)["breakpoints"],
        json!([{"line": 1}, {"line": 10}]),
        "from 1"
    );
    assert_eq!(of(3), Value::Null);
    assert_eq!(
        of(5),
        json!({"threadId": 1, "startFrame": 50, "levels": FRAMES_MAX})
    );
    assert_eq!(of(6), json!({"frameId": 2}));
    assert_eq!(
        of(7),
        json!({"variablesReference": 3, "start": 100, "count": VARIABLES_MAX})
    );
    assert_eq!(of(8), json!({"threadId": 1}));
    assert_eq!(of(16), json!({"locationReference": 8}));
    assert_eq!(of(13)["terminateDebuggee"], true);
}

#[test]
fn an_expression_is_looked_at_or_worked_out_and_never_a_command() {
    for (how, context) in [(How::Look, "hover"), (How::WorkOut, "watch")] {
        assert_eq!(
            said(&value(how))["arguments"],
            json!({"expression": "`id` a->b", "frameId": 4, "context": context})
        );
    }
    let long = "a".repeat(EXPRESSION_BYTES_MAX);
    assert_eq!(Expression::new(&long).unwrap().as_str(), long);
    for bad in [
        "",
        " \t",
        "a\nb",
        "a\rb",
        "a\0",
        "a\u{2028}b",
        &(long + "a"),
    ] {
        assert!(Expression::new(bad).is_none(), "{bad:?}");
    }
    let shown = format!("{:?}", Expression::new("token").unwrap());
    assert!(!shown.contains("token"), "{shown}");
}

#[test]
fn oso_claims_nothing_that_lets_an_adapter_start_a_program() {
    let claimed = said(&Ask::Initialize)["arguments"].clone();
    assert_eq!(claimed["supportsRunInTerminalRequest"], false);
    assert_eq!(claimed["supportsStartDebuggingRequest"], false);
}

#[test]
fn a_launch_is_the_program_and_osos_own_settings_alone() {
    let said = said(&Ask::Launch(launch()))["arguments"].clone();
    let mut names: Vec<&String> = said.as_object().unwrap().keys().collect();
    names.sort();
    assert_eq!(
        names,
        ["args", "cwd", "initCommands", "program", "stopOnEntry"]
    );
    assert_eq!(
        said["args"],
        json!(["--port", "$(id) `id`"]),
        "as typed, for no shell"
    );
    // The adapter carries these out before it starts the program. The last keeps a look at another
    // thread's variables from disturbing it.
    assert_eq!(
        said["initCommands"],
        json!([
            "settings set target.load-script-from-symbol-file false",
            "settings set symbols.auto-download off",
            "settings set target.prefer-dynamic-value no-dynamic-values",
        ])
    );
}

#[test]
fn only_the_look_for_real_types_changes_where_it_is_asked_for() {
    let told = |launch| said(&Ask::Launch(launch))["arguments"].clone();
    let mut plain = told(launch());
    let commands = plain["initCommands"].as_array_mut().unwrap();
    assert!(commands.pop().unwrap().to_string().contains("dynamic"));
    assert_eq!(told(launch().with_real_types()), plain);
}

#[test]
fn a_program_gets_the_variables_that_oso_names() {
    let launch = launch()
        .with_variable("A", "/a b")
        .with_variable("B", "x=y");
    let said = said(&Ask::Launch(launch))["arguments"].clone();
    assert_eq!(said["env"], json!(["A=/a b", "B=x=y"]));
}

#[cfg(unix)]
#[test]
fn rust_s_formatters_are_loaded_after_the_settings_and_osos_own_last() {
    let enums = Path::new("/state/debug/rust/oso_rust_enums.py");
    let with = |etc: &str| launch().with_rust(Path::new(etc), enums);
    let told = |launch| said(&Ask::Launch(launch))["arguments"].clone();
    let (plain, rust) = (told(launch()), told(with("/tool chain/it's/etc").unwrap()));
    let (before, after) = (&plain["initCommands"], &rust["initCommands"]);
    let before = before.as_array().unwrap();
    let after = after.as_array().unwrap();
    assert_eq!(after[..before.len()], before[..]);
    // With it LLDB asks for no value's parts by itself, so oso's own file gives the enums their text (ADR 0371).
    let setting = json!("settings set target.prefer-dynamic-value no-dynamic-values");
    assert!(before.contains(&setting), "{before:?}");
    assert_eq!(
        after[before.len()..],
        [
            json!("command script import \"/tool chain/it's/etc/lldb_lookup.py\""),
            json!("command source -s 0 \"/tool chain/it's/etc/lldb_commands\""),
            json!("command script import \"/state/debug/rust/oso_rust_enums.py\""),
        ]
    );
    for etc in ["/a\"b", "/a\\b", "/a`b`", "/a\nb", "relative"] {
        assert!(with(etc).is_err(), "{etc:?}");
    }
    assert!(launch().with_rust(enums, Path::new("/a`b.py")).is_err());
}

#[cfg(unix)]
#[test]
fn the_formatter_of_objective_c_s_items_is_loaded_after_the_settings() {
    let told = |launch| said(&Ask::Launch(launch))["arguments"]["initCommands"].clone();
    let items = Path::new("/a state/debug/objc/oso_objc_items.py");
    let mut wanted = told(launch());
    let import = "command script import \"/a state/debug/objc/oso_objc_items.py\"";
    wanted.as_array_mut().unwrap().push(json!(import));
    assert_eq!(told(launch().with_objc_items(items).unwrap()), wanted);
    for not in ["/a`b.py", "/a\"b.py", "near.py"] {
        assert!(launch().with_objc_items(Path::new(not)).is_err(), "{not}");
    }
}

#[test]
fn what_goes_on_is_told() {
    let runs: Vec<&str> = all()
        .iter()
        .filter(|ask| ask.runs())
        .map(Ask::command)
        .collect();
    assert_eq!(runs, ["continue", "next", "stepIn", "stepOut"]);
}

#[test]
fn a_condition_goes_as_typed_and_shows_in_no_debug_output() {
    let point = Breakpoint {
        row: 0,
        condition: Expression::new("pin == 4711"),
    };
    let file = FileBreakpoints::new(&absolute("a.rs").unwrap(), &[point])
        .unwrap_or_else(|_| panic!("a name"));
    assert!(!format!("{file:?}").contains("4711"));
    let said = said(&Ask::SetBreakpoints(file));
    let wanted = json!([{"line": 1, "condition": "pin == 4711"}]);
    assert_eq!(said["arguments"]["breakpoints"], wanted);
}

#[test]
fn a_file_is_named_by_an_absolute_path_and_has_a_bound_of_breakpoints() {
    let near = Path::new("a.rs");
    assert!(FileBreakpoints::new(near, &plain(&[0])).is_err());
    assert!(Launch::lldb(near, &[], &absolute("d").unwrap()).is_err());
    assert!(Launch::lldb(&absolute("p").unwrap(), &[], near).is_err());
    let far = absolute("a.rs").unwrap();
    let rows: Vec<u32> = (0..=BREAKPOINTS_MAX as u32).collect();
    let file = FileBreakpoints::new(&far, &plain(&rows)).unwrap_or_else(|_| panic!("a name"));
    assert_eq!(file.points(), plain(&rows[..BREAKPOINTS_MAX]));
    let last = FileBreakpoints::new(&far, &plain(&[u32::MAX])).unwrap_or_else(|_| panic!("a name"));
    let said = said(&Ask::SetBreakpoints(last));
    assert_eq!(said["arguments"]["breakpoints"][0]["line"], 1_u64 << 32);
}

#[cfg(unix)]
#[test]
fn a_path_that_is_no_text_cannot_be_named() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    let path = Path::new(OsStr::from_bytes(b"/a\xff.rs"));
    assert!(FileBreakpoints::new(path, &plain(&[0])).is_err());
}

#[test]
fn a_go_program_is_started_from_its_file_and_gets_its_variables_by_name() {
    let (program, cwd) = (absolute("/s/prog").unwrap(), absolute("/w").unwrap());
    let launch = Launch::delve(&program, &["-p".into()], &cwd).unwrap();
    let said = Ask::Launch(launch.with_variable("A", "1=2").with_real_types()).arguments();
    let wanted = json!({
        "mode": "exec", "program": program, "args": ["-p"], "cwd": cwd,
        "stopOnEntry": false, "hideSystemGoroutines": true, "env": {"A": "1=2"}
    });
    assert_eq!(said, Some(wanted));
    assert!(Launch::delve(Path::new("prog"), &[], &cwd).is_err());
}

#[test]
fn delve_gets_no_look_that_could_run_code_and_no_command_of_its_own() {
    let refuses = |by: By, text: &str, how| {
        let text = Expression::new(text).unwrap();
        by.refuses(&text, how).is_some()
    };
    for text in [
        "cart",
        "cart.items[2].price",
        "*p",
        "&x",
        "caller",
        "a + b",
        "m[\"call\"]",
        "dlvs",
        // As delve names the parts of a value.
        "(*cart).items[2]",
        "*(*p)",
        "shape.(data)",
        "shape.(*main.Circle)",
        "m[\"f(1) /* \"]",
        "m[`a\\`]",
        "(a + b) * 2 / (c)",
    ] {
        assert!(!refuses(By::Delve, text, How::Look), "{text}");
        assert!(!refuses(By::Delve, text, How::WorkOut), "{text}");
    }
    for text in [
        "call f()",
        "call\u{a0}f",
        " call x = 3",
        "f()",
        "x.String()",
        "m[f(1)]",
        "call",
        "f (x)",
        "f\u{3000}(x)",
        "f/**/(x)",
        "f/* a */ (x)",
        "f//",
        "(f)(1)",
        "fs[0]()",
        "(*p).String()",
        "m[\"a\\\"\"] + f(1)",
        "m[`a\\`] + f(1)",
        "\"a\"(1)",
        "func() int { return 1 }()",
        "[]byte(s)",
        "日本(1)",
    ] {
        assert!(refuses(By::Delve, text, How::Look), "{text}");
        assert!(!refuses(By::Delve, text, How::WorkOut), "{text}");
        assert!(!refuses(By::Lldb, text, How::Look), "{text}");
    }
    for text in ["dlv config x", "  dlv  source a", "dlv"] {
        assert!(refuses(By::Delve, text, How::Look), "{text}");
        assert!(refuses(By::Delve, text, How::WorkOut), "{text}");
        assert!(!refuses(By::Lldb, text, How::WorkOut), "{text}");
    }
}

#[test]
fn a_python_program_is_started_by_its_own_python_and_gets_no_variable_by_the_message() {
    let [python, file, cwd] = ["/w/.venv/bin/python", "/w/main.py", "/w"].map(absolute);
    let (python, file, cwd) = (python.unwrap(), file.unwrap(), cwd.unwrap());
    let flags = ["-X".to_owned(), "dev".to_owned()];
    let said = |target| {
        let launch = Launch::debugpy((&python, &flags), target, &["-p".into()], &cwd).unwrap();
        Ask::Launch(launch).arguments().unwrap()
    };
    let mut wanted = json!({
        "python": [python], "pythonArgs": ["-X", "dev"], "program": file, "args": ["-p"],
        "cwd": cwd, "console": "internalConsole", "subProcess": false
    });
    assert_eq!(said(PythonTarget::File(&file)), wanted);
    wanted.as_object_mut().unwrap().remove("program");
    wanted["module"] = json!("shop.cli");
    assert_eq!(said(PythonTarget::Module("shop.cli")), wanted);
    let near = PythonTarget::File(Path::new("main.py"));
    assert!(Launch::debugpy((&python, &[]), near, &[], &cwd).is_err());
    // Each variable by its name, as debugpy wants them.
    let launch = Launch::debugpy((&python, &[]), PythonTarget::Module("shop"), &[], &cwd).unwrap();
    let launch = launch.with_variable("A", "1").with_variable("B", "x=y");
    let said = Ask::Launch(launch).arguments().unwrap();
    assert_eq!(said["env"], json!({"A": "1", "B": "x=y"}));
}

#[test]
fn a_look_in_a_python_program_is_a_way_to_a_value() {
    let refuses = |text: &str, how| {
        let text = Expression::new(text).unwrap();
        By::Debugpy.refuses(&text, how).is_some()
    };
    assert!(!refuses("cart.items[0]", How::Look));
    assert!(refuses("cart.total()", How::Look));
    assert!(!refuses("cart.total()", How::WorkOut));
}

#[test]
fn a_caller_that_starts_the_program_itself_is_given_it_as_it_was_named() {
    let launch = Launch::lldb(
        &std::path::absolute("/p/prog").unwrap(),
        &["--port".into(), "a b".into()],
        &std::path::absolute("/p").unwrap(),
    )
    .unwrap();
    let plain = launch.command().unwrap();
    assert_eq!(
        (plain.program, plain.cwd),
        (
            std::path::absolute("/p/prog").unwrap(),
            std::path::absolute("/p").unwrap()
        )
    );
    assert_eq!(plain.args, ["--port", "a b"]);
    assert!(plain.env.is_empty());
    let named = launch.with_variable("URL", "x=y").command().unwrap();
    assert_eq!(named.env, [("URL".to_owned(), "x=y".to_owned())]);
    let text = format!("{named:?}");
    assert!(
        text.contains("URL") && !text.contains("x=y") && !text.contains("a b"),
        "{text}"
    );
    // No other adapter is known to attach to one.
    let go = Launch::delve(
        &std::path::absolute("/p/prog").unwrap(),
        &[],
        &std::path::absolute("/p").unwrap(),
    )
    .unwrap();
    assert!(go.command().is_none());
}

#[test]
fn a_python_program_in_a_terminal_keeps_its_output_and_has_oso_s_file_run_the_launcher() {
    // With a drive on Windows, where a path without one is not absolute.
    let [python, cwd, file] = ["/w/python", "/w", "/state/run it"].map(|at| absolute(at).unwrap());
    let launch = Launch::debugpy((&python, &[]), PythonTarget::Module("shop"), &[], &cwd).unwrap();
    let plain = launch.clone().0;
    let there = launch.in_terminal(&file).unwrap().0;
    assert_eq!(there["debugLauncherPython"], json!(file));
    assert_eq!(there["redirectOutput"], false);
    // The adapter is to start it itself, and not to ask oso.
    assert_eq!(there["console"], "internalConsole");
    let mut without = there.clone();
    for name in ["debugLauncherPython", "redirectOutput"] {
        without.as_object_mut().unwrap().remove(name);
    }
    assert_eq!(without, plain);
}
