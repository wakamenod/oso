//! Tests of a snippet at several cursors and with mirrors (ADR 0379, step 4b): a copy at each
//! cursor with the word, one argument typed at all of them, the cursors that wait, and the end.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use proptest::prelude::*;

use super::super::CompletionPopupItem;
use super::tests::{at, item, open, template, text};
use super::*;
use crate::selection::Selection;

fn call() -> CompletionPopupItem {
    item("add", "add(«int a», «int b»)")
}

/// The text with a `|` at each cursor, and `[` where the region of one starts.
fn shown(editor: &Editor) -> String {
    let mut text = text(editor);
    let selections = &editor.window().selections;
    let shown = selections.mark_active().is_active();
    for selection in selections.as_slice().iter().rev() {
        text.insert(selection.cursor, '|');
        if shown && !selection.range().is_empty() {
            text.insert(selection.range().start, '[');
        }
    }
    text
}

/// Types `typed` at every cursor, over its region if one shows, as the command does.
fn write(editor: &mut Editor, typed: &str) {
    let shown = editor.window().selections.mark_active().is_active();
    let edits: Vec<_> = (editor.window().selections.iter())
        .map(|selection| Replacement {
            range: if shown {
                selection.range()
            } else {
                selection.cursor..selection.cursor
            },
            text: typed,
        })
        .collect();
    let id = editor.window().buffer();
    editor.apply_edits(id, &edits).unwrap();
    editor.follow_snippet();
}

fn put_in(marked: &str, item: CompletionPopupItem) -> Editor {
    let mut editor = at(marked);
    open(&mut editor, false, vec![item]).unwrap();
    editor.completion_popup_insert().unwrap();
    editor
}

/// A server's range may start before the word, as at an element's `<`.
#[test]
fn what_an_item_replaces_before_the_word_goes_at_each_cursor() {
    let element = |range| CompletionPopupItem {
        range: Some(range),
        filter: Some("<item".into()),
        ..item("item", "<item>«x»</item>")
    };
    for (marked, after) in [
        ("<it|\n  <it|", "<item>[x|</item>\n  <item>[x|</item>"),
        // None there, so only the word.
        ("<it|\nit|", "<item>[x|</item>\n<item>[x|</item>"),
        ("<it|\n-it|", "<item>[x|</item>\n-<item>[x|</item>"),
    ] {
        assert_eq!(shown(&put_in(marked, element(0..3))), after, "{marked}");
    }
}

#[test]
fn a_call_at_each_cursor_is_filled_in_at_once() {
    let mut editor = put_in("ad|;\n  ad|;", call());
    assert_eq!(
        shown(&editor),
        "add([int a|, int b);\n  add([int a|, int b);"
    );
    write(&mut editor, "1");
    assert_eq!(shown(&editor), "add(1|, int b);\n  add(1|, int b);");
    assert!(editor.snippet_next());
    assert_eq!(shown(&editor), "add(1, [int b|);\n  add(1, [int b|);");
    write(&mut editor, "22");
    assert!(editor.snippet_previous());
    assert_eq!(shown(&editor), "add([1|, 22);\n  add([1|, 22);");
    editor.snippet_next();
    assert!(editor.snippet_next());
    assert_eq!(shown(&editor), "add(1, 22)|;\n  add(1, 22)|;");
    assert!(!editor.snippet_filling());
}

#[test]
fn a_typed_closer_steps_out_of_every_copy() {
    let mut editor = put_in("ad|;\nad|;", item("add", "add(«a»)"));
    write(&mut editor, "1");
    assert_eq!(editor.type_paired(')'), Ok(true));
    editor.follow_snippet();
    assert_eq!(shown(&editor), "add(1)|;\nadd(1)|;");
    assert!(!editor.snippet_filling());
}

#[test]
fn a_cursor_with_another_word_waits_and_comes_back_at_the_end() {
    for by_key in [false, true] {
        let mut editor = put_in("ad|;\nx|;\nad|;", item("add", "add(«a»)"));
        assert_eq!(shown(&editor), "add([a|);\nx;\nadd([a|);");
        write(&mut editor, "12");
        assert_eq!(shown(&editor), "add(12|);\nx;\nadd(12|);");
        if by_key {
            editor.type_paired(')').unwrap();
            editor.follow_snippet();
        } else {
            editor.snippet_next();
        }
        assert_eq!(shown(&editor), "add(12)|;\nx|;\nadd(12)|;", "{by_key}");
    }
}

#[test]
fn c_g_leaves_a_cursor_in_each_copy_and_puts_back_those_that_waited() {
    let mut editor = put_in("ad|;\nx|;\nad|;", item("add", "add(«a»)"));
    assert!(editor.snippet_quit());
    assert_eq!(shown(&editor), "add(a|);\nx|;\nadd(a|);");
    // Mirrors are one person's cursor.
    let mut editor = put_in("fo|", mirrored());
    assert!(editor.snippet_quit());
    assert_eq!(shown(&editor), "for (i|; i; i++)");
}

