//! Tests of what a restart hands over of runs (ADR 0361, step 8c).
//!
//! Must not depend on: a window, files or processes.

use std::path::{Path, PathBuf};

use oso_core::editor::CommandsRun;

use super::super::Runs;
use super::super::offered::Row;
use super::super::program::Program;
use super::super::results::TestTool;
use super::super::test_command::TestCommand;
use crate::carry::runs::CarriedKind;

const ROOT: &str = "/w/shop";

fn row(program: &'static str) -> Row {
    let command = TestCommand {
        program: Program::Named(program),
        words: vec!["test".to_owned()],
        directory: ROOT.into(),
    };
    Row::of_tests(Path::new(ROOT), command, TestTool::Cargo).unwrap()
}

fn commands(texts: &[&str]) -> Vec<CommandsRun> {
    vec![CommandsRun {
        root: ROOT.into(),
        directory: Some(ROOT.into()),
        commands: texts.iter().map(|text| (*text).to_owned()).collect(),
    }]
}

/// Runs in which `rows` ran for tests, with the person's own `make`.
fn ran(rows: &[Row]) -> Runs {
    let mut runs = Runs::default();
    let kept: Vec<String> = rows.iter().map(|row| row.text.clone()).collect();
    for row in rows {
        runs.testing.ran(Path::new(ROOT), row);
        runs.ran.note(Path::new(ROOT), &row.text, Some(row), &kept);
    }
    runs
}

#[test]
fn a_command_comes_back_as_what_it_was() {
    let cargo = row("cargo");
    let old = ran(std::slice::from_ref(&cargo));
    let was = commands(&[&cargo.text, "make"]);
    let mut new = Runs::default();
    assert_eq!(new.carried(old.to_carry(was.clone())), was);
    // The row is one still, and no text for a shell; what the person typed is no row.
    assert_eq!(new.ran.of(Path::new(ROOT), &cargo.text), Some(&cargo));
    assert_eq!(new.ran.of(Path::new(ROOT), "make"), None);
    assert_eq!(new.testing.last.get(Path::new(ROOT)), Some(&cargo));
    assert_eq!(new.testing.agreed, old.testing.agreed);
    assert_eq!(new.testing.agreed.len(), 1);
}

#[test]
fn a_row_that_does_not_go_or_come_takes_its_command_with_it() {
    let cargo = row("cargo");
    let mut other = cargo.clone();
    other.text = "sh test".to_owned();
    other.program = Program::Named("sh");
    let was = commands(&[&other.text, &cargo.text, "make"]);
    let left = |runs: Vec<CommandsRun>| {
        assert_eq!(runs[0].commands, [cargo.text.as_str(), "make"]);
        // Another command is not the last one in its place.
        assert_eq!(runs[0].directory, None);
    };
    let old = ran(&[cargo.clone(), other.clone()]);
    let handed = old.to_carry(was);
    left(Runs::default().carried(handed));

    let mut handed =
        ran(std::slice::from_ref(&cargo)).to_carry(commands(&["x", &cargo.text, "make"]));
    handed[0].commands[0].kind = CarriedKind::Unread;
    left(Runs::default().carried(handed));
}

#[test]
fn what_was_seen_goes_where_no_command_is_kept() {
    let cargo = row("cargo");
    let old = ran(std::slice::from_ref(&cargo));
    let mut new = Runs::default();
    let commands = new.carried(old.to_carry(Vec::new()));
    assert_eq!(commands.len(), 1);
    assert!(commands[0].commands.is_empty());
    assert_eq!(new.testing.agreed, old.testing.agreed);
    assert_eq!(new.testing.last.get(&PathBuf::from(ROOT)), Some(&cargo));
}
