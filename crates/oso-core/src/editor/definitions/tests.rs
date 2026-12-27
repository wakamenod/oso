//! Tests of `imenu`'s list: the worker's defuns, the lines' heads where there are none, the
//! preview, going to a row, and a buffer that may hold secrets (ADR 0190, step 7).
//!
//! Must not depend on: `command` or `keymap`.

use crate::buffer::{Buffer, Mode};
use crate::editor::{Editor, Preview};
use crate::minibuffer::PromptError;
use crate::syntax::{Defun, DefunKind, Defuns, Highlights};

const RUST: &str = "struct S;\n\nimpl S {\n    fn go(&self) {}\n}\n";

/// An editor on a Rust buffer of `RUST` whose worker found its defuns.
fn with_defuns() -> Editor {
    let mut buffer = Buffer::from_text("s.rs", RUST);
    buffer.set_mode(Mode::Rust);
    let revision = buffer.revision();
    assert!(buffer.take_highlights(revision, Highlights::new(RUST.len())));
    let at = |part: &str| RUST.find(part).unwrap();
    let defun = |part: &str, name: &str, kind| {
        let start = at(part);
        let name = at(name);
        Defun {
            range: start..start + part.len(),
            name: name..name + 1,
            kind,
        }
    };
    let mut defuns = Defuns::new();
    defuns.replace(
        0..RUST.len(),
        vec![
            defun("struct S;", "S;", DefunKind::Type),
            defun(
                "impl S {\n    fn go(&self) {}\n}",
                "S {",
                DefunKind::Implementation,
            ),
            defun("fn go(&self) {}", "g", DefunKind::Method),
        ],
    );
    assert!(buffer.take_defuns(revision, defuns));
    Editor::with_buffer(buffer)
}

fn rows(editor: &Editor) -> Vec<String> {
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    candidates
        .shown(18)
        .map(|(_, candidate)| candidate.text().to_owned())
        .collect()
}

#[test]
fn the_workers_defuns_are_listed_by_line_kind_and_name() {
    let mut editor = with_defuns();
    editor.open_definition_list("Imenu: ").unwrap();
    assert_eq!(rows(&editor), ["1: type S", "3: impl S", "4: method g"]);
    let impl_at = RUST.find("impl").unwrap();
    assert_eq!(editor.selected_place().map(|(_, offset)| offset), Some(0));
    assert!(matches!(
        editor.preview(),
        Some(Preview::Buffer { cursor: 0, .. })
    ));
    editor.quit();
    assert!(editor.go_to_listed_definition("3: impl S"));
    let selections = &editor.window().selections;
    assert_eq!(selections.primary().cursor, impl_at);
    assert_eq!(selections.primary().mark, Some(0), "where it came from");
    assert!(!editor.go_to_listed_definition("9: fn gone"));
}

#[test]
fn a_name_over_several_lines_is_listed_on_one() {
    let text = "- (void)a:(int)b\n        c:(int)d;\n";
    let mut buffer = Buffer::from_text("a.m", text);
    buffer.set_mode(Mode::ObjectiveC);
    let revision = buffer.revision();
    assert!(buffer.take_highlights(revision, Highlights::new(text.len())));
    let mut defuns = Defuns::new();
    defuns.replace(
        0..text.len(),
        vec![Defun {
            range: 0..text.len() - 1,
            name: 8..text.find("(int)d").unwrap(),
            kind: DefunKind::Method,
        }],
    );
    assert!(buffer.take_defuns(revision, defuns));
    let mut editor = Editor::with_buffer(buffer);
    editor.open_definition_list("Imenu: ").unwrap();
    assert_eq!(rows(&editor), ["1: method a:(int)b c:"]);
    editor.quit();
    assert!(editor.go_to_listed_definition("1: method a:(int)b c:"));
}

#[test]
fn a_preview_without_a_name_is_its_line_and_kind() {
    let text = "#Preview {}\n#Preview(\"A b\") {}\n";
    let mut buffer = Buffer::from_text("a.swift", text);
    buffer.set_mode(Mode::Swift);
    let revision = buffer.revision();
    assert!(buffer.take_highlights(revision, Highlights::new(text.len())));
    let kind = DefunKind::Preview;
    let mut defuns = Defuns::new();
    defuns.replace(
        0..text.len(),
        vec![
            Defun {
                range: 0..11,
                name: 0..0,
                kind,
            },
            Defun {
                range: 12..31,
                name: 22..25,
                kind,
            },
        ],
    );
    assert!(buffer.take_defuns(revision, defuns));
    let mut editor = Editor::with_buffer(buffer);
    editor.open_definition_list("Imenu: ").unwrap();
    assert_eq!(rows(&editor), ["1: preview", "2: preview A b"]);
    editor.quit();
    assert!(editor.go_to_listed_definition("1: preview"));
}

#[test]
fn with_no_defuns_from_the_worker_the_lines_heads_are_listed() {
    let text = "# Title\n\ntext\n\n## Part\n";
    let mut buffer = Buffer::from_text("a.md", text);
    buffer.set_mode(Mode::Markdown);
    let mut editor = Editor::with_buffer(buffer);
    editor.open_definition_list("Imenu: ").unwrap();
    assert!(editor.lists_text(), "its rows are text (ADR 0354)");
    assert_eq!(rows(&editor), ["1: # Title", "5: ## Part"]);
    editor.quit();
    // A list of names, and one the ended prompt's rows say nothing of.
    editor
        .open_completion("M-x", "extended-command", std::sync::Arc::from([]))
        .unwrap();
    assert!(!editor.lists_text());
    editor.quit();
    assert!(editor.go_to_listed_definition("5: ## Part"));
    assert_eq!(
        editor.window().selections.primary().cursor,
        text.find("##").unwrap()
    );
}

#[test]
fn a_buffer_with_no_defun_lists_nothing() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a", "one\n"));
    assert_eq!(
        editor.open_definition_list("Imenu: "),
        Err(PromptError::Invalid)
    );
    assert!(editor.prompt().is_none());
}

#[test]
fn a_buffer_that_may_hold_secrets_shows_no_defuns_and_no_preview() {
    let mut editor = with_defuns();
    let id = editor.current().0.buffer();
    assert!(editor.buffer_mut(id).unwrap().treat_as_secret());
    assert!(editor.buffer(id).unwrap().defuns().is_none());
    editor.open_definition_list("Imenu: ").unwrap();
    assert!(editor.prompt().unwrap().around_secret());
    // Its lines' heads, as for any buffer the worker never had.
    assert_eq!(
        rows(&editor),
        ["1: struct S;", "3: impl S {", "4: fn go(&self) {}"]
    );
    assert!(matches!(editor.preview(), Some(Preview::Withheld)));
}
