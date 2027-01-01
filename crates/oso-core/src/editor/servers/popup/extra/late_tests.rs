//! Tests of an item's other edits that come once more was typed (ADR 0379): made as a step of their own
//! where they are apart from what changed, with the cursors, the arguments and an open list as they
//! were, and else not made, with a word of it; and of an item that goes in while another's are awaited.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use std::ops::Range;

use proptest::prelude::*;

use super::super::insert::tests::{at, item, open, plain, selected, text};
use super::super::{CompletionPopupAnswer, CompletionPopupItem};
use super::{NOT_ASKED, NOT_MADE};
use crate::buffer::Replacement;
use crate::editor::Editor;
use crate::editor::edit_tests::edit;
use crate::selection::{Selection, SelectionSet};

const LINE: &str = "use a;\n";

/// `item` put in at `marked`, its resolve asked for, and the revision that was in.
fn put_in(marked: &str, item: CompletionPopupItem) -> (Editor, u64) {
    let mut editor = at(marked);
    let id = editor.window().buffer();
    editor.buffer_mut(id).unwrap().set_followed(true);
    open(&mut editor, false, vec![item]).unwrap();
    assert_eq!(editor.take_completion_resolve(), Some((1, 0)));
    let revision = editor.ask_at().revision;
    command(&mut editor, |editor| {
        editor.completion_popup_insert().unwrap();
    });
    (editor, revision)
}

fn call() -> CompletionPopupItem {
    item("add", "add(«int a», «int b»)")
}

/// Runs `does` as the dispatcher runs a command.
fn command(editor: &mut Editor, does: impl FnOnce(&mut Editor)) {
    editor.begin_undo_group();
    does(editor);
    editor.end_undo_group();
    editor.follow_snippet();
    editor.follow_completion_popup();
}

/// Types `typed` at every cursor, over its region if one shows; `\x08` deletes the character before.
fn write(editor: &mut Editor, typed: &str) {
    for c in typed.chars() {
        command(editor, |editor| {
            editor.allow_undo_join();
            let selections = &editor.window().selections;
            let shown = selections.mark_active().is_active();
            let typed = c.to_string();
            let edits: Vec<Replacement<'_>> = (selections.iter())
                .map(|one| match (shown, c) {
                    (true, '\x08') => edit(one.range(), ""),
                    (true, _) => edit(one.range(), &typed),
                    (false, '\x08') => edit(one.cursor.saturating_sub(1)..one.cursor, ""),
                    (false, _) => edit(one.cursor..one.cursor, &typed),
                })
                .collect();
            let id = editor.window().buffer();
            editor.apply_edits(id, &edits).unwrap();
        });
    }
}

fn late(editor: &mut Editor, revision: u64, range: Range<usize>, text: &str) -> bool {
    editor.completion_resolved((1, 0), revision, vec![(range, text.to_owned())])
}

fn cursors(editor: &Editor) -> Vec<usize> {
    let cursors = editor.window().selections.iter();
    cursors.map(|selection| selection.cursor).collect()
}

#[test]
fn a_line_that_comes_once_an_argument_is_typed_is_a_step_of_its_own() {
    let (mut editor, revision) = put_in("int i;\nad|;", call());
    write(&mut editor, "12");
    assert!(late(&mut editor, revision, 0..0, LINE));
    assert_eq!(text(&editor), "use a;\nint i;\nadd(12, int b);");
    assert_eq!(cursors(&editor), [20], "after the 2");
    // Typing goes on in the argument, and then to the next.
    write(&mut editor, "3");
    assert!(editor.snippet_next());
    assert_eq!(selected(&editor), "int b");
    assert_eq!(text(&editor), "use a;\nint i;\nadd(123, int b);");
    for before in [
        "use a;\nint i;\nadd(12, int b);",
        "int i;\nadd(12, int b);",
        "int i;\nadd(int a, int b);",
        "int i;\nad;",
    ] {
        editor.undo().unwrap();
        assert_eq!(text(&editor), before);
    }
    for after in [
        "int i;\nadd(int a, int b);",
        "int i;\nadd(12, int b);",
        "use a;\nint i;\nadd(12, int b);",
    ] {
        editor.redo().unwrap();
        assert_eq!(text(&editor), after);
    }
}

