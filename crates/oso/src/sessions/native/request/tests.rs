//! A call's block (ADR 0182): its text under the title, its change, its bounds and its title.
//!
//! Must not depend on: the app; the tests give what the call says.

use oso_core::minibuffer::cells_of;
use serde_json::json;

use super::body::{BASE, MAX_LINES, NO_BREAK, SPACE};
use super::*;
use crate::sessions::driver::event::ask::{Leads, Shown, Target, Where};
use crate::sessions::native::render::Face;

/// A deadline no test reaches.
pub(super) fn later() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

pub(super) fn block(tool: &str, input: &Value) -> Block {
    Block::call(tool, Some(input), later())
}

/// The block of a change of `old` into `new`.
fn edit(old: &str, new: &str) -> Block {
    let input = json!({"file_path": "/work/src/a.rs", "old_string": old, "new_string": new});
    block("Edit", &input)
}

/// Its body's lines, without the file's.
fn changed(block: &Block) -> Vec<&str> {
    block.body().text.lines().skip(1).collect()
}

/// The words of `block`'s title at 100 columns.
fn title(block: &Block) -> String {
    let title = block.title((1, 1), 100).text;
    title.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The face of the text `part` of `body`'s, where it is first.
fn face_of(body: &Rendered, part: &str) -> Option<Face> {
    let at = body.text.find(part).unwrap();
    (body.faces.iter())
        .find(|(range, _)| range.contains(&at))
        .map(|(_, face)| *face)
}

#[test]
fn a_command_is_whole_with_why_and_every_other_field() {
    let block = block(
        "Bash",
        &json!({
            "command": "cargo test \\\n  -p auth\n",
            "description": "Run the tests\nof auth",
            "timeout": 600_000,
            "env": {"A": ["b"]},
            "note": "one\ntwo",
            "empty": "",
        }),
    );
    let expected = "$ cargo test \\\n    -p auth\n\nWhy\n  Run the tests\n  of auth\nIts other fields\n  \
                    empty \"\"\n  env\n    {\n      \"A\": [\n        \"b\"\n      ]\n    }\n  note\n    \
                    one\n    two\n  timeout 600000";
    assert_eq!(block.body().text, expected);
    assert_eq!(block.hidden(), Hidden::Nothing);
    assert_eq!(title(&block), "⚠ Bash asks to run");
    let body = block.body();
    assert_eq!(face_of(body, "$ "), Some(Face::RequestBody));
    assert_eq!(face_of(body, "cargo"), None);
    assert_eq!(face_of(body, "Run"), Some(Face::Dim));
    assert_eq!(face_of(body, "timeout"), None);
    // An empty line is on the tint too, as each is.
    assert_eq!(face_of(body, "\n\n"), Some(Face::RequestBody));
}

#[test]
fn a_change_is_a_diff_of_all_of_it() {
    let block = edit("a\nb\nc\nd", "a\nB\nc\nd\ne");
    let expected = ["  a", "- b", "+ B", "  c", "  d", "+ e"];
    assert_eq!(changed(&block), expected);
    assert_eq!(block.body().text.lines().next(), Some("  /work/src/a.rs"));
    assert_eq!(
        title(&block),
        "⚠ Edit asks to change a file adds 2 lines, removes 1"
    );
    let body = block.body();
    assert_eq!(face_of(body, "+ B"), Some(Face::Added));
    assert_eq!(face_of(body, "- b"), Some(Face::Removed));
    assert_eq!(face_of(body, "a\n- "), Some(Face::Dim));
    // Past its deadline, all of the old text, then all of the new.
    let input = json!({"file_path": "a", "old_string": "a\nb\n", "new_string": "a\nc\n"});
    let late = Block::call("Edit", Some(&input), Instant::now());
    assert_eq!(changed(&late), ["- a", "- b", "+ a", "+ c"]);
    assert_eq!(
        title(&late),
        "⚠ Edit asks to change a file adds 2 lines, removes 2"
    );
    // Nothing changed.
    let same = edit("a\n", "a\n");
    assert_eq!(changed(&same), ["  a"]);
    assert_eq!(
        title(&same),
        "⚠ Edit asks to change a file adds 0 lines, removes 0"
    );
}

#[test]
fn a_change_of_white_space_or_of_a_line_break_alone_shows() {
    assert_eq!(changed(&edit("a b\n", "a  b\n")), ["- a b", "+ a  b"]);
    assert_eq!(changed(&edit("\ta\n", "  a\n")), ["- \ta", "+   a"]);
    assert_eq!(changed(&edit("a \n", "a\n")), ["- a ", SPACE, "+ a"]);
    // The space keeps the return from being read as a part of the line break.
    let returned = edit("a\r\nb\n", "a\nb\n").body().text.clone();
    assert_eq!(returned, "  /work/src/a.rs\n- a\r \n+ a\n  b");
    assert_eq!(
        changed(&edit("a\nb", "a\nb\n")),
        ["  a", "- b", NO_BREAK, "+ b"]
    );
    assert_eq!(
        changed(&edit("a\nb\n", "a\nb")),
        ["  a", "- b", "+ b", NO_BREAK]
    );
    // Pieces of lines both, as most changes are.
    assert_eq!(changed(&edit("b", "c")), ["- b", "+ c"]);
    assert_eq!(changed(&edit("b", "")), ["- b", NO_BREAK]);
    assert_eq!(changed(&edit("b\n", "")), ["- b"]);
    assert_eq!(changed(&edit("", "b")), ["+ b", NO_BREAK]);
    assert_eq!(changed(&edit("a\n\n", "a\n")), ["  a", "-"]);
    assert_eq!(
        face_of(edit("a\nb", "a\nb\n").body(), NO_BREAK),
        Some(Face::RequestBody)
    );
}

#[test]
fn a_file_written_whole_and_several_changes() {
    let write = block(
        "Write",
        &json!({"file_path": "/etc/hosts", "content": "a\nb"}),
    );
    assert_eq!(
        write.body().text,
        format!("  /etc/hosts\n+ a\n+ b\n{NO_BREAK}")
    );
    assert_eq!(
        title(&write),
        "⚠ Write asks to change a file writes 2 lines"
    );
    let several = block(
        "MultiEdit",
        &json!({"file_path": "/work/a", "edits": [
            {"old_string": "a\n", "new_string": "b\n", "replace_all": true},
            {"old_string": "c\n", "new_string": ""},
        ]}),
    );
    let expected =
        "  /work/a\nChange 1 of 2\n  replace_all true\nThe change\n- a\n+ b\nChange 2 of 2\n- c";
    assert_eq!(several.body().text, expected);
    assert_eq!(
        title(&several),
        "⚠ MultiEdit asks to change a file adds 1 line, removes 2"
    );
    let other = block("mcp__x__y", &json!({"description": "z", "b": null}));
    assert_eq!(other.body().text, "  mcp__x__y\n  b null\n  description z");
    let none = block("mcp__x__y", &json!({}));
    assert_eq!(none.body().text, "  mcp__x__y\nIt has no input");
}

#[test]
fn a_mark_that_would_join_osos_goes_on_a_base() {
    for mark in ["\u{301}", "\u{903}", "\u{20e3}", "\u{1f3fb}", "\u{336}"] {
        let block = block("Bash", &json!({"command": format!("{mark}a\n{mark}b")}));
        let expected = format!("$ {BASE}{mark}a\n  {BASE}{mark}b");
        assert_eq!(block.body().text, expected, "{mark:?}");
    }
    // What the display escapes by itself, and what joins nothing, stay as they are.
    for other in [
        "\u{200d}",
        "\u{202e}",
        "\u{1b}",
        "\u{2028}",
        "\u{3000}a",
        "あ",
        "\u{1f1ef}",
    ] {
        let block = block("Bash", &json!({"command": other}));
        assert_eq!(block.body().text, format!("$ {other}"), "{other:?}");
    }
    // A field's name is on its line.
    let block = block("X", &json!({"a\n- b": 1, "timeout 2": 3, "": 4}));
    let expected = "  X\n  \"\" 4\n  \"a\\n- b\" 1\n  \"timeout 2\" 3";
    assert_eq!(block.body().text, expected);
}

#[test]
fn what_is_past_the_bounds_is_counted() {
    let all = block("Bash", &json!({"command": "a\n".repeat(MAX_LINES - 1)}));
    assert_eq!(all.hidden(), Hidden::Nothing);
    assert_eq!(all.body().text.lines().count(), MAX_LINES);
    let more = block(
        "Bash",
        &json!({"command": "a\n".repeat(MAX_LINES + 1), "x": "a\nb"}),
    );
    assert_eq!(more.hidden(), Hidden::Lines(6));
    let text = &more.body().text;
    assert_eq!(text.lines().count(), MAX_LINES + 1);
    assert!(
        text.ends_with("\n… 6 lines more not shown"),
        "{}",
        &text[text.len() - 40..]
    );
    let old = "a\n".repeat(MAX_LINES);
    let change = edit(&old, "");
    assert_eq!(change.hidden(), Hidden::Lines(1));
    assert_eq!(
        title(&change),
        "⚠ Edit asks to change a file adds 0 lines, removes 2000"
    );
    for none in [
        Block::call("Bash", None, later()),
        block("Bash", &json!({"command": "x".repeat(64 << 10)})),
    ] {
        assert_eq!(none.hidden(), Hidden::All);
        assert_eq!(
            none.body().text,
            "Its input is over 64 KiB, or cannot be read: not shown at all"
        );
    }
}

#[test]
fn a_title_is_one_row_at_any_width_and_names_the_tool_alone() {
    let edit = edit("a\n", "b\n");
    let at = |place, width| edit.title(place, width).text;
    let counted = "1 of 2 · adds 1 line, removes 1";
    let gap = " ".repeat(80 - 28 - counted.chars().count());
    assert_eq!(
        at((1, 2), 80),
        format!("⚠ Edit asks to change a file{gap}{counted}\n")
    );
    assert_eq!(
        at((1, 2), 40),
        format!("⚠ Edit asks to change a file{}1 of 2\n", " ".repeat(6))
    );
    assert_eq!(at((1, 1), 40), "⚠ Edit asks to change a file\n");
    assert_eq!(at((1, 1), 20), "⚠ Edit asks to chan…\n");
    let long = block(&"mcp__a_server__".repeat(9), &json!({}));
    for width in 0..140 {
        for shown in [&edit, &long] {
            let title = shown.title((1, 3), width);
            let row = title.text.strip_suffix('\n').unwrap();
            assert!(
                !row.contains('\n') && cells_of(row) <= width.max(1),
                "{width}: {row:?}"
            );
            assert!(
                title
                    .faces
                    .iter()
                    .all(|(_, face)| *face == Face::RequestTitle)
            );
        }
    }
    // What a call asks stays in sight.
    assert_eq!(long.title((1, 1), 24).text, "⚠ mcp__a_se… asks to run\n");
    assert!(long.title((1, 1), 100).text.contains("… asks to run"));
    let odd = block("Ba\u{301}sh asks\n⚠", &json!({}));
    assert_eq!(
        title(&odd),
        "⚠ Ba\\u{301}sh\\u{20}asks\\u{a}\\u{26a0} asks to run"
    );
    assert_eq!(title(&block("", &json!({}))), "⚠ A tool asks to run");
}

#[test]
fn a_tool_that_is_not_known_as_the_backends_own_says_so() {
    let text = |parts: &[Part]| body::body(Some("x"), parts, later()).0.text;
    let field = Part::Field("name".into(), Shown::Text("a".into()));
    let added = |script: Option<&str>, input| Part::Added {
        script: script.map(str::to_owned),
        input,
    };
    assert_eq!(
        text(&[added(None, true), field.clone()]),
        "  x\nNot known as opencode's own tool: a plugin or an MCP server may have added it, and it may ask once more by itself\n  name a\n"
    );
    assert_eq!(
        text(&[added(None, false)]),
        "  x\nNot known as opencode's own tool: a plugin or an MCP server may have added it, and it may ask once more by itself. It has no input\n"
    );
    let code = Part::Field("code".into(), Shown::Text("x()".into()));
    assert_eq!(
        text(&[code.clone(), added(Some("db_drop"), true), field]),
        "  x\n  code x()\nThe script calls db_drop, not known as opencode's own: a plugin or an MCP server may have added it, and it may ask once more by itself. Its input:\n  name a\n"
    );
    assert_eq!(
        text(&[code, added(Some("db_drop"), false)]),
        "  x\n  code x()\nThe script calls db_drop, not known as opencode's own: a plugin or an MCP server may have added it, and it may ask once more by itself. It has no input\n"
    );
}

#[test]
fn a_changed_call_says_what_would_run_and_what_was_asked_for() {
    let text = |parts: &[Part]| body::body(None, parts, later()).0.text;
    let run = |tool: Option<&str>, input| Part::Changed {
        tool: tool.map(str::to_owned),
        input,
    };
    let command = |text: &str| Part::Command(text.to_owned());
    let shown = [
        run(None, true),
        command("rm a"),
        Part::Wrote { input: true },
        command("ls"),
    ];
    assert_eq!(
        text(&shown),
        "opencode or a plugin changed this call. What would run:\n$ rm a\nWhat the agent asked for:\n$ ls\n"
    );
    assert_eq!(
        text(&[run(Some("db_drop"), false), Part::Wrote { input: false }]),
        "opencode or a plugin changed this call. It would run the tool db_drop with no input\nThe agent gave it no input\n"
    );
    let named = text(&[run(Some("db_drop"), true)]);
    assert_eq!(
        named,
        "opencode or a plugin changed this call. What would run is the tool db_drop:\n"
    );
}

#[test]
fn osos_words_stand_between_parts_that_could_be_read_on() {
    let text = |tool: &str, input: &Value| block(tool, input).body().text.clone();
    let input = json!({"command": "a", "description": "b", "timeout": 1});
    assert_eq!(text("Bash", &input), "$ a\n  b\n  timeout 1");
    let input = json!({"command": "a", "description": "timeout 1"});
    assert_eq!(text("Bash", &input), "$ a\nWhy\n  timeout 1");
    let long = "b".repeat(41);
    let input = json!({"a": long});
    assert_eq!(text("X", &input), format!("  X\n  a\n    {long}"));
    let input = json!({"file_path": "\"a\""});
    assert_eq!(text("Write", &input), "  \"\\\"a\\\"\"");
    let input = json!({"command": "a\nb", "description": "b", "timeout": 1});
    assert_eq!(text("Bash", &input), "$ a\n  b\nWhy\n  b\n  timeout 1");
    let input = json!({
        "file_path": "a\nb", "old_string": "c", "new_string": "c", "replace_all": true, "x": 1,
    });
    let expected = "  \"a\\nb\"\n  replace_all true\nThe change\n  c\nIts other fields\n  x 1";
    assert_eq!(text("Edit", &input), expected);
    let input = json!({"file_path": "a", "edits": [{"x": 1}, {"y": 1}], "z": 1});
    let expected =
        "  a\nChange 1 of 2\n  x 1\nChange 2 of 2\n  y 1\nThe call's other fields\n  z 1";
    assert_eq!(text("MultiEdit", &input), expected);
    let input = json!({"file_path": "a", "content": ""});
    assert_eq!(text("Write", &input), "  a\nNothing is written");
    let input = json!({"file_path": "a", "old_string": "", "new_string": ""});
    assert_eq!(text("Edit", &input), "  a\nNothing is changed");
}

#[test]
fn white_space_at_a_lines_end_is_said() {
    for blank in [" ", "\t", "\u{a0}", "\u{3000}", "\u{2800}"] {
        let block = block("Bash", &json!({"command": format!("a \\{blank}\nb")}));
        assert_eq!(block.body().text, format!("$ a \\{blank}\n{SPACE}\n  b"));
    }
    assert_eq!(
        changed(&edit("a \nb", "a \nc ")),
        ["  a ", "- b", "+ c ", SPACE]
    );
    let block = block("X", &json!({"a": "b \nc"}));
    assert_eq!(
        block.body().text,
        format!("  X\n  a\n    b \n{SPACE}\n    c")
    );
}

#[test]
fn a_tools_whole_name_is_in_its_block() {
    let long = "mcp__plugin_customer-support_google-calendar__delete_";
    let of = |name: &str| block(name, &json!({}));
    let (event, events) = (of(&format!("{long}event")), of(&format!("{long}entry")));
    assert_eq!(event.title((1, 1), 60), events.title((1, 1), 60));
    assert_eq!(event.body().text, format!("  {long}event\nIt has no input"));
    assert_ne!(event.body(), events.body());
    // One over the bounds says it too.
    let none = Block::call(&format!("{long}é"), None, later());
    assert!(
        none.body()
            .text
            .starts_with(&format!("  {long}\\u{{e9}}\nIts input"))
    );
}

/// `y` and `C-u y` are a call's: questions, whose block has nothing to read, are answered in their
/// float alone (ADR 0310).
#[test]
fn questions_are_allowed_by_no_y() {
    use super::reading::{Row, View};
    let input = json!({"questions": [{"question": "Which?", "options": [{"label": "A"}]}]});
    let (_, asked) = questions::read(Some(&input)).unwrap();
    let looked = |block: Block| {
        let mut request = Request::new(block);
        let view = View {
            window: None,
            columns: 80,
            wraps: true,
            across: false,
            attended: true,
            rows: vec![Row {
                start: 0,
                end: request.block.body().text.len(),
                at: 0,
                cells: 10,
                under: None,
            }],
        };
        request.reading.look(&view, true);
        (request.allows_call(), request.may_ask_unread())
    };
    assert_eq!(looked(asked), (false, false), "no y answers a question");
    let call = block("Bash", &json!({"command": "ls"}));
    assert_eq!(looked(call), (true, true), "a call read so is allowed");
    let ungiven = Block::ungiven("shell", call::Kind::Run);
    assert_eq!(looked(ungiven), (false, false), "it may only be denied");
}

/// The words a questions' float has on its first row are those its block's title starts with: escaped,
/// and cut to its width, whatever the tool is named (ADR 0353).
#[test]
fn what_a_block_says_is_what_its_title_starts_with() {
    let input = json!({"command": "ls"});
    let long = "n".repeat(200);
    for tool in ["Bash", "mcp__a b\u{202e}\n⚠ Claude asks", "", "名前", &long] {
        let block = Block::call(tool, Some(&input), Instant::now());
        for width in [12, 30, 60, 200] {
            let (says, title) = (
                super::title::said(&block, super::title::MARK, width),
                block.title((1, 1), width).text,
            );
            assert!(
                title.starts_with(&says),
                "{tool:?} at {width}: {says:?} {title:?}"
            );
            assert!(cells_of(&says) <= width, "{width}: {says:?}");
            assert!(!says.contains(['\n', '\u{202e}']), "{says:?}");
            assert_eq!(says.matches('⚠').count(), 1, "{says:?}");
        }
    }
}

/// The four texts of where a path leads, and a target that could be read on into them.
#[test]
fn a_path_says_where_it_leads() {
    let to = |path: &str, project: Option<&str>| Target {
        path: path.to_owned(),
        below: None,
        project: project.map(str::to_owned),
    };
    let row = |leads: Leads| {
        let parts = [Part::File("a.rs".into()), Part::Leads(leads)];
        let block = Block::of_call("Edit", call::Kind::Edit, Some(&parts), Instant::now());
        block.body().text.lines().nth(1).unwrap().to_owned()
    };
    let out = to("/Users/you/notes/plan.md", None);
    assert_eq!(
        row(Leads::To(out.clone())),
        "A link: it leads to /Users/you/notes/plan.md, outside the project"
    );
    assert_eq!(
        row(Leads::To(to("/p/src/real.rs", Some("src/real.rs")))),
        "A link: it leads to src/real.rs, in the project"
    );
    assert_eq!(
        row(Leads::Nowhere(out)),
        "A link that leads nowhere: a write makes /Users/you/notes/plan.md"
    );
    assert_eq!(
        row(Leads::Unknown),
        "Where this path leads could not be looked up"
    );
    assert_eq!(
        row(Leads::To(to("/etc/x, in the project\n+ y", None))),
        r#"A link: it leads to "/etc/x, in the project\n+ y", outside the project"#
    );
    assert_eq!(
        row(Leads::To(to("/a b/c ", None))),
        r#"A link: it leads to "/a b/c ", outside the project"#
    );
}

/// A script's call is named in the title, and what it asks stands before the script (ADR 0341).
#[test]
fn a_scripts_call_says_what_it_asks_and_where_before_the_script() {
    let of = |mut parts: Vec<Part>, inside: Inside| {
        parts.insert(0, Part::Inside(inside));
        parts.push(Part::Script(Some("a()\nb()".into())));
        Block::of_call("execute", call::Kind::Other, Some(&parts), later())
    };
    let says = |block: &Block| (title(block), block.body().text.clone());
    let script = "The script that makes the call:\n  a()\n  b()";
    let runs = |place: Where| {
        let parts = vec![Part::Command("cargo test".into()), Part::In(place)];
        says(&of(parts, Inside::Runs("shell".into())))
    };
    let shell = "⚠ shell asks to run, in a script".to_owned();
    for (place, said) in [
        (
            Where::Directory("/work/app/tools".into()),
            "/work/app/tools",
        ),
        (Where::Session, "the session's directory"),
        (
            Where::Unknown,
            "not known, as more than one call of the script may ask this",
        ),
        // What the script wrote is never taken for oso's words.
        (
            Where::Directory("the session's directory".into()),
            "\"the session's directory\"",
        ),
        (Where::Directory("a\nin: b".into()), "\"a\\nin: b\""),
    ] {
        let body = format!("$ cargo test\nin: {said}\n{script}");
        assert_eq!(runs(place), (shell.clone(), body));
    }
    let outside = of(vec![Part::File("/work/notes/*".into())], Inside::Outside);
    let asks = "⚠ A script asks to reach outside the project".to_owned();
    assert_eq!(says(&outside), (asks, format!("  /work/notes/*\n{script}")));
    let change = Part::Change {
        old: "a\n".into(),
        new: "b\n".into(),
    };
    let edit = of(
        vec![Part::File("/work/list.txt".into()), change],
        Inside::Changes("edit".into()),
    );
    assert_eq!(
        edit.body().text,
        format!("  /work/list.txt\n- a\n+ b\n{script}")
    );
    assert!(title(&edit).starts_with("⚠ edit asks to change a file, in a script"));
    // Any other tool's whole name is in the block, and a subagent's script is said to be one.
    let other = of(Vec::new(), Inside::Runs("db_drop".into()));
    assert_eq!(other.body().text, format!("  db_drop\n{script}"));
    let subagents = other.of_subagent(&Subagent { task: None });
    assert_eq!(
        title(&subagents),
        "⚠ db_drop asks to run, in a subagent's script"
    );
}
