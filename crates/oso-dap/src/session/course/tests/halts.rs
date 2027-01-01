//! What a program stops at besides its breakpoints: what is asked for, and which stop is by one.
//!
//! Must not depend on: a process or a real adapter.

use super::*;
use crate::answer::{Throw, Why};
use crate::session::StopsAt;

fn panics(throws: &[Throw]) -> StopsAt {
    StopsAt {
        rust_panics: true,
        throws: throws.to_vec(),
        ..StopsAt::default()
    }
}

/// An adapter that takes both, about to be told what to stop at.
fn able() -> Value {
    json!({
        "supportsConfigurationDoneRequest": true, "supportsFunctionBreakpoints": true,
        "exceptionBreakpointFilters": [{"filter": "cpp_catch"}, {"filter": "cpp_throw"}, "?"]
    })
}

/// The arguments of the oldest request `command` that was not answered.
fn args<'a>(talk: &'a Talk, command: &str) -> &'a Value {
    let of = talk.sent.iter().find(|(_, sent, _)| sent == command);
    &of.unwrap_or_else(|| panic!("no {command} in {:?}", talk.waits_for()))
        .2
}

fn wants(talk: &mut Talk, wanted: StopsAt) {
    talk.course.stops_at(wanted, talk.now);
    talk.hear();
}

/// Up to a program that runs and stops at panics, by the breakpoint 9, and at exceptions of C++.
fn runs() -> Talk {
    let mut talk = Talk::new();
    wants(&mut talk, panics(&[Throw::Cpp]));
    talk.answer("initialize", able());
    talk.answer("launch", Value::Null);
    talk.event("initialized", Value::Null);
    let functions = args(&talk, "setFunctionBreakpoints");
    assert_eq!(functions, &json!({"breakpoints": [{"name": "rust_panic"}]}));
    let filters = args(&talk, "setExceptionBreakpoints");
    assert_eq!(filters, &json!({"filters": ["cpp_throw"]}));
    // The program does not run before both are placed.
    assert!(!talk.waits_for().contains(&"configurationDone"));
    talk.answer(
        "setFunctionBreakpoints",
        json!({"breakpoints": [{"id": 9, "verified": true}]}),
    );
    talk.refuse("setExceptionBreakpoints");
    assert!(matches!(&talk.news[..], [News::NoStop(why)] if why == "no"));
    talk.answer("configurationDone", Value::Null);
    talk.refuse("threads");
    talk
}

fn why(talk: &mut Talk, body: Value) -> Why {
    talk.event("stopped", body);
    let State::Standing(stand) = talk.course.state() else {
        panic!("{:?}", talk.course.state());
    };
    let why = stand.stopped.why;
    talk.event("continued", json!({"allThreadsContinued": true}));
    why
}

#[test]
fn a_panic_and_an_exception_are_told_from_a_breakpoint_and_a_crash() {
    let mut talk = runs();
    let hit = |ids: &[i64]| json!({"reason": "breakpoint", "hitBreakpointIds": ids});
    assert_eq!(why(&mut talk, hit(&[9])), Why::Panic);
    assert_eq!(why(&mut talk, hit(&[1])), Why::Breakpoint);
    assert_eq!(why(&mut talk, hit(&[1, 9])), Why::Breakpoint);
    assert_eq!(why(&mut talk, hit(&[])), Why::Breakpoint);
    // As LLDB says it: with no `text`.
    let fails = |words: &str| json!({"reason": "exception", "description": words});
    assert_eq!(why(&mut talk, fails("C++ Throw")), Why::Thrown);
    assert_eq!(why(&mut talk, fails("signal SIGSEGV")), Why::Exception);
}

#[test]
fn what_is_wanted_no_more_is_taken_back_and_the_same_is_not_asked_for_twice() {
    let mut talk = runs();
    wants(&mut talk, panics(&[Throw::Cpp]));
    assert_eq!(talk.waits_for(), [""; 0]);
    wants(&mut talk, StopsAt::default());
    assert_eq!(
        args(&talk, "setFunctionBreakpoints"),
        &json!({"breakpoints": []})
    );
    assert_eq!(
        args(&talk, "setExceptionBreakpoints"),
        &json!({"filters": []})
    );
    talk.answer("setFunctionBreakpoints", json!({"breakpoints": []}));
    let hit = json!({"reason": "breakpoint", "hitBreakpointIds": [9]});
    assert_eq!(why(&mut talk, hit), Why::Breakpoint);
}