#[test]
fn it_goes_in_below_too_and_once_the_call_is_filled_in() {
    let (mut editor, revision) = put_in("ad|;\nint i;\n", call());
    write(&mut editor, "1");
    editor.snippet_next();
    write(&mut editor, "2");
    editor.snippet_next();
    assert!(!editor.snippet_filling());
    write(&mut editor, "+x");
    // In the text it was asked in, `ad;`, where `int i;` starts.
    assert!(late(&mut editor, revision, 4..4, LINE));
    assert_eq!(text(&editor), "add(1, 2)+x;\nuse a;\nint i;\n");
    assert_eq!(cursors(&editor), [11]);
}

#[test]
fn with_several_cursors_it_goes_in_once_and_they_stay_in_their_copies() {
    let (mut editor, revision) = put_in("int i;\nad|;\nad|;", call());
    write(&mut editor, "1");
    assert!(late(&mut editor, revision, 0..0, LINE));
    assert_eq!(
        text(&editor),
        "use a;\nint i;\nadd(1, int b);\nadd(1, int b);"
    );
    write(&mut editor, "2");
    editor.snippet_next();
    write(&mut editor, "3");
    assert_eq!(text(&editor), "use a;\nint i;\nadd(12, 3);\nadd(12, 3);");
}

#[test]
fn what_touches_the_call_or_what_changed_since_is_not_made_and_said() {
    // Where the word was, at its start and its end, and around it; then a line changed since.
    for (range, changes) in [
        (9..9, false),
        (7..7, false),
        (0..9, false),
        (0..0, true),
        (0..6, true),
    ] {
        let (mut editor, revision) = put_in("int i;\nad|;", call());
        write(&mut editor, "1");
        if changes {
            let id = editor.window().buffer();
            editor.apply_edits(id, &[edit(0..3, "long")]).unwrap();
        }
        let before = (text(&editor), cursors(&editor));
        assert!(
            !late(&mut editor, revision, range.clone(), LINE),
            "{range:?}"
        );
        assert_eq!((text(&editor), cursors(&editor)), before, "{range:?}");
        assert_eq!(editor.echo_text(), NOT_MADE, "{range:?}");
    }
    // Of two, neither goes in where one cannot.
    let (mut editor, revision) = put_in("int i;\nad|;", call());
    write(&mut editor, "1");
    let both = vec![(0..0, LINE.to_owned()), (9..9, "x".to_owned())];
    assert!(!editor.completion_resolved((1, 0), revision, both));
    assert_eq!(text(&editor), "int i;\nadd(1, int b);");
}

#[test]
fn after_an_undo_it_is_not_made() {
    // The call undone, and something else typed: nothing needs the line.
    let (mut editor, revision) = put_in("int i;\nad|;", call());
    write(&mut editor, "1");
    editor.undo().unwrap();
    editor.undo().unwrap();
    write(&mut editor, "x");
    assert_eq!(text(&editor), "int i;\nadx;");
    assert!(!late(&mut editor, revision, 0..0, LINE));
    // What was typed undone in part: the line would take its redo.
    let (mut editor, revision) = put_in("int i;\nad|;", call());
    write(&mut editor, "1");
    editor.snippet_next();
    write(&mut editor, "2");
    editor.undo().unwrap();
    assert!(!late(&mut editor, revision, 0..0, LINE));
    editor.redo().unwrap();
    assert_eq!(text(&editor), "int i;\nadd(1, 2);");
}

#[test]
fn it_is_not_made_with_another_buffer_in_front() {
    let (mut editor, revision) = put_in("int i;\nad|;", call());
    write(&mut editor, "1");
    let id = editor.window().buffer();
    let other = editor.add_buffer(crate::buffer::Buffer::from_text("b.c", "x"));
    editor.show(other);
    assert!(!late(&mut editor, revision, 0..0, LINE));
    assert_eq!(editor.echo_text(), NOT_MADE);
    let there = editor.buffer(id).unwrap().text().to_string();
    assert_eq!(there, "int i;\nadd(1, int b);");
}

