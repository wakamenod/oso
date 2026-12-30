//! Tests of what the popup's item puts in (ADR 0379): a snippet whole, its name alone, and the
//! rules of the popup that go by its name.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use super::super::super::super::Editor;
use super::super::{CompletionPopupAnswer, CompletionPopupItem};
use super::*;
use crate::buffer::Buffer;
use crate::frame::FrameSize;
use crate::selection::{Selection, SelectionSet};

/// An editor showing `marked`, with a cursor at each `|`, which is taken out.
fn at(marked: &str) -> Editor {
    let mut cursors = Vec::new();
    for (index, _) in marked.match_indices('|') {
        cursors.push(Selection::at(index - cursors.len()));
    }
    let mut editor = Editor::with_buffer(Buffer::from_text("a.c", &marked.replace('|', "")));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor.current_mut().0.selections = SelectionSet::from_parts(cursors, 0).unwrap();
    editor
}

/// A stop with one place.
fn one(place: Range<usize>) -> Vec<Range<usize>> {
    std::iter::once(place).collect()
}

/// An item of `name` that puts in `marked`, whose stops are between `«` and `»`, or `|` for an empty
/// one, and which ends at its text's end.
fn item(name: &str, marked: &str) -> CompletionPopupItem {
    let (mut text, mut stops, mut from) = (String::new(), Vec::new(), 0);
    for c in marked.chars() {
        match c {
            '«' => from = text.len(),
            '»' => stops.push(one(from..text.len())),
            '|' => stops.push(one(text.len()..text.len())),
            c => text.push(c),
        }
    }
    stops.push(one(text.len()..text.len()));
    CompletionPopupItem {
        label: name.into(),
        annotation: "".into(),
        filter: None,
        text: text.into(),
        stops: stops.into(),
        range: None,
        extra: Vec::new(),
    }
}

fn open(
    editor: &mut Editor,
    invoked: bool,
    items: Vec<CompletionPopupItem>,
) -> Result<(), Option<&'static str>> {
    let at = editor.ask_at();
    editor.open_completion_popup(CompletionPopupAnswer {
        serial: 1,
        incomplete: false,
        invoked,
        at,
        revision: at.revision,
        items,
    })
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

/// What the region shown holds, nothing with none shown.
fn selected(editor: &Editor) -> String {
    let selections = &editor.window().selections;
    if !selections.mark_active().is_active() {
        return String::new();
    }
    text(editor)[selections.primary().range()].to_owned()
}

fn insert_of(marked: &str) -> Insert {
    let item = item("", marked);
    Insert {
        text: item.text,
        stops: item.stops,
        range: None,
    }
}

#[test]
fn a_name_is_what_comes_before_the_opener() {
    for (marked, name, shown) in [
        ("add(«int a», «int b»)", "add", "add"),
        ("clear()", "clear", "clear()"),
        ("make<«class T»>(«int n»)", "make", "make"),
        ("operator()(«int a»)", "operator()", "operator()"),
        ("operator()()", "operator()", "operator()()"),
        ("name(|)", "name", "name"),
        ("f(1, «x»)", "f", "f"),
        ("return «x»;", "return", "return"),
        ("word", "word", "word"),
        ("«all»", "all", "all"),
    ] {
        let insert = insert_of(marked);
        assert_eq!((insert.name(), insert.shown()), (name, shown), "{marked}");
    }
    // Of an item that is no snippet, all.
    let plain = Insert {
        stops: Box::default(),
        ..insert_of("format!(x)")
    };
    assert_eq!((plain.name(), plain.shown()), ("format!(x)", "format!(x)"));
}

#[test]
fn a_call_goes_in_with_its_first_argument_selected() {
    let mut editor = at("x.ad|;");
    open(
        &mut editor,
        false,
        vec![item("add", "add(«int a», «int b»)")],
    )
    .unwrap();
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "x.add(int a, int b);");
    assert_eq!(selected(&editor), "int a");
    editor.snippet_next();
    assert_eq!(selected(&editor), "int b");
    // With no arguments, the cursor is after it, with nothing to fill in.
    let mut editor = at("x.cl|;");
    open(&mut editor, false, vec![item("clear", "clear()")]).unwrap();
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "x.clear();");
    assert_eq!(editor.window().selections.primary().cursor, 9);
    assert!(!editor.snippet_filling());
}

