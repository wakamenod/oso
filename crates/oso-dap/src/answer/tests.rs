//! Answers and events as an adapter sends them, each bound at it and past it, and any JSON.
//!
//! Must not depend on: a process or a real adapter; bodies are written here by hand, some as
//! `lldb-dap` sent them in the trial of 2026-12-28.

use std::path::absolute;

use proptest::prelude::*;
use serde_json::json;

use super::*;
use crate::limits::tests::any_json;

#[test]
fn a_value_has_its_text_and_what_it_holds_and_none_is_no_guess() {
    let told = json!({"result": "a\nb", "type": "T", "variablesReference": 4});
    let value = Variable {
        name: "x * 2".into(),
        value: "a\\nb".into(),
        kind: Some("T".into()),
        holds: Some(4),
        declared: None,
        path: None,
    };
    assert_eq!(evaluated("x * 2", &told), Ok(value));
    assert_eq!(evaluated("x", &json!({"result": 5})), Err(NoList));
    assert_eq!(evaluated("x", &json!({"result": ""})).unwrap().value, "");
}

#[test]
fn a_variable_says_where_it_is_declared_and_no_line_of_a_file_is_no_place() {
    let body = json!({"variables": [
        {"name": "a", "value": "1", "variablesReference": 0, "declarationLocationReference": 8},
        {"name": "b", "value": "1", "variablesReference": 0, "declarationLocationReference": 0},
        {"name": "c", "value": "1", "variablesReference": 0, "declarationLocationReference": "8"},
        {"name": "d", "value": "1", "variablesReference": 0}
    ]});
    let told = variables(&body).unwrap().variables;
    let declared: Vec<_> = told.iter().map(|of| of.declared).collect();
    assert_eq!(declared, [Some(8), None, None, None]);

    let path = absolute("a.cpp").unwrap();
    let at = |line: Value| place(&json!({"source": {"path": &path}, "line": line, "column": 7}));
    let first = Place {
        path: path.clone(),
        row: 0,
    };
    assert_eq!(at(json!(1)), Ok(first));
    for line in [json!(0), json!(-1), json!("1"), Value::Null] {
        assert_eq!(at(line.clone()), Err(NoList), "{line}");
    }
    for source in [
        json!({"path": "a.cpp"}),
        json!({"path": &path, "sourceReference": 3}),
        Value::Null,
    ] {
        let body = json!({"source": source, "line": 1});
        assert_eq!(place(&body), Err(NoList), "{body}");
    }
}

#[test]
fn capabilities_are_taken_in_and_changed_by_name() {
    let mut able = Able::default();
    able.take(&json!({"supportsConfigurationDoneRequest": true, "supportsDelayedStackTraceLoading": "yes"}));
    assert_eq!(
        able,
        Able {
            configuration_done: true,
            stack_in_parts: false,
            looks: false,
            conditions: false,
            functions: false,
            throws: [false; 3],
            go_failures: false,
            python_uncaught: false,
            python_escapes: false,
        }
    );
    able.take(
        &json!({"supportsFunctionBreakpoints": true, "exceptionBreakpointFilters": [
            {"filter": "cpp_catch"}, {"filter": "swift_throw"}, {"filter": 5}, "objc_throw"
        ]}),
    );
    assert!(able.functions);
    assert_eq!(able.throws, [false, false, true]);
    able.take(&json!({"supportsFunctionBreakpoints": false, "exceptionBreakpointFilters": []}));
    able.take(&json!({"supportsRestartRequest": true}));
    assert!(able.configuration_done, "not named, so as before");
    able.take(&json!({"supportsConfigurationDoneRequest": false}));
    able.take(&Value::Null);
    assert_eq!(able, Able::default());
}