#[test]
fn a_list_open_over_the_argument_stays_and_so_does_the_row_moved_to() {
    let (mut editor, revision) = put_in("int i;\nad|;", call());
    write(&mut editor, "in");
    let answer = CompletionPopupAnswer {
        serial: 2,
        incomplete: false,
        invoked: false,
        at: editor.ask_at(),
        revision: editor.ask_at().revision,
        items: vec![plain("int"), plain("int8_t")],
    };
    editor.open_completion_popup(answer).unwrap();
    editor.completion_popup_move(1);
    assert!(late(&mut editor, revision, 0..0, LINE));
    editor.follow_completion_popup();
    assert!(editor.completion_preview().is_some());
    assert!(!editor.completion_popup_tab_goes_on(), "the person moved");
    editor.completion_popup_insert_or_next().unwrap();
    assert_eq!(text(&editor), "use a;\nint i;\nadd(int8_t, int b);");
}

#[test]
fn an_item_put_in_while_another_s_resolve_is_awaited_gets_its_line_too() {
    let (mut editor, revision) = put_in("int i;\nad|;", call());
    let id = editor.window().buffer();
    assert!(editor.completion_resolve_awaited(id));
    write(&mut editor, "tw");
    let at = editor.ask_at();
    let answer = CompletionPopupAnswer {
        serial: 2,
        incomplete: false,
        invoked: false,
        at,
        revision: at.revision,
        items: vec![item("twice", "twice(«int x»)")],
    };
    editor.open_completion_popup(answer).unwrap();
    // The host asks for no resolve meanwhile.
    command(&mut editor, |editor| {
        editor.completion_popup_insert().unwrap();
    });
    write(&mut editor, "7");
    assert!(late(&mut editor, revision, 0..0, "use add;\n"));
    assert_eq!(editor.take_completion_resolve(), Some((2, 0)));
    let now = editor.ask_at().revision;
    write(&mut editor, "8");
    let extra = vec![(0..0, "use twice;\n".to_owned())];
    assert!(editor.completion_resolved((2, 0), now, extra));
    assert_eq!(
        text(&editor),
        "use twice;\nuse add;\nint i;\nadd(twice(78), int b);"
    );
    assert!(!editor.completion_resolve_awaited(id));
    editor.snippet_next();
    editor.snippet_next();
    assert_eq!(selected(&editor), "int b");
}

/// The items `items` of a later answer `serial`, where the cursor is.
fn open_later(editor: &mut Editor, serial: u64, items: Vec<CompletionPopupItem>) {
    let at = editor.ask_at();
    let answer = CompletionPopupAnswer {
        serial,
        incomplete: false,
        invoked: false,
        at,
        revision: at.revision,
        items,
    };
    editor.open_completion_popup(answer).unwrap();
}

/// A third item goes in while the second still waits to be asked about, which only the first's answer
/// allows: the second's line is not made, which is said, and keeps nothing waiting.
#[test]
fn a_list_before_an_item_was_asked_about_drops_its_line_and_says_so() {
    let (mut editor, revision) = put_in("int i;\nad|;", call());
    let id = editor.window().buffer();
    for (serial, typed, item) in [
        (2, "tw", item("twice", "twice(«int x»)")),
        (3, "on", item("once", "once(«int y»)")),
    ] {
        write(&mut editor, typed);
        assert_ne!(editor.echo_text(), NOT_ASKED);
        open_later(&mut editor, serial, vec![item]);
        command(&mut editor, |editor| {
            editor.completion_popup_insert().unwrap();
        });
    }
    assert_eq!(editor.echo_text(), NOT_ASKED);
    assert!(late(&mut editor, revision, 0..0, "use add;\n"));
    assert_eq!(editor.take_completion_resolve(), Some((3, 0)));
    let now = editor.ask_at().revision;
    let extra = vec![(0..0, "use once;\n".to_owned())];
    assert!(editor.completion_resolved((3, 0), now, extra));
    assert_eq!(
        text(&editor),
        "use once;\nuse add;\nint i;\nadd(twice(once(int y)), int b);"
    );
    assert!(!editor.completion_resolve_awaited(id), "nothing waits");
}

