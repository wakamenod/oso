//! Tests of `C-c '` in Markdown (ADR 0286, PR 3): a fenced code block opened in its own buffer,
//! written back as one undo step, the fences grown, the indentation and line breaks kept, what
//! is refused, and what the edit buffer takes from the source.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use proptest::prelude::*;

use super::{CodeBlockError, Parts, trimmed};
use crate::buffer::{Buffer, BufferId, EditError, Mode, Replacement};
use crate::editor::Editor;
use crate::editor::edit_tests::{cursors, set_at, text};

/// An editor showing `marked` in Markdown, with a cursor at the `@` mark, which is taken out.
fn editor_at(marked: &str) -> (Editor, BufferId) {
    let at = marked.find('@').unwrap_or(0);
    let mut buffer = Buffer::from_text("README.md", &marked.replace('@', ""));
    assert!(buffer.set_mode(Mode::Markdown));
    let mut editor = Editor::with_buffer(buffer);
    editor.windows[0].selections = set_at(&[at]);
    let id = editor.window().buffer();
    (editor, id)
}

/// Runs `work` as a command, in its own undo group.
fn command<R>(editor: &mut Editor, work: impl FnOnce(&mut Editor) -> R) -> R {
    editor.begin_undo_group();
    let out = work(editor);
    editor.end_undo_group();
    out
}

/// Opens the block at the cursor, and returns the edit buffer's id.
fn open(editor: &mut Editor) -> BufferId {
    assert_eq!(command(editor, Editor::markdown_edit_code_block), Ok(()));
    editor.window().buffer()
}

/// Replaces the whole text of the selected buffer with `code`, leaving the cursor at `at`.
fn type_code(editor: &mut Editor, code: &str, at: usize) {
    let id = editor.window().buffer();
    let len = editor.current().1.text().len();
    let edit = Replacement {
        range: 0..len,
        text: code,
    };
    command(editor, |editor| editor.apply_edits(id, &[edit])).unwrap();
    editor.windows[editor.selected].selections = set_at(&[at]);
}

fn write_back(editor: &mut Editor, close: bool) -> Result<(), CodeBlockError> {
    command(editor, |editor| editor.write_back_code_block(close))
}

#[test]
fn the_block_opens_in_its_language_and_writes_back_where_the_cursor_was() {
    let (mut editor, source) = editor_at("# T\n\n```rust\nfn m@ain() {}\n```\nafter\n");
    let edit = open(&mut editor);
    let buffer = editor.buffer(edit).unwrap();
    assert_eq!(buffer.name(), "*Code: README.md [rust]*");
    assert_eq!(buffer.mode(), Mode::Rust);
    assert!(!buffer.is_internal());
    assert_eq!(text(&editor, edit), "fn main() {}\n");
    assert_eq!(cursors(editor.window()), ["fn m".len()]);
    assert_eq!(editor.code_block_source(edit), Some(source));
    type_code(
        &mut editor,
        "fn main() {\n    run();\n}\n",
        "fn main() {\n    r".len(),
    );
    assert_eq!(write_back(&mut editor, true), Ok(()));
    assert_eq!(editor.window().buffer(), source);
    assert!(editor.buffer(edit).is_none());
    let written = "# T\n\n```rust\nfn main() {\n    run();\n}\n```\nafter\n";
    assert_eq!(text(&editor, source), written);
    let at = written.find("run").unwrap() + 1;
    assert_eq!(cursors(editor.window()), [at]);
    // One undo step in the source.
    command(&mut editor, Editor::undo).unwrap();
    assert_eq!(
        text(&editor, source),
        "# T\n\n```rust\nfn main() {}\n```\nafter\n"
    );
}