#[test]
fn each_breakpoint_asked_for_has_one_place_in_order() {
    let body = json!({"breakpoints": [
        {"id": 1, "line": 10, "verified": true, "column": 17},
        {"verified": false, "message": "no code\nhere"},
        "?",
        {"id": 9, "verified": true}
    ]});
    let found = placed(&body, 3).unwrap();
    assert_eq!(
        found[0],
        Placed {
            id: Some(1),
            verified: true,
            row: Some(9),
            words: None
        }
    );
    assert_eq!(
        found[1],
        Placed {
            words: Some("no code\\nhere".into()),
            ..Placed::default()
        }
    );
    assert_eq!(found[2], Placed::default(), "of no known kind");
    assert_eq!(found.len(), 3, "one too many is dropped");
    let short = placed(&body, 6).unwrap();
    assert_eq!(
        (short.len(), &short[5]),
        (6, &Placed::default()),
        "not told of, so not placed"
    );
    assert_eq!(placed(&json!({}), 1), Err(NoList));
}

#[test]
fn a_stack_has_files_only_where_the_adapter_names_one() {
    let file = absolute("prog.c").unwrap();
    let frame = |source: Value, line: Value| json!({"id": 524_288, "name": "main", "line": line, "source": source});
    let read = |source: Value, line: Value| {
        let mut all = frames(&json!({"stackFrames": [frame(source, line)]}))
            .unwrap()
            .frames;
        let frame = all.remove(0);
        (frame.path, frame.row)
    };
    assert_eq!(
        read(json!({"path": file}), json!(10)),
        (Some(file.clone()), Some(9))
    );
    assert_eq!(
        read(json!({"path": file}), json!(0)),
        (Some(file.clone()), None)
    );
    assert_eq!(
        read(json!({"path": file, "sourceReference": 0}), json!(1)),
        (Some(file.clone()), Some(0))
    );
    let none = (None, None);
    assert_eq!(
        read(json!({"path": file, "sourceReference": 1}), json!(1749)),
        none,
        "the adapter's text"
    );
    assert_eq!(
        read(json!({"path": "prog.c"}), json!(1)),
        none,
        "not absolute"
    );
    assert_eq!(read(Value::Null, json!(1)), none);
    let long = format!("{}{}", file.display(), "x".repeat(PATH_BYTES_MAX));
    assert_eq!(read(json!({"path": long}), json!(1)), none);
    assert_eq!(
        read(json!({"path": format!("{}\0", file.display())}), json!(1)),
        none
    );
    let body = json!({"stackFrames": [{"name": "no number"}, {"id": 1}], "totalFrames": 7});
    let some = frames(&body).unwrap();
    assert_eq!((some.frames.len(), some.total), (1, Some(7)));
}

#[test]
fn a_value_is_one_row_and_its_parts_are_asked_for_by_number() {
    let body = json!({"variables": [
        {"name": "p", "type": "point", "value": "point @ 0x16fdff500", "variablesReference": 4},
        {"name": "text", "value": "a\n\u{202e}b", "variablesReference": 0},
        {"name": 3}
    ]});
    let read = variables(&body).unwrap();
    assert!(!read.cut);
    let [point, text, odd] = &read.variables[..] else {
        panic!("three")
    };
    assert_eq!(
        (point.kind.as_deref(), point.holds),
        (Some("point"), Some(4))
    );
    assert_eq!((&text.value[..], text.holds), ("a\\n\\u{202e}b", None));
    assert_eq!((&odd.name[..], &odd.value[..], odd.holds), ("", "", None));
}

#[test]
fn scopes_say_whether_they_are_slow() {
    let body = json!({"scopes": [
        {"name": "Locals", "expensive": false, "variablesReference": 1},
        {"name": "Registers", "expensive": true, "variablesReference": -3}
    ]});
    let read = scopes(&body).unwrap();
    assert_eq!(
        read[0],
        Scope {
            name: "Locals".into(),
            holds: Some(1),
            slow: false
        }
    );
    assert_eq!(
        read[1],
        Scope {
            name: "Registers".into(),
            holds: None,
            slow: true
        }
    );
}