/// Of a server that resolves nothing the host takes the ask and drops it, so that no list says a word.
#[test]
fn an_item_the_host_asks_no_one_about_is_not_awaited() {
    let mut editor = at("ad|;");
    let id = editor.window().buffer();
    open_later(&mut editor, 1, vec![call()]);
    editor
        .insert_then_resolve(super::super::insert::Part::Whole)
        .unwrap();
    assert!(editor.completion_resolve_awaited(id));
    assert!(editor.take_completion_resolve().is_some());
    editor.completion_unresolved(id);
    assert!(!editor.completion_resolve_awaited(id));
    write(&mut editor, "tw");
    open_later(&mut editor, 2, vec![plain("twice")]);
    assert_ne!(editor.echo_text(), NOT_ASKED);
}

#[test]
fn a_resolve_that_failed_is_awaited_no_more() {
    let (mut editor, revision) = put_in("int i;\nad|;", call());
    let id = editor.window().buffer();
    editor.completion_unresolved(id);
    assert!(!editor.completion_resolve_awaited(id));
    assert!(!late(&mut editor, revision, 0..0, LINE));
    assert_eq!(text(&editor), "int i;\nadd(int a, int b);");
}

proptest! {
    /// Whenever the line comes, the text is the same but for it, and so are the cursors, the region
    /// and where `TAB` goes from there.
    #[test]
    fn whenever_it_comes_all_else_is_as_without_it(
        cursors_at in 1usize..4,
        keys in prop::collection::vec(prop_oneof![
            5 => Just('x'), 2 => Just('\x08'), 3 => Just('n'), 2 => Just('p'), 1 => Just(')'),
        ], 0..16),
        at_key in 0usize..16,
    ) {
        let marked = format!("int i;\n{}", "ad|;\n".repeat(cursors_at));
        let (mut with, revision) = put_in(&marked, call());
        let (mut without, _) = put_in(&marked, call());
        let at_key = at_key.min(keys.len());
        for index in 0..=keys.len() {
            if index == at_key {
                prop_assert!(late(&mut with, revision, 0..0, LINE));
            }
            let Some(key) = keys.get(index) else { break };
            for editor in [&mut with, &mut without] {
                match key {
                    'n' => command(editor, |editor| _ = editor.snippet_next()),
                    'p' => command(editor, |editor| _ = editor.snippet_previous()),
                    key => write(editor, &key.to_string()),
                }
            }
        }
        let moved = |one: &Selection| (
            one.cursor + LINE.len(),
            one.mark.map(|mark| mark + LINE.len()),
        );
        let expected: Vec<_> = without.window().selections.iter().map(moved).collect();
        let now: Vec<_> = (with.window().selections.iter())
            .map(|one| (one.cursor, one.mark))
            .collect();
        prop_assert_eq!(text(&with), format!("{LINE}{}", text(&without)));
        prop_assert_eq!(now, expected);
        prop_assert_eq!(with.snippet_filling(), without.snippet_filling());
        prop_assert_eq!(selected(&with), selected(&without));
    }
}

#[test]
fn at_a_thousand_cursors_it_is_found_apart_or_said() {
    let text_of_all = format!("int i;\n{}", "ad;\n".repeat(1000));
    let places: Vec<Selection> = (0..1000)
        .map(|row| Selection::at(7 + row * 4 + 2))
        .collect();
    let mut editor = at("|");
    let id = editor.window().buffer();
    editor.buffer_mut(id).unwrap().set_followed(true);
    editor.apply_edits(id, &[edit(0..0, &text_of_all)]).unwrap();
    editor.current_mut().0.selections = SelectionSet::from_parts(places, 0).unwrap();
    open(&mut editor, false, vec![call()]).unwrap();
    assert!(editor.take_completion_resolve().is_some());
    let revision = editor.ask_at().revision;
    editor.completion_popup_insert().unwrap();
    write(&mut editor, "1");
    assert!(late(&mut editor, revision, 0..0, LINE));
    assert!(text(&editor).starts_with("use a;\nint i;\nadd(1, int b);\n"));
    assert_eq!(cursors(&editor).len(), 1000);
}