#[test]
fn writing_back_and_staying_writes_again_from_what_it_wrote() {
    let (mut editor, source) = editor_at("```\n@a\n```\n");
    let edit = open(&mut editor);
    assert_eq!(editor.buffer(edit).unwrap().name(), "*Code: README.md*");
    assert_eq!(editor.buffer(edit).unwrap().mode(), Mode::Fundamental);
    type_code(&mut editor, "b\n", 0);
    assert_eq!(write_back(&mut editor, false), Ok(()));
    assert_eq!(editor.window().buffer(), edit);
    assert!(!editor.buffer(edit).unwrap().is_modified());
    assert_eq!(text(&editor, source), "```\nb\n```\n");
    type_code(&mut editor, "c\nd\n", 0);
    assert_eq!(write_back(&mut editor, false), Ok(()));
    assert_eq!(text(&editor, source), "```\nc\nd\n```\n");
}

#[test]
fn an_unchanged_block_writes_nothing() {
    let (mut editor, source) = editor_at("```sh\n  @x\n\ny\n```\n");
    let before = editor.buffer(source).unwrap().revision();
    open(&mut editor);
    assert_eq!(write_back(&mut editor, true), Ok(()));
    assert_eq!(editor.buffer(source).unwrap().revision(), before);
}

#[test]
fn the_fences_indentation_comes_off_and_goes_back_on() {
    let (mut editor, source) = editor_at("- item\n\n   ```py\n   a = 1\n\n     @b\n   ```\n");
    let edit = open(&mut editor);
    assert_eq!(text(&editor, edit), "a = 1\n\n  b\n");
    assert_eq!(cursors(editor.window()), ["a = 1\n\n  ".len()]);
    type_code(&mut editor, "a = 1\n\nc\n", 0);
    assert_eq!(write_back(&mut editor, true), Ok(()));
    assert_eq!(
        text(&editor, source),
        "- item\n\n   ```py\n   a = 1\n\n   c\n   ```\n"
    );
}

#[test]
fn crlf_lines_show_as_lf_and_go_back_as_crlf() {
    let (mut editor, source) = editor_at("x\r\n```js\r\n@a\r\n```\r\n");
    let edit = open(&mut editor);
    assert_eq!(text(&editor, edit), "a\n");
    type_code(&mut editor, "a\nb\n", 0);
    assert_eq!(write_back(&mut editor, true), Ok(()));
    assert_eq!(text(&editor, source), "x\r\n```js\r\na\r\nb\r\n```\r\n");
}

#[test]
fn a_run_of_the_mark_as_long_as_the_fence_grows_both_fences() {
    let (mut editor, source) = editor_at("```md\n@x\n```\n");
    open(&mut editor);
    type_code(&mut editor, "```rust\nfn f() {}\n```\n", 0);
    assert_eq!(write_back(&mut editor, true), Ok(()));
    assert_eq!(
        text(&editor, source),
        "````md\n```rust\nfn f() {}\n```\n````\n"
    );
    // Tildes count for a tilde fence only.
    let (mut editor, source) = editor_at("~~~\n@x\n~~~~~\n");
    open(&mut editor);
    type_code(&mut editor, "```\n~~~~\n", 0);
    assert_eq!(write_back(&mut editor, true), Ok(()));
    assert_eq!(text(&editor, source), "~~~~~\n```\n~~~~\n~~~~~\n");
}

#[test]
fn the_block_follows_edits_around_it_but_not_in_it() {
    let (mut editor, source) = editor_at("intro\n```\n@a\n```\n");
    let edit = open(&mut editor);
    type_code(&mut editor, "b\n", 0);
    // Text typed at the block's start and end, and before it, stays out of it.
    let edits = [
        Replacement {
            range: 0..0,
            text: "more ",
        },
        Replacement {
            range: "intro\n".len().."intro\n".len(),
            text: "x\n",
        },
        Replacement {
            range: "intro\n```\na\n```".len().."intro\n```\na\n```".len(),
            text: "!",
        },
    ];
    command(&mut editor, |editor| editor.apply_edits(source, &edits)).unwrap();
    assert_eq!(write_back(&mut editor, false), Ok(()));
    assert_eq!(text(&editor, source), "more intro\nx\n```\nb\n```!\n");
    // An edit inside it: refused, and nothing changes.
    let at = "more intro\nx\n```\n".len();
    let inside = [Replacement {
        range: at..at,
        text: "z",
    }];
    command(&mut editor, |editor| editor.apply_edits(source, &inside)).unwrap();
    type_code(&mut editor, "c\n", 0);
    assert_eq!(write_back(&mut editor, true), Err(CodeBlockError::Changed));
    assert_eq!(text(&editor, source), "more intro\nx\n```\nzb\n```!\n");
    assert_eq!(editor.window().buffer(), edit);
}

