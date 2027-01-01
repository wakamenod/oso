//! Tests of an item that ends with a `;` where one stands already (ADR 0379): it goes in without its own,
//! at each cursor by itself, and its preview shows that.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use super::tests::{at, item, open, plain, selected, template, text};

/// A call that gives nothing back brings its `;` from some servers, also where one is there.
#[test]
fn a_semicolon_that_is_there_is_not_put_in_again() {
    for (marked, text_of, after, stop) in [
        ("fi|;", "fill(«int a»);", "fill(int a);", "int a"),
        ("fi|", "fill(«int a»);", "fill(int a);", "int a"),
        ("fi| ;", "fill(«int a»);", "fill(int a); ;", "int a"),
        ("fi|;", "fill();", "fill();", ""),
        // Two are a sign of their own, and a lone one is all of the item.
        ("fi|;", "fill;;", "fill;;;", ""),
        ("fi|;", ";", ";;", ""),
    ] {
        let mut editor = at(marked);
        open(&mut editor, false, vec![item("fill", text_of)]).unwrap();
        editor.completion_popup_insert().unwrap();
        assert_eq!(text(&editor), after, "{marked} {text_of}");
        assert_eq!(selected(&editor), stop, "{marked} {text_of}");
    }
    // The cursor goes before the one that is there, as with a call that has none.
    let mut editor = at("fi|;");
    open(&mut editor, false, vec![item("fill", "fill(«int a»);")]).unwrap();
    editor.completion_popup_insert().unwrap();
    assert!(editor.snippet_next());
    assert_eq!(editor.window().selections.primary().cursor, 11);
    assert!(!editor.snippet_filling());
    editor.undo().unwrap();
    assert_eq!(text(&editor), "fi;");
}

#[test]
fn each_cursor_has_its_own_semicolon_looked_at() {
    for mark in ["fill(«int a»);", "fill();", "do {\n«x»;\n} while (1);"] {
        let mut editor = at("  fi|;\nfi|\n  fi|;");
        let mut row = template(mark);
        row.label = "fill".into();
        open(&mut editor, false, vec![row]).unwrap();
        editor.completion_popup_insert().unwrap();
        let now = text(&editor);
        assert!(!now.contains(";;"), "{now}");
        assert_eq!(now.matches(");").count(), 3, "{now}");
    }
}

#[test]
fn the_person_s_own_keeps_its_semicolon_and_a_preview_shows_what_goes_in() {
    let mut own = item("fill", "fill();");
    own.own = true;
    let mut editor = at("fi|;");
    open(&mut editor, false, vec![own]).unwrap();
    editor.completion_popup_insert().unwrap();
    assert_eq!(text(&editor), "fill();;");
    let mut editor = at("fi|;");
    let rows = vec![plain("fi1"), item("fill", "fill();")];
    open(&mut editor, false, rows).unwrap();
    editor.completion_popup_move(1);
    assert_eq!(editor.completion_preview().unwrap().text(), "fill()");
    editor.commit_completion_preview();
    assert_eq!(text(&editor), "fill();");
}
