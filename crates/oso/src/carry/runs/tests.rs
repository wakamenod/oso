//! Tests of a project's runs in a restart's state (ADR 0361, step 8c).
//!
//! Must not depend on: the app or files; a state is a plain value.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::super::tests::absolute;
use super::{
    CarriedAgreed, CarriedBuild, CarriedCommand, CarriedKind, CarriedRow, CarriedRuns, MAX_BYTES,
    MAX_COMMANDS, MAX_ROOTS, add, parse,
};

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn typed(text: &str) -> CarriedCommand {
    CarriedCommand {
        text: text.to_owned(),
        kind: CarriedKind::Typed,
    }
}

/// A row with every field.
fn row() -> CarriedCommand {
    let row = CarriedRow {
        file: "Cargo.toml".to_owned(),
        program: strings(&["named", "cargo"]),
        words: strings(&["test", "--lib"]),
        below: "crates/a".to_owned(),
        tests: Some(strings(&["cargo"])),
        one: Some("adds".to_owned()),
        own: Some(vec![strings(&["cargo"]), strings(&["=test"])]),
        builds: Some("VARIABLE".to_owned()),
        then: Some("ctest".to_owned()),
        tests_in: Some("out".to_owned()),
    };
    CarriedCommand {
        text: "cargo test --lib".to_owned(),
        kind: CarriedKind::Row(Box::new(row)),
    }
}

fn runs(root: &str) -> CarriedRuns {
    CarriedRuns {
        root: PathBuf::from(absolute(root)),
        directory: Some(PathBuf::from(absolute(root)).join("a")),
        commands: vec![typed("make \"$X\" 'é'"), row()],
        test: Some(row()),
        agreed: vec![
            CarriedAgreed {
                program: strings(&["named", "cargo"]),
                own: None,
            },
            CarriedAgreed {
                program: strings(&["own", "x"]),
                own: Some(vec![strings(&["x"])]),
            },
        ],
        builds: vec![CarriedBuild {
            below: "a".to_owned(),
            build: "out/build/debug".to_owned(),
            among: true,
        }],
    }
}

fn read(state: &Value) -> Vec<CarriedRuns> {
    parse(state.as_object().unwrap())
}

fn written(runs: &[CarriedRuns]) -> Value {
    let mut state = json!({});
    add(&mut state, runs);
    state
}

#[test]
fn the_runs_come_back_as_they_went() {
    let mut second = runs("/w/other");
    second.directory = None;
    second.test = None;
    let both = [runs("/w/shop"), second];
    assert!(read(&written(&both)) == both);
    assert_eq!(written(&[]), json!({}));
    assert!(read(&json!({})).is_empty());
}

#[test]
fn a_row_that_does_not_read_whole_is_never_text_for_a_shell() {
    let unread = |change: &dyn Fn(&mut Value)| {
        let mut state = written(&[runs("/w/shop")]);
        change(&mut state["runs"][0]["commands"][1]);
        let read = read(&state);
        assert!(read[0].commands[0] == typed("make \"$X\" 'é'"));
        assert!(read[0].commands[1].kind == CarriedKind::Unread, "{state}");
    };
    unread(&|command| command["row"] = Value::Null);
    unread(&|command| command["row"] = json!("cargo test"));
    unread(&|command| command["text"] = json!(7));
    unread(&|command| command["place"] = json!("elsewhere"));
    // A key of a later build may say how it runs.
    unread(&|command| command["row"]["sandbox"] = json!(true));
    for key in ["file", "program", "words", "below"] {
        unread(&|command| {
            command["row"].as_object_mut().unwrap().remove(key);
        });
    }
    for key in ["tests", "one", "own", "builds", "then", "tests_in"] {
        unread(&|command| command["row"][key] = json!(7));
    }
    unread(&|command| command["row"]["words"][1] = json!(7));
}

#[test]
fn what_is_no_project_is_left_out() {
    let mut state = written(&[runs("/w/shop")]);
    let good = state["runs"][0].clone();
    let mut relative = good.clone();
    relative["root"] = json!("shop");
    state["runs"] = json!([7, {}, relative, good]);
    assert!(read(&state) == [runs("/w/shop")]);
    for not in [json!({ "runs": 7 }), json!({ "runs": { "a": 1 } })] {
        assert!(read(&not).is_empty());
    }
}

#[test]
fn no_more_are_carried_than_the_most_and_the_oldest_are_left_out() {
    let mut many: Vec<CarriedRuns> = (0..MAX_ROOTS + 3)
        .map(|n| runs(&format!("/w/{n}")))
        .collect();
    many[0].commands = (0..MAX_COMMANDS + 3)
        .map(|n| typed(&n.to_string()))
        .collect();
    let back = read(&written(&many));
    assert_eq!(back.len(), MAX_ROOTS);
    assert_eq!(back[0].commands.len(), MAX_COMMANDS);

    // Long ones: as many as there is room for, and they never fill a state that holds much.
    for one in &mut many {
        one.commands = vec![typed(&"x".repeat(MAX_BYTES / 8))];
    }
    let back = read(&written(&many));
    assert_eq!(back.len(), 7);
    assert_eq!(back[0].root, many[0].root);
    let mut full = json!({ "text": "x".repeat(super::super::MAX_STATE - super::ROOM) });
    add(&mut full, &many);
    assert_eq!(full.get("runs"), None);
}

#[test]
fn the_log_never_has_a_command() {
    let said = format!("{:?}", runs("/w/shop"));
    assert!(!said.contains("make") && !said.contains("cargo"), "{said}");
}
