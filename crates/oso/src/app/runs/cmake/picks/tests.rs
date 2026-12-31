//! Tests of the build that a person took (ADR 0361, step 9).
//!
//! Must not depend on: files or processes.

use std::path::Path;

use super::super::super::program::Program;
use super::super::super::results::TestTool;
use super::super::super::test_command::TestCommand;
use super::super::{tests_in, words};
use super::{Picks, Row};
use crate::carry::runs::CarriedBuild;

const ROOT: &str = "/w";

fn row(below: &str, build: &str) -> Row {
    let command = TestCommand {
        program: Program::Named("cmake"),
        words: words(build),
        directory: Path::new(ROOT).join(below),
    };
    let row = Row::of_tests(Path::new(ROOT), command, TestTool::Ctest).unwrap();
    row.followed_by(tests_in(build))
}

fn holds(picks: &Picks, rows: &[Row]) -> bool {
    picks.hold(Path::new(ROOT), rows)
}

#[test]
fn a_command_runs_unasked_only_for_the_build_that_was_taken() {
    let mut picks = Picks::default();
    let (debug, release) = (row("", "debug"), row("", "release"));
    let both = [debug.clone(), release.clone()];
    assert!(!holds(&picks, &both));
    assert!(!holds(&picks, &both[..1]));
    picks.take(Path::new(ROOT), &debug, true);
    assert!(holds(&picks, &both));
    // It is gone, and what is left was not taken.
    assert!(!holds(&picks, &both[1..]));
    // Another project under the same root, or the same path under another.
    assert!(!holds(&picks, &[row("a", "debug")]));
    assert!(!picks.hold(Path::new("/other"), &both));
    assert_eq!(picks.of_root(Path::new(ROOT))[""], "debug");
    assert!(picks.of_root(Path::new("/other")).is_empty());
}

#[test]
fn the_only_build_is_asked_about_once_another_is_set_up() {
    let mut picks = Picks::default();
    let (debug, release) = (row("", "debug"), row("", "release"));
    picks.take(Path::new(ROOT), &debug, false);
    assert!(holds(&picks, std::slice::from_ref(&debug)));
    assert!(!holds(&picks, &[debug, release]));
}

#[test]
fn a_command_of_another_tool_is_not_held_up() {
    let command = TestCommand {
        program: Program::Named("cargo"),
        words: vec!["test".to_owned()],
        directory: ROOT.into(),
    };
    let cargo = Row::of_tests(Path::new(ROOT), command, TestTool::Cargo).unwrap();
    let mut picks = Picks::default();
    picks.take(Path::new(ROOT), &cargo, false);
    assert_eq!(picks, Picks::default());
    assert!(holds(&picks, &[cargo]));
    assert!(!holds(&picks, &[]));
}

#[test]
fn what_was_taken_is_handed_over_but_nothing_that_oso_would_not_have_taken() {
    let root = Path::new(ROOT);
    let mut picks = Picks::default();
    picks.take(root, &row("", "out/build/debug"), true);
    picks.take(root, &row("a", "build"), false);
    let mut after = Picks::default();
    after.carried(root, picks.to_carry(root));
    assert_eq!(after, picks);
    let mut none = Picks::default();
    for (below, build) in [
        ("..", "build"),
        ("/etc", "build"),
        ("", "-DX=1"),
        ("", "../other"),
        ("", "/other"),
        ("", ""),
    ] {
        let of = CarriedBuild {
            below: below.to_owned(),
            build: build.to_owned(),
            among: true,
        };
        none.carried(root, vec![of]);
        assert_eq!(none, Picks::default(), "{below} {build}");
    }
}