#[test]
fn a_call_is_one_step_to_undo_with_its_line_added_above() {
    let mut editor = at("int i;\nad|;");
    let mut call = item("add", "add(«int a»)");
    call.extra = vec![(0..0, "#include <add>\n".into())];
    open(&mut editor, false, vec![call]).unwrap();
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "#include <add>\nint i;\nadd(int a);");
    assert_eq!(selected(&editor), "int a");
    editor.undo().unwrap();
    assert_eq!(text(&editor), "int i;\nad;");
    assert!(!editor.snippet_filling());
}

#[test]
fn a_line_that_comes_after_the_call_leaves_its_argument_selected() {
    let mut editor = at("int i;\nad|;");
    // As a server that follows it has it, so that the edits since a revision are kept.
    let id = editor.window().buffer();
    editor.buffer_mut(id).unwrap().set_followed(true);
    open(&mut editor, false, vec![item("add", "add(«int a»)")]).unwrap();
    assert_eq!(editor.take_completion_resolve(), Some((1, 0)));
    let revision = editor.ask_at().revision;
    editor.completion_popup_insert().unwrap();
    let extra = vec![(0..0, "#include <add>\n".to_owned())];
    assert!(editor.completion_resolved((1, 0), revision, extra));
    assert_eq!(text(&editor), "#include <add>\nint i;\nadd(int a);");
    assert_eq!(selected(&editor), "int a");
    assert!(editor.window().selections.mark_active().is_active());
}

#[test]
fn the_name_alone_goes_in_before_an_opener_and_at_several_cursors() {
    for (marked, after) in [
        ("ad|(1, 2);", "add(1, 2);"),
        ("ad| (1);", "add(int a) (1);"),
        ("ad| ad|", "add add"),
    ] {
        let mut editor = at(marked);
        open(&mut editor, false, vec![item("add", "add(«int a»)")]).unwrap();
        editor.completion_popup_insert().unwrap();
        assert_eq!(text(&editor), after, "{marked}");
    }
    let mut editor = at("ma|<int>(1)");
    open(&mut editor, false, vec![item("make", "make<«T»>(«n»)")]).unwrap();
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "make<int>(1)");
}

#[test]
fn a_call_inside_a_stop_goes_in_by_its_name_and_the_first_goes_on() {
    let mut editor = at("ad|");
    open(
        &mut editor,
        false,
        vec![item("add", "add(«int a», «int b»)")],
    )
    .unwrap();
    editor.completion_popup_insert().unwrap();
    let id = editor.window().buffer();
    let typed = Replacement {
        range: 4..9,
        text: "tw",
    };
    editor.apply_edits(id, &[typed]).unwrap();
    open(&mut editor, false, vec![item("twice", "twice(«int x»)")]).unwrap();
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "add(twice, int b)");
    // One with nothing to fill in goes in whole.
    open(&mut editor, true, vec![item("twice", "twice()")]).unwrap();
    assert_eq!(text(&editor), "add(twice(), int b)");
    editor.snippet_next();
    assert_eq!(selected(&editor), "int b");
}

/// `add(int a, int b)` with its first argument typed as `word`, and `items` offered there.
fn typed_in_a_stop(word: &str, items: Vec<CompletionPopupItem>) -> Editor {
    let mut editor = at("ad|");
    let id = editor.window().buffer();
    editor.buffer_mut(id).unwrap().set_followed(true);
    open(
        &mut editor,
        false,
        vec![item("add", "add(«int a», «int b»)")],
    )
    .unwrap();
    editor.completion_popup_insert().unwrap();
    let typed = Replacement {
        range: 4..9,
        text: word,
    };
    editor.apply_edits(id, &[typed]).unwrap();
    open(&mut editor, false, items).unwrap();
    editor
}

fn plain(name: &str) -> CompletionPopupItem {
    CompletionPopupItem {
        stops: Box::default(),
        ..item(name, name)
    }
}

#[test]
fn in_a_stop_an_item_typed_whole_goes_on_to_the_next_with_no_edit() {
    let mut editor = typed_in_a_stop("int", vec![plain("int"), plain("int8_t")]);
    let mark = editor.current().1.undo_mark();
    editor.completion_popup_insert_or_next().unwrap();
    assert!(editor.completion_popup().is_none());
    assert_eq!(text(&editor), "add(int, int b)");
    assert_eq!(selected(&editor), "int b");
    assert_eq!(editor.current().1.undo_mark(), mark, "nothing to undo");
    // Inserting it, as `RET` does, stays in the stop.
    let mut editor = typed_in_a_stop("int", vec![plain("int"), plain("int8_t")]);
    editor.completion_popup_insert().unwrap();
    assert_eq!(selected(&editor), "");
    assert!(editor.snippet_filling());
}