#[test]
fn an_adapter_that_cannot_is_not_asked_and_one_that_is_to_do_nothing_is_not_either() {
    let mut talk = Talk::new();
    wants(&mut talk, panics(&[Throw::Swift]));
    talk.answer(
        "initialize",
        json!({"supportsConfigurationDoneRequest": true}),
    );
    talk.answer("launch", Value::Null);
    talk.event("initialized", Value::Null);
    assert_eq!(talk.waits_for(), ["configurationDone", "threads"]);
    let said = |news: &News| matches!(news, News::NoStop(_));
    assert_eq!(talk.news.iter().filter(|news| said(news)).count(), 2);

    let mut talk = Talk::new();
    talk.answer("initialize", able());
    talk.event("initialized", Value::Null);
    assert_eq!(talk.waits_for(), ["launch", "configurationDone", "threads"]);
}

/// Delve stops at a failure by itself, so it is told what is wanted at each start, and nothing if nothing is.
#[test]
fn a_go_program_stops_where_it_fails_only_if_that_is_wanted() {
    let offered = json!({"exceptionBreakpointFilters": [
        {"filter": "unrecovered-panic", "default": true},
        {"filter": "runtime-fatal-throw", "default": true}
    ]});
    let wanted = |go_failures| StopsAt {
        go_failures,
        ..StopsAt::default()
    };
    for (go, filters) in [
        (true, json!(["unrecovered-panic", "runtime-fatal-throw"])),
        (false, json!([])),
    ] {
        let mut talk = Talk::new();
        wants(&mut talk, wanted(go));
        talk.answer("initialize", offered.clone());
        talk.answer("launch", Value::Null);
        talk.event("initialized", Value::Null);
        assert_eq!(
            args(&talk, "setExceptionBreakpoints"),
            &json!({"filters": filters})
        );
        talk.answer("setExceptionBreakpoints", Value::Null);
        let fails = |kind: &str| json!({"reason": "exception", "description": kind, "text": "why"});
        assert_eq!(why(&mut talk, fails("panic")), Why::Panic);
        assert_eq!(why(&mut talk, fails("fatal error")), Why::Fatal);
        assert_eq!(why(&mut talk, fails("runtime error")), Why::Exception);
        wants(&mut talk, wanted(!go));
        let turned = args(&talk, "setExceptionBreakpoints");
        assert_eq!(turned["filters"].as_array().unwrap().is_empty(), go);
    }
    // One that offers none is not asked, and the person hears it.
    let mut talk = Talk::new();
    wants(&mut talk, wanted(true));
    talk.answer("initialize", able());
    talk.answer("launch", Value::Null);
    talk.event("initialized", Value::Null);
    assert!(!talk.waits_for().contains(&"setExceptionBreakpoints"));
    assert!(
        matches!(&talk.news[..], [News::NoStop(_)]),
        "{:?}",
        talk.news
    );
}

#[test]
fn a_python_program_stops_at_an_exception_that_nothing_catches_only_if_that_is_wanted() {
    let offered = json!({"exceptionBreakpointFilters": [
        {"filter": "raised"}, {"filter": "uncaught", "default": true}, {"filter": "userUnhandled"}
    ]});
    let wanted = |python_uncaught| StopsAt {
        python_uncaught,
        ..StopsAt::default()
    };
    let mut talk = Talk::new();
    wants(&mut talk, wanted(true));
    talk.answer("initialize", offered);
    talk.answer("launch", Value::Null);
    talk.event("initialized", Value::Null);
    let filters = |talk: &Talk| args(talk, "setExceptionBreakpoints")["filters"].clone();
    assert_eq!(filters(&talk), json!(["uncaught"]));
    talk.answer("setExceptionBreakpoints", Value::Null);
    let fails = json!({"reason": "exception", "description": "'tea'", "text": "KeyError"});
    assert_eq!(why(&mut talk, fails), Why::Uncaught);
    wants(&mut talk, wanted(false));
    assert_eq!(filters(&talk), json!([]));
    // One that offers no such filter is not asked, and the person hears it.
    let mut talk = Talk::new();
    wants(&mut talk, wanted(true));
    talk.answer("initialize", able());
    talk.answer("launch", Value::Null);
    talk.event("initialized", Value::Null);
    assert!(!talk.waits_for().contains(&"setExceptionBreakpoints"));
    assert!(matches!(&talk.news[..], [News::NoStop(_)]));
}
