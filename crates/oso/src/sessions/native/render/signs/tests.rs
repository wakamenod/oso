//! Tests of what a session's rows draw as pictures (ADR 0355), and of what they never do.
//!
//! Must not depend on: a picture's shape or colour.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::super::{Face, Icon, Rendered, render, render_with};
use super::Sign;
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::native::rows::Rows;

fn rows(lines: &[serde_json::Value]) -> Rows {
    let mut rows = Rows::new(PathBuf::from("/w"));
    for line in lines {
        let _ = rows.apply(parse(line.to_string().as_bytes()));
    }
    rows
}

fn call(id: &str, name: &str, input: &serde_json::Value) -> serde_json::Value {
    json!({"type": "assistant", "message": {"id": id, "content": [
        {"type": "tool_use", "id": id, "name": name, "input": input},
    ]}})
}

fn ended(id: &str, error: bool) -> serde_json::Value {
    json!({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": id, "content": "ok", "is_error": error},
    ]}})
}

/// Every row of `rows` drawn with pictures.
fn drawn(rows: &Rows) -> Vec<Rendered> {
    (rows.rows().iter())
        .map(|row| render_with(row, Path::new("/w"), (100, true)))
        .collect()
}

/// Each sign of `row` with the text from it on.
fn signs(row: &Rendered) -> Vec<(&str, &Sign)> {
    (row.signs.as_ref().unwrap().iter())
        .map(|(at, sign)| (row.text[*at..].trim_end(), sign))
        .collect()
}

#[test]
fn a_call_on_one_file_has_its_tools_icon_and_the_files_over_blanks() {
    let rows = rows(&[
        call("a", "Read", &json!({"file_path": "/w/src/tide.rs"})),
        ended("a", false),
    ]);
    let drawn = drawn(&rows);
    let row = drawn.last().unwrap();
    assert_eq!(
        signs(row),
        [
            (
                "   Read     1 line        src/tide.rs",
                &Sign::Tool(Icon::Read)
            ),
            ("   src/tide.rs", &Sign::File("/w/src/tide.rs".to_owned())),
        ]
    );
    // As text it has its character, and no room before the path.
    let text = render(rows.rows().last().unwrap(), Path::new("/w"), 100);
    assert!(
        text.text.contains("≡ Read     1 line     src/tide.rs"),
        "{}",
        text.text
    );
    assert_eq!(text.signs, None);
}

#[test]
fn a_call_that_runs_or_failed_has_its_marks_place_and_one_done_has_none() {
    let bash = json!({"command": "cat tide.rs"});
    let mut lines = vec![call("a", "Bash", &bash)];
    let state = |lines: &[serde_json::Value]| {
        let drawn = drawn(&rows(lines));
        let row = drawn.last().unwrap();
        let found = signs(row).into_iter();
        let state = found.filter_map(|(text, sign)| match sign {
            Sign::State { runs } => Some((text.chars().next().unwrap(), *runs)),
            _ => None,
        });
        state.collect::<Vec<_>>()
    };
    assert_eq!(state(&lines), [('…', true)]);
    lines.push(ended("a", true));
    assert_eq!(state(&lines), [('✗', false)]);
    lines[1] = ended("a", false);
    assert_eq!(state(&lines), []);
}

/// A row of several calls runs while one of them does that the person is not asked about.
#[test]
fn a_call_that_waits_for_the_person_does_not_run() {
    let read = |id: &str| call(id, "Read", &json!({"file_path": format!("/w/{id}.rs")}));
    let mut rows = rows(&[read("a"), read("b")]);
    let running = |rows: &crate::sessions::native::rows::Rows| {
        let drawn = drawn(rows);
        let signs = signs(drawn.last().unwrap());
        let mut marks = signs.into_iter().filter_map(|(_, sign)| match sign {
            Sign::State { runs } => Some(*runs),
            _ => None,
        });
        (marks.next().unwrap(), marks.next())
    };
    assert_eq!(running(&rows), (true, None));
    let _ = rows.waits("a", true);
    assert_eq!(running(&rows), (true, None), "the other one runs");
    let _ = rows.waits("b", true);
    assert_eq!(running(&rows), (false, None));
}