#[test]
fn cursors_that_leave_drop_their_copies_and_those_that_waited_stay_away() {
    let mut editor = put_in("ad|;\nx|;\nad|;", item("add", "add(«a», «b»)"));
    let only = editor.window().selections.as_slice()[1].cursor;
    editor.current_mut().0.selections = SelectionSet::new(only);
    editor.follow_snippet();
    assert!(editor.snippet_filling(), "the copy it is in goes on");
    editor.snippet_next();
    assert_eq!(shown(&editor), "add(a, b);\nx;\nadd(a, [b|);");
    editor.current_mut().0.selections = SelectionSet::new(0);
    editor.follow_snippet();
    assert!(!editor.snippet_filling());
    assert_eq!(shown(&editor), "|add(a, b);\nx;\nadd(a, b);");
}

/// `for («i»; «i»; «i»++)`, one stop.
fn mirrored() -> CompletionPopupItem {
    let mut item = item("for", "for («i»; i; i++)");
    item.stops[0] = vec![5..6, 8..9, 11..12];
    item
}

#[test]
fn a_stop_given_more_than_once_is_typed_once() {
    let mut editor = put_in("fo|", mirrored());
    assert_eq!(shown(&editor), "for ([i|; [i|; [i|++)");
    write(&mut editor, "row");
    assert_eq!(shown(&editor), "for (row|; row|; row|++)");
    assert_eq!(
        editor.window().selections.primary().cursor,
        8,
        "the first is the primary"
    );
    editor.snippet_next();
    assert_eq!(shown(&editor), "for (row; row; row++)|", "one cursor again");
    // At two cursors, each copy has its three.
    let mut editor = put_in("fo|\nfo|", mirrored());
    write(&mut editor, "k");
    assert_eq!(shown(&editor), "for (k|; k|; k|++)\nfor (k|; k|; k|++)");
    editor.snippet_next();
    assert_eq!(shown(&editor), "for (k; k; k++)|\nfor (k; k; k++)|");
}

#[test]
fn a_call_inside_the_calls_goes_in_at_each_and_then_they_go_on() {
    let mut editor = put_in("ad|;\nx|;\nad|;", call());
    write(&mut editor, "tw");
    open(&mut editor, false, vec![item("twice", "twice(«x»)")]).unwrap();
    editor.completion_popup_insert().unwrap();
    let line = "add(twice([x|), int b);";
    assert_eq!(shown(&editor), format!("{line}\nx;\n{line}"));
    editor.snippet_next();
    let line = "add(twice(x)|, int b);";
    assert_eq!(shown(&editor), format!("{line}\nx;\n{line}"));
    editor.snippet_next();
    let line = "add(twice(x), [int b|);";
    assert_eq!(shown(&editor), format!("{line}\nx;\n{line}"));
    editor.snippet_next();
    let line = "add(twice(x), int b)|;";
    assert_eq!(shown(&editor), format!("{line}\nx|;\n{line}"));
}

#[test]
fn each_copy_s_lines_are_indented_as_its_own_line() {
    let mut inner = template("while («a») {\n|\n}");
    let mut stops = inner.stops.into_vec();
    stops.pop();
    inner.stops = stops.into();
    let mut editor = put_in("int f() {\n    wh|\n}\n    wh|\n", inner);
    assert_eq!(
        shown(&editor),
        "int f() {\n    while ([a|) {\n\n    }\n}\n    while ([a|) {\n\n    }\n"
    );
    editor.snippet_next();
    let after = text(&editor);
    assert!(after.contains("{\n        \n    }\n}"), "{after}");
    let cursors = editor.window().selections.len();
    assert_eq!(cursors, 2, "at each body: {after}");
    editor.undo().unwrap();
    editor.undo().unwrap();
    assert_eq!(text(&editor), "int f() {\n    wh\n}\n    wh\n");
}

#[test]
fn the_name_goes_in_alone_where_one_cursor_has_an_opener_or_there_are_too_many() {
    assert_eq!(shown(&put_in("ad|;\nad|(1);", call())), "add|;\nadd|(1);");
    // The bound is 16 000 places: 1000 cursors with 15 arguments and an end each.
    let many = |arguments: usize| {
        let arguments: Vec<_> = (0..arguments).map(|n| format!("«a{n}»")).collect();
        item("add", &format!("add({})", arguments.join(", ")))
    };
    let cursors = "ad|\n".repeat(1000);
    let editor = put_in(&cursors, many(15));
    assert!(editor.snippet_filling(), "at the bound");
    assert_eq!(editor.window().selections.len(), 1000);
    let editor = put_in(&cursors, many(16));
    assert!(!editor.snippet_filling(), "past it");
    assert!(text(&editor).starts_with("add\nadd\n"));
    // Three mirrors take three cursors each, and a window has 1000 at most.
    let editor = put_in(&"fo|\n".repeat(333), mirrored());
    assert_eq!(editor.window().selections.len(), 999);
    let editor = put_in(&"fo|\n".repeat(334), mirrored());
    assert_eq!(editor.window().selections.len(), 334);
    assert!(!editor.snippet_filling());
}