#[test]
fn an_undo_in_the_source_after_writing_back_is_a_change_to_the_block() {
    let (mut editor, source) = editor_at("```\n@a\n```\n");
    open(&mut editor);
    type_code(&mut editor, "b\n", 0);
    assert_eq!(write_back(&mut editor, false), Ok(()));
    let edit = editor.window().buffer();
    editor.show(source);
    command(&mut editor, Editor::undo).unwrap();
    editor.show(edit);
    assert_eq!(write_back(&mut editor, false), Err(CodeBlockError::Changed));
}

#[test]
fn what_is_no_block_to_edit_is_refused() {
    for (start, error) in [
        ("text @here\n```\nx\n```\n", CodeBlockError::NotInBlock),
        ("```\nx\n```\nafter@\n", CodeBlockError::NotInBlock),
        ("```\n@x\n", CodeBlockError::Unclosed),
        ("``\n@x\n``\n", CodeBlockError::NotInBlock),
    ] {
        let (mut editor, source) = editor_at(start);
        let result = command(&mut editor, Editor::markdown_edit_code_block);
        assert_eq!(result, Err(error), "{start:?}");
        assert_eq!(editor.window().buffer(), source);
    }
    let mut buffer = Buffer::from_text("t.txt", "```\nx\n```\n");
    assert!(buffer.set_mode(Mode::Fundamental));
    let mut editor = Editor::with_buffer(buffer);
    let result = command(&mut editor, Editor::markdown_edit_code_block);
    assert_eq!(result, Err(CodeBlockError::NotInBlock));
    // Nor is a buffer that is no block's edit buffer written back or dropped.
    assert_eq!(
        write_back(&mut editor, true),
        Err(CodeBlockError::NotLinked)
    );
    let result = command(&mut editor, Editor::drop_code_block);
    assert_eq!(result, Err(CodeBlockError::NotLinked));
}

#[test]
fn the_fence_lines_open_their_block_too() {
    for start in ["@```c\nx\n```\n", "```c\nx\n@```\n", "```c\nx\n```@\n"] {
        let (mut editor, _) = editor_at(start);
        let edit = open(&mut editor);
        assert_eq!(text(&editor, edit), "x\n", "{start:?}");
        assert_eq!(editor.buffer(edit).unwrap().mode(), Mode::C);
        assert_eq!(cursors(editor.window()), [0]);
    }
}

#[test]
fn the_info_strings_first_word_names_the_mode() {
    for (info, mode, name) in [
        ("{.python}", Mode::Python, "[python]"),
        ("{.cobol}", Mode::Fundamental, "[cobol]"),
        ("perl", Mode::Perl, "[perl]"),
        ("rust,ignore", Mode::Rust, "[rust]"),
        ("sql", Mode::Sql, "[sql]"),
        ("PostgreSQL", Mode::Sql, "[PostgreSQL]"),
        (" { .toml }", Mode::Toml, "[toml]"),
        ("RUST title=\"x\"", Mode::Rust, "[RUST]"),
    ] {
        let (mut editor, _) = editor_at(&format!("```{info}\n@x\n```\n"));
        let edit = open(&mut editor);
        let buffer = editor.buffer(edit).unwrap();
        assert_eq!(buffer.mode(), mode, "{info:?}");
        assert!(buffer.name().ends_with(&format!("{name}*")), "{info:?}");
    }
}