#[test]
fn only_a_call_on_one_file_has_a_files_icon() {
    let several = |name: &str| {
        let calls = ["/w/a.rs", "/w/b.toml"].iter().enumerate();
        let calls = calls.flat_map(|(at, path)| {
            let id = format!("t{at}");
            [
                call(&id, name, &json!({"file_path": path})),
                ended(&id, false),
            ]
        });
        calls.collect::<Vec<_>>()
    };
    for lines in [
        several("Read"),
        vec![call(
            "a",
            "Grep",
            &json!({"pattern": "tide", "path": "/w/a.rs"}),
        )],
        vec![call("a", "Bash", &json!({"command": "/w/a.rs"}))],
        vec![call("a", "mcp__x__y", &json!({"file_path": "/w/a.rs"}))],
        vec![call("a", "Read", &json!({}))],
    ] {
        let drawn = drawn(&rows(&lines));
        let row = drawn.last().unwrap();
        let files = signs(row)
            .iter()
            .filter(|(_, sign)| matches!(sign, Sign::File(_)))
            .count();
        assert_eq!(files, 0, "{}", row.text);
    }
}

/// The name of a thought stands where a tool's does, with pictures and without.
#[test]
fn a_thought_is_in_line_with_the_tools() {
    let rows = rows(&[
        json!({"type": "assistant", "message": {"id": "m", "content": [
            {"type": "thinking", "thinking": "High water first."},
            {"type": "tool_use", "id": "a", "name": "Bash", "input": {"command": "ls"}},
        ]}}),
    ]);
    for pictures in [false, true] {
        let column = |name: &str| {
            let mut lines = rows.rows().iter().filter_map(|row| {
                let text = render_with(row, Path::new("/w"), (100, pictures)).text;
                (text.lines()).find_map(|line| line.find(name).map(|at| line[..at].chars().count()))
            });
            lines.next().unwrap()
        };
        assert_eq!(column("Thinking"), column("Bash"));
        assert_eq!(column("Bash"), if pictures { 5 } else { 4 });
    }
}

/// What tells a tool's row from a reply without a tint behind its icon (ADR 0354): a reply that
/// spells one has no icon, stands two columns in, where no mark of oso's is, and is in none of the
/// row's classes.
#[test]
fn a_reply_that_imitates_a_tools_row_has_no_icon_and_none_of_its_classes() {
    let real = rows(&[
        call("a", "Read", &json!({"file_path": "/w/src/tide.rs"})),
        ended("a", false),
    ]);
    let real = drawn(&real);
    let real = real.last().unwrap();
    let private = "▸ \u{E005}  Read     1 line     \u{E017}  src/tide.rs";
    let text = real.text.trim().to_owned();
    for said in [
        text.clone(),
        format!("```\n{text}\n```"),
        "▸ ≡ Read     1 line     src/tide.rs".to_owned(),
        "✗ $ Bash     error      cargo test".to_owned(),
        "… $ Bash                cargo test".to_owned(),
        private.to_owned(),
    ] {
        let reply = rows(&[
            json!({"type": "assistant", "message": {"id": "m", "content": [
                {"type": "text", "text": said},
            ]}}),
        ]);
        for row in drawn(&reply) {
            assert!(row.signs.unwrap_or_default().is_empty(), "{said}");
            for line in row.text.lines() {
                assert!(line.is_empty() || line.starts_with("  "), "{line:?}");
            }
            for (_, face) in &row.faces {
                assert!(
                    !matches!(
                        face,
                        Face::Icon(_) | Face::Tool | Face::Faint | Face::Running
                    ),
                    "{said}: {face:?}"
                );
            }
        }
    }
}