#[test]
fn an_edit_that_cuts_one_copy_leaves_the_others() {
    let mut editor = put_in("ad|;\nad|;", call());
    let id = editor.window().buffer();
    let cut = Replacement {
        range: 0..6,
        text: "",
    };
    editor.apply_edits(id, &[cut]).unwrap();
    editor.follow_snippet();
    assert!(editor.snippet_next());
    let cursors = editor.window().selections.len();
    assert_eq!(cursors, 1, "{}", shown(&editor));
    assert!(shown(&editor).ends_with("add(int a, [int b|);"));
    editor.snippet_next();
    assert_eq!(editor.window().selections.len(), 2, "its cursor came back");
}

#[test]
fn undoing_the_calls_gives_back_the_words_and_the_cursors() {
    let mut editor = put_in("ad|;\nx|;\nad|;", call());
    editor.undo().unwrap();
    editor.follow_snippet();
    assert_eq!(shown(&editor), "ad|;\nx|;\nad|;");
    assert!(!editor.snippet_filling());
}

#[test]
fn an_item_typed_whole_at_every_cursor_goes_on() {
    let mut editor = put_in("ad|;\nad|;", call());
    write(&mut editor, "count");
    let mut plain = item("count", "count");
    plain.stops = Box::default();
    open(&mut editor, true, vec![plain, item("counts", "counts")]).unwrap();
    editor.completion_popup_insert_or_next().unwrap();
    assert_eq!(shown(&editor), "add(count, [int b|);\nadd(count, [int b|);");
}

#[test]
fn the_primary_stays_in_its_copy() {
    let mut editor = at("ad|;\nad|;");
    let cursors: Vec<Selection> = editor.window().selections.iter().copied().collect();
    editor.current_mut().0.selections = SelectionSet::from_parts(cursors, 1).unwrap();
    open(&mut editor, false, vec![call()]).unwrap();
    editor.completion_popup_insert().unwrap();
    for stop in 0..3 {
        assert_eq!(editor.window().selections.primary_index(), 1, "{stop}");
        editor.snippet_next();
    }
}

proptest! {
    /// Whatever is typed, deleted and gone through, every copy reads the same, and so do all places
    /// of a stop; a cursor that got none comes back once at the end.
    #[test]
    fn copies_and_mirrors_stay_alike(
        parts in prop::collection::vec((0usize..3, "[a-c]{0,2}", "[-+ ]{1,2}"), 1..6),
        cursors in 1usize..4,
        waits in any::<bool>(),
        keys in prop::collection::vec(prop_oneof![
            4 => Just('t'), 2 => Just('T'), 2 => Just('d'), 3 => Just('n'), 2 => Just('p'),
        ], 0..24),
    ) {
        // Each part is a place of one of three stops, a stop's text that of its first place.
        let mut texts: [Option<String>; 3] = Default::default();
        let (mut whole, mut stops) = (String::from("name "), [vec![], vec![], vec![]]);
        for (stop, text, after) in &parts {
            let text = texts[*stop].get_or_insert_with(|| text.clone());
            stops[*stop].push(whole.len()..whole.len() + text.len());
            whole.push_str(text);
            whole.push_str(after);
        }
        whole.push('.');
        let mut stops: Vec<_> = stops.into_iter().filter(|places| !places.is_empty()).collect();
        let places: usize = stops.iter().map(Vec::len).sum();
        prop_assert_eq!(places, parts.len());
        stops.push(std::iter::once(whole.len()..whole.len()).collect());
        let snippet = CompletionPopupItem { text: whole.into(), stops: stops.into(), ..item("name", "") };
        let mut marked = "na|\n".repeat(cursors);
        if waits {
            marked.push_str("other|\n");
        }
        let mut editor = put_in(&marked, snippet);
        let mut ended = false;
        for key in keys {
            match key {
                't' => write(&mut editor, "x"),
                'T' => write(&mut editor, "yz"),
                'd' => write(&mut editor, ""),
                'n' => assert!(editor.snippet_next()),
                _ => assert!(editor.snippet_previous()),
            }
            let after = text(&editor);
            let lines: Vec<&str> = after.lines().collect();
            prop_assert!(lines[..cursors].iter().all(|line| *line == lines[0]), "{after}");
            if let Some(filling) = editor.servers.filling.last() {
                prop_assert_eq!(filling.current().len() % cursors, 0);
                let current: Vec<_> = filling.current().into_iter().map(|at| after[at].to_owned()).collect();
                prop_assert!(current.iter().all(|one| *one == current[0]), "{:?} in {}", current, after);
                prop_assert_eq!(editor.window().selections.len(), current.len());
            } else {
                ended = true;
                break;
            }
        }
        if ended {
            prop_assert_eq!(editor.window().selections.len(), cursors + usize::from(waits));
        }
    }
}