#[test]
fn opening_an_open_block_goes_to_its_buffer_and_another_gets_a_name_of_its_own() {
    let (mut editor, source) = editor_at("```go\n@a\n```\n\n```go\nb\n```\n");
    let first = open(&mut editor);
    editor.show(source);
    editor.windows[0].selections = set_at(&[1]);
    assert_eq!(open(&mut editor), first);
    // The closing fence's end is the block's too.
    editor.show(source);
    editor.windows[0].selections = set_at(&["```go\na\n```".len()]);
    assert_eq!(open(&mut editor), first);
    editor.show(source);
    editor.windows[0].selections = set_at(&["```go\na\n```\n\n```go\n".len()]);
    let second = open(&mut editor);
    assert_ne!(second, first);
    assert_eq!(
        editor.buffer(second).unwrap().name(),
        "*Code: README.md [go]*<2>"
    );
}

#[test]
fn dropping_writes_nothing_and_kills_the_edit_buffer() {
    let (mut editor, source) = editor_at("```\n@a\n```\n");
    let edit = open(&mut editor);
    type_code(&mut editor, "b\n", 0);
    assert_eq!(command(&mut editor, Editor::drop_code_block), Ok(()));
    assert_eq!(editor.window().buffer(), source);
    assert!(editor.buffer(edit).is_none());
    assert_eq!(text(&editor, source), "```\na\n```\n");
}

#[test]
fn killing_the_source_unlinks_its_edit_buffer() {
    let (mut editor, source) = editor_at("```\n@a\n```\n");
    let edit = open(&mut editor);
    editor.kill_buffer(source);
    assert_eq!(editor.code_block_source(edit), None);
    assert_eq!(
        write_back(&mut editor, true),
        Err(CodeBlockError::NotLinked)
    );
    assert_eq!(text(&editor, edit), "a\n");
}

#[test]
fn a_read_only_source_refuses_the_write_back() {
    // Text that is not UTF-8 makes a buffer read-only.
    let mut buffer = Buffer::from_bytes("t.md", b"```\na\n```\n\xff\n");
    assert!(buffer.set_mode(Mode::Markdown));
    let mut editor = Editor::with_buffer(buffer);
    let source = editor.window().buffer();
    editor.windows[0].selections = set_at(&[4]);
    open(&mut editor);
    type_code(&mut editor, "b\n", 0);
    let result = write_back(&mut editor, true);
    assert!(
        matches!(result, Err(CodeBlockError::Edit(EditError::ReadOnly(_)))),
        "{result:?}"
    );
    assert_eq!(
        editor.code_block_source(editor.window().buffer()),
        Some(source)
    );
}

#[test]
fn the_edit_buffer_takes_the_sources_secrecy_and_gives_back_a_yanked_secret() {
    let (mut editor, source) = editor_at("```\n@a\n```\n");
    editor.buffer_mut(source).unwrap().treat_as_secret();
    editor.buffer_mut(source).unwrap().withhold_from_agents();
    editor.buffer_mut(source).unwrap().keep_from_agent_changes();
    let edit = open(&mut editor);
    let buffer = editor.buffer(edit).unwrap();
    assert!(buffer.is_secret());
    assert!(buffer.withheld_from_agents() && buffer.kept_from_agent_changes());
    // An ordinary source gives an ordinary edit buffer; a secret yanked into it marks the
    // source when written back.
    let (mut editor, source) = editor_at("```\n@a\n```\n");
    let edit = open(&mut editor);
    assert!(!editor.buffer(edit).unwrap().is_secret());
    assert!(editor.buffer_mut(edit).unwrap().treat_as_secret());
    assert_eq!(write_back(&mut editor, false), Ok(()));
    assert!(editor.buffer(source).unwrap().is_secret());
}

