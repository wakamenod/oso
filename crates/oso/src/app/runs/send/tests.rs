//! Tests of what goes of a run that is handed over (ADR 0361, step 12): rules over its texts.
//!
//! Must not depend on: a session or a process.

use oso_core::rope::Rope;

use super::{first_lines, without};

fn cut(text: &str, head: &str, line: &str) -> String {
    without(&Rope::from(text), head, line).to_string()
}

#[test]
fn oso_s_own_lines_around_what_a_run_wrote_do_not_go() {
    let end = "\nProcess finished\n";
    assert_eq!(
        cut("$ x\na\nb\n\nProcess finished\n", "$ x\n", end),
        "a\nb\n"
    );
    assert_eq!(cut("$ x\na\n", "$ y\n", end), "$ x\na\n");
    // The output lost its start, and the command stands in the middle.
    assert_eq!(cut("a\n$ x\nb\n", "$ x\n", end), "a\n$ x\nb\n");
    assert_eq!(cut("$ x\n", "$ x\n", end), "");
    assert_eq!(cut("", "$ x\n", end), "");
    assert_eq!(cut("x\n✓ 1 passed\nkeys\n", "x\n", "keys"), "✓ 1 passed\n");
    assert_eq!(cut("x\n✓ 1 passed\n", "x\n", "keys"), "✓ 1 passed\n");
    assert_eq!(cut("a\n", "", ""), "a\n");
}

#[test]
fn a_row_gets_the_first_lines_and_knows_of_more() {
    let text: String = (0..20).map(|n| format!("{n}\n")).collect();
    let lines: Vec<String> = first_lines(&Rope::from(text.as_str())).collect();
    assert_eq!((lines.len(), lines[0].as_str()), (13, "0"));
    assert_eq!(
        first_lines(&Rope::from("a\nb")).collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(first_lines(&Rope::from("")).count(), 0);
    // One endless line is not copied whole.
    let long = "あ".repeat(100_000);
    let line = first_lines(&Rope::from(long.as_str())).next().unwrap();
    assert!(line.len() <= 4096 && line.starts_with('あ'));
}
