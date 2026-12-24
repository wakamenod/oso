//! Tests of when a list of code actions opens, with one server and with two (ADR 0347, step 6).
//! Told the time, so with no clock.
//!
//! Must not depend on: the window system or the servers' threads.

use super::*;

fn asked(name: &str, serial: u64) -> Asked {
    Asked {
        server: ("/p".into(), name.to_owned()),
        serial,
    }
}

fn gathering(of: &[(&str, u64)]) -> Gathering {
    let editor = oso_core::editor::Editor::default();
    Gathering {
        buffer: editor.window().buffer(),
        asker: Asker::of_the_person(editor.window().id()),
        of: (of.iter())
            .map(|(name, serial)| (asked(name, *serial), Gave::Waits))
            .collect(),
        due: None,
    }
}

fn some() -> Gave {
    Gave::Actions(vec![CodeAction {
        title: "Fix".to_owned(),
        kind: None,
        preferred: false,
        disabled: None,
        edit: None,
        command: None,
        recipe: None,
        resolves: false,
    }])
}

fn failed(name: &str) -> Gave {
    Gave::Failed(format!("{name} did not answer"))
}

#[test]
fn one_server_s_list_opens_with_its_answer() {
    let now = Instant::now();
    let mut one = gathering(&[("types", 1)]);
    assert!(!one.ready(now + SECOND_WAIT * 60), "it waits for the first");
    one.give(&asked("types", 1), some(), now).unwrap();
    assert!(one.ready(now));
}

#[test]
fn two_servers_list_opens_once_both_answered_or_a_second_after_the_first_with_some() {
    let now = Instant::now();
    let mut both = gathering(&[("types", 1), ("lint", 2)]);
    both.give(&asked("lint", 2), some(), now).unwrap();
    assert!(!both.ready(now + SECOND_WAIT / 2));
    assert!(both.ready(now + SECOND_WAIT), "the time is up");
    let waited: Vec<_> = both.waited_for().map(|(_, name)| name.as_str()).collect();
    assert_eq!(waited, ["types"], "`C-g` tells it alone");
    both.give(&asked("types", 1), some(), now + SECOND_WAIT / 2)
        .unwrap();
    assert!(both.ready(now + SECOND_WAIT / 2), "both answered");

    // An answer of none, or a failure, starts no time: there is nothing to list yet.
    for gave in [Gave::Actions(Vec::new()), failed("types")] {
        let mut first = gathering(&[("types", 1), ("lint", 2)]);
        first.give(&asked("types", 1), gave, now).unwrap();
        assert_eq!(first.due, None);
        assert!(!first.ready(now + SECOND_WAIT * 60));
        first.give(&asked("lint", 2), some(), now).unwrap();
        assert!(first.ready(now));
    }
}

#[test]
fn an_answer_to_another_ask_or_a_second_one_is_given_back() {
    let now = Instant::now();
    let mut one = gathering(&[("types", 7)]);
    assert!(one.give(&asked("types", 6), some(), now).is_err());
    assert!(one.give(&asked("lint", 7), some(), now).is_err());
    assert_eq!(one.due, None);
    one.give(&asked("types", 7), some(), now).unwrap();
    assert!(one.give(&asked("types", 7), some(), now).is_err());
}

#[test]
fn with_no_action_it_says_who_has_none_and_a_failure_only_when_no_one_answered() {
    let now = Instant::now();
    let said = |types: Gave, lint: Gave| {
        let mut both = gathering(&[("types", 1), ("lint", 2)]);
        both.give(&asked("types", 1), types, now).unwrap();
        both.give(&asked("lint", 2), lint, now).unwrap();
        assert!(both.ready(now));
        both.none()
    };
    let none = || Gave::Actions(Vec::new());
    assert_eq!(said(none(), none()), "types, lint: no code actions here");
    assert_eq!(said(failed("types"), none()), "lint: no code actions here");
    assert_eq!(
        said(failed("types"), failed("lint")),
        "types did not answer"
    );
}