#[test]
fn the_agent_may_not_write_back_into_a_source_kept_from_it() {
    let (mut editor, source) = editor_at("```\n@a\n```\n");
    open(&mut editor);
    type_code(&mut editor, "b\n", 0);
    editor.buffer_mut(source).unwrap().keep_from_agent_changes();
    let result = editor.for_agent(|editor| write_back(editor, true));
    assert_eq!(result, Err(CodeBlockError::NotForAgent));
    assert_eq!(text(&editor, source), "```\na\n```\n");
    // The person may.
    assert_eq!(write_back(&mut editor, true), Ok(()));
    assert_eq!(text(&editor, source), "```\nb\n```\n");
}

#[test]
fn trimmed_keeps_char_boundaries() {
    let changed = trimmed("aé", "aè");
    assert_eq!((changed.start, changed.end_old, changed.end_new), (1, 3, 3));
    let changed = trimmed("ab", "ab");
    assert_eq!((changed.start, changed.end_old, changed.end_new), (2, 2, 2));
    let changed = trimmed("aaa", "aa");
    assert_eq!((changed.start, changed.end_old, changed.end_new), (2, 3, 2));
}

/// A block of `lines` of code, each line indented by `lead` unless empty, with fences of
/// `marks` backticks, and breaks `ending`.
fn block(lead: &str, marks: usize, lines: &[String], ending: &str) -> String {
    let fence = "`".repeat(marks);
    let mut text = format!("{lead}{fence}x{ending}");
    for line in lines {
        if !line.is_empty() {
            text.push_str(lead);
        }
        text.push_str(line);
        text.push_str(ending);
    }
    text.push_str(lead);
    text.push_str(&fence);
    text
}

proptest! {
    /// The code shown, written back unchanged, gives the block back as it was; with any cursor
    /// in the code, it lands on a char boundary of the block.
    #[test]
    fn the_code_goes_back_as_it_came(
        lead in "[ \t]{0,3}",
        marks in 3usize..6,
        lines in proptest::collection::vec("[a-c` é]{0,6}", 0..5),
        crlf: bool,
        at in 0usize..40,
    ) {
        let lines: Vec<String> = lines.into_iter().map(|line| line.trim_start().to_owned()).collect();
        prop_assume!(lines.iter().all(|line| !line.contains(&"`".repeat(marks))));
        let ending = if crlf { "\r\n" } else { "\n" };
        let text = block(&lead, marks, &lines, ending);
        let parts = Parts::of(&text).unwrap();
        let (code, _) = parts.code(&text, None);
        let at = (0..=at.min(code.len())).rev().find(|&at| code.is_char_boundary(at)).unwrap();
        let (again, cursor) = parts.rebuilt(&text, &code, at);
        prop_assert_eq!(&again, &text);
        prop_assert!(again.is_char_boundary(cursor));
    }

    /// Code with any runs of backticks written back leaves no run as long as the fences.
    #[test]
    fn written_fences_are_longer_than_any_run(
        code in "[a`\n]{0,30}",
    ) {
        let text = block("", 3, &["x".to_owned()], "\n");
        let parts = Parts::of(&text).unwrap();
        let (again, _) = parts.rebuilt(&text, &code, 0);
        let written = Parts::of(&again).unwrap();
        let longest = again[written.code.clone()].split(|c| c != '`').map(str::len).max().unwrap_or(0);
        prop_assert!(written.open.len() > longest);
        prop_assert!(written.close.len() >= written.open.len());
    }
}

#[test]
fn a_block_past_the_walk_budget_is_too_far_to_read() {
    let far = format!("{}```\n@x\n```\n", "text\n".repeat(1 << 20));
    let (mut editor, source) = editor_at(&far);
    let result = command(&mut editor, Editor::markdown_edit_code_block);
    assert_eq!(result, Err(CodeBlockError::TooFar));
    assert_eq!(editor.window().buffer(), source);
}