#[test]
fn every_list_and_every_text_has_an_end() {
    let long = "x".repeat(1 << 16);
    let many = |name: &str, max: usize| json!({name: vec![json!({"id": 1, "name": long, "value": long, "type": long}); max]});
    assert_eq!(
        threads(&many("threads", THREADS_MAX)).unwrap().len(),
        THREADS_MAX
    );
    let read = threads(&many("threads", THREADS_MAX + 1)).unwrap();
    assert_eq!(
        (read.len(), read[0].name.len()),
        (THREADS_MAX, NAME_BYTES_MAX)
    );
    let read = frames(&many("stackFrames", FRAMES_MAX + 1)).unwrap().frames;
    assert_eq!(
        (read.len(), read[0].name.len()),
        (FRAMES_MAX, NAME_BYTES_MAX)
    );
    let read = scopes(&many("scopes", SCOPES_MAX + 1)).unwrap();
    assert_eq!(
        (read.len(), read[0].name.len()),
        (SCOPES_MAX, NAME_BYTES_MAX)
    );
    let whole = variables(&many("variables", VARIABLES_MAX)).unwrap();
    assert_eq!((whole.variables.len(), whole.cut), (VARIABLES_MAX, false));
    let read = variables(&many("variables", VARIABLES_MAX + 1)).unwrap();
    assert_eq!((read.variables.len(), read.cut), (VARIABLES_MAX, true));
    let one = &read.variables[0];
    let sizes = (
        one.name.len(),
        one.kind.as_ref().unwrap().len(),
        one.value.len(),
    );
    assert_eq!(sizes, (NAME_BYTES_MAX, TYPE_BYTES_MAX, VALUE_BYTES_MAX));
}

#[test]
fn a_stop_says_why_and_whose() {
    let body = json!({"allThreadsStopped": true, "description": "breakpoint 1.1", "reason": "breakpoint", "threadId": 76_101_044, "hitBreakpointIds": [1, "x", 3]});
    let Event::Stopped(stop) = event("stopped", &body) else {
        panic!("a stop")
    };
    assert_eq!(stop.hit, [1, 3]);
    assert_eq!(
        (stop.why, stop.words.as_deref(), stop.thread),
        (Why::Breakpoint, Some("breakpoint 1.1"), Some(76_101_044))
    );
    for (reason, why) in [
        ("step", Why::Step),
        ("pause", Why::Pause),
        ("entry", Why::Entry),
        ("exception", Why::Exception),
        ("goto", Why::Other),
    ] {
        let Event::Stopped(stop) = event(
            "stopped",
            &json!({"reason": reason, "text": "t", "description": "d"}),
        ) else {
            panic!("a stop")
        };
        assert_eq!(
            (stop.why, stop.words.as_deref(), stop.thread),
            (why, Some("t"), None)
        );
        assert!(stop.hit.is_empty());
    }
    let many: Vec<_> = (0..1000).collect();
    let Event::Stopped(stop) = event("stopped", &json!({"hitBreakpointIds": many})) else {
        panic!("a stop")
    };
    assert_eq!(stop.hit.len(), HIT_MAX);
}

#[test]
fn other_events_are_read() {
    let is = |name: &str, body: Value, wanted: Event| assert_eq!(event(name, &body), wanted);
    is("initialized", Value::Null, Event::Initialized);
    is("terminated", json!({}), Event::Terminated);
    is(
        "exited",
        json!({"exitCode": 9}),
        Event::Exited { code: Some(9) },
    );
    is(
        "continued",
        json!({"threadId": 4, "allThreadsContinued": true}),
        Event::Continued { thread: None },
    );
    is(
        "continued",
        json!({"threadId": 4}),
        Event::Continued { thread: None },
    );
    is(
        "continued",
        json!({"threadId": 4, "allThreadsContinued": false}),
        Event::Continued { thread: Some(4) },
    );
    is(
        "process",
        json!({"systemProcessId": 50143}),
        Event::Process { pid: Some(50143) },
    );
    for pid in [
        json!(0),
        json!(1),
        json!(-5),
        json!(1_u64 << 31),
        json!("7"),
    ] {
        is(
            "process",
            json!({"systemProcessId": pid}),
            Event::Process { pid: None },
        );
    }
    is(
        "breakpoint",
        json!({"reason": "changed", "breakpoint": {"id": 1, "line": 3, "verified": false}}),
        Event::Breakpoint(Placed {
            id: Some(1),
            row: Some(2),
            ..Placed::default()
        }),
    );
    is(
        "capabilities",
        json!({"capabilities": {"a": true}}),
        Event::Capabilities(json!({"a": true})),
    );
    is("module", json!({}), Event::Other);
    for (category, kind) in [
        (json!("stdout"), OutputKind::Program),
        (json!("stderr"), OutputKind::ProgramErrors),
        (json!("console"), OutputKind::Adapter),
        (json!("telemetry"), OutputKind::Telemetry),
        (Value::Null, OutputKind::Adapter),
    ] {
        is(
            "output",
            json!({"category": category, "output": "a\n\u{1b}[1m"}),
            Event::Output {
                kind,
                text: "a\n\u{1b}[1m".into(),
            },
        );
    }
}