#[test]
fn an_item_that_changes_something_goes_in_and_the_cursor_stays() {
    // Another row, a longer word, a call to put in and a line to add.
    let mut line = plain("int");
    line.extra = vec![(0..0, "use a;\n".into())];
    for (word, items, moves, after) in [
        (
            "int",
            vec![plain("int"), plain("int8_t")],
            1,
            "add(int8_t, int b)",
        ),
        (
            "in",
            vec![plain("int"), plain("int8_t")],
            0,
            "add(int, int b)",
        ),
        (
            "int",
            vec![item("int", "int()"), plain("int8_t")],
            0,
            "add(int(), int b)",
        ),
    ] {
        let mut editor = typed_in_a_stop(word, items);
        editor.completion_popup_move(moves);
        editor.completion_popup_insert_or_next().unwrap();
        assert_eq!(text(&editor), after);
        assert_eq!(selected(&editor), "", "{after}: still in the first");
    }
    let mut editor = typed_in_a_stop("int", vec![line, plain("int8_t")]);
    editor.completion_popup_insert_or_next().unwrap();
    assert_eq!(text(&editor), "use a;\nadd(int, int b)");
    // With nothing being filled in, it is an insert as any.
    let mut editor = at("int|");
    open(&mut editor, false, vec![plain("int"), plain("int8_t")]).unwrap();
    editor.completion_popup_insert_or_next().unwrap();
    assert_eq!(text(&editor), "int");
    assert!(editor.completion_popup().is_none());
}

#[test]
fn a_line_that_comes_after_going_on_is_still_added() {
    let mut editor = typed_in_a_stop("int", vec![plain("int"), plain("int8_t")]);
    assert_eq!(editor.take_completion_resolve(), Some((1, 0)));
    let revision = editor.ask_at().revision;
    editor.completion_popup_insert_or_next().unwrap();
    let extra = vec![(0..0, "use a;\n".to_owned())];
    assert!(editor.completion_resolved((1, 0), revision, extra));
    assert_eq!(text(&editor), "use a;\nadd(int, int b)");
    assert_eq!(selected(&editor), "int b", "where the cursor went");
}

#[test]
fn a_word_typed_whole_opens_no_popup_and_c_m_i_puts_in_its_call() {
    let call = || vec![item("clear", "clear()")];
    let mut editor = at("clear|");
    assert_eq!(open(&mut editor, false, call()), Err(Some("Sole match")));
    assert_eq!(open(&mut editor, true, call()), Ok(()));
    assert_eq!(text(&editor), "clear()");
    assert!(editor.completion_popup().is_none());
    // With no more to put in, it is the sole match as before.
    let mut editor = at("clear|");
    let name = || vec![item("clear", "clear")];
    assert_eq!(open(&mut editor, true, name()), Err(Some("Sole match")));
}

#[test]
fn the_common_prefix_is_of_the_names() {
    let mut editor = at("pu|");
    let puts = vec![
        item("put", "put(«int a»)"),
        item("put", "put(«int a», «int b»)"),
        item("putc", "putc(«int c»)"),
    ];
    open(&mut editor, true, puts).unwrap();
    assert_eq!(text(&editor), "put");
    assert_eq!(editor.completion_popup().unwrap().len(), 3);
}

#[test]
fn off_the_first_row_the_name_shows_and_goes_in_by_another_key() {
    let mut editor = at("a|");
    let rows = || {
        vec![
            item("abc", "abc"),
            item("add", "add(«int a»)"),
            item("all", "all()"),
        ]
    };
    open(&mut editor, false, rows()).unwrap();
    editor.completion_popup_move(1);
    assert_eq!(editor.completion_preview().unwrap().text(), "add");
    editor.commit_completion_preview();
    assert_eq!(text(&editor), "add");
    assert!(!editor.snippet_filling());
    // Of one with nothing to fill in, the whole.
    let mut editor = at("a|");
    open(&mut editor, false, rows()).unwrap();
    editor.completion_popup_move(2);
    assert_eq!(editor.completion_preview().unwrap().text(), "all()");
    // The popup's own key puts in the call.
    editor.completion_popup_move(-1);
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "add(int a)");
    assert_eq!(selected(&editor), "int a");
}