/// As debugpy 1.8.23 sent them for a test that fails, in the trial of 2027-01-01.
#[test]
fn debugpy_s_own_remarks_are_left_out() {
    let note =
        "       (note: full exception trace is shown but execution is paused at: test_fails)";
    let stop = |text: String| {
        let body = json!({"reason": "exception", "description": "assert 1 == 2", "text": text, "threadId": 1});
        match event("stopped", &body) {
            Event::Stopped(stopped) => (stopped.words.unwrap(), stopped.kind.unwrap()),
            other => panic!("{other:?}"),
        }
    };
    let alone = ("AssertionError".to_owned(), "assert 1 == 2".to_owned());
    assert_eq!(stop(format!("AssertionError{note}")), alone);
    assert_eq!(stop("AssertionError".into()), alone);
    // Nothing but the remark is no class: the text stands for it.
    assert_eq!(stop(note.into()).0, "assert 1 == 2");

    let name = |name: &str| {
        let body = json!({"stackFrames": [{"id": 1, "name": name}]});
        frames(&body).unwrap().frames.remove(0).name
    };
    assert_eq!(name("test_fails (Current frame)"), "test_fails");
    assert_eq!(name("test_fails"), "test_fails");
}

fn is_row(text: &str) -> bool {
    !text.chars().any(char::is_control)
}

proptest! {
    #[test]
    fn fuzz(body in any_json(), asked in 0usize..5, name in prop::sample::select(vec![
        "stopped", "continued", "exited", "output", "process", "breakpoint", "capabilities",
    ])) {
        if let Ok(placed) = placed(&body, asked) {
            prop_assert_eq!(placed.len(), asked);
        }
        if let Ok(threads) = threads(&body) {
            prop_assert!(threads.iter().all(|thread| is_row(&thread.name)));
        }
        if let Ok(all) = frames(&body) {
            for frame in &all.frames {
                prop_assert!(is_row(&frame.name));
                prop_assert!(frame.path.as_ref().is_none_or(|path| path.is_absolute()));
            }
        }
        if let Ok(scopes) = scopes(&body) {
            prop_assert!(scopes.iter().all(|scope| scope.holds.is_none_or(|of| of > 0)));
        }
        if let Ok(read) = variables(&body) {
            prop_assert!(read.variables.iter().all(|one| is_row(&one.name) && is_row(&one.value)));
        }
        if let Event::Process { pid: Some(pid) } = event(name, &body) {
            prop_assert!(i32::try_from(pid).is_ok_and(|pid| pid > 1));
        }
        Able::default().take(&body);
    }
}

#[test]
fn a_pause_and_a_ctrl_c_are_no_failures_though_lldb_calls_them_exceptions() {
    let why = |body: Value| match event("stopped", &body) {
        Event::Stopped(stopped) => stopped.why,
        other => panic!("{other:?}"),
    };
    let by = |signal: &str| json!({"reason": "exception", "description": signal, "threadId": 1});
    assert_eq!(why(by("signal SIGSTOP")), Why::Pause);
    assert_eq!(why(by("signal SIGINT")), Why::Interrupt);
    // A fault stays one, and so does a signal that is not known here.
    for fault in [
        "signal SIGSEGV",
        "signal SIGABRT",
        "signal SIGUSR1",
        "signal SIGINTX",
        "EXC_BAD_ACCESS (code=1, address=0x0)",
        "",
    ] {
        assert_eq!(why(by(fault)), Why::Exception, "{fault}");
    }
    // With a text it is the program's, as of an exception of Python's.
    let text = json!({"reason": "exception", "description": "signal SIGINT", "text": "E"});
    assert_eq!(why(text), Why::Exception);
}
