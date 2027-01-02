//! Tests of the commands for CSV (ADR 0384).
//!
//! Must not depend on: `bindings`; these run the commands through the registry.

use oso_core::buffer::Replacement;
use oso_core::command::{Args, Ctx, ExecuteError, Invocation};
use oso_core::csv::{Form, Separator};
use oso_core::editor::Editor;
use oso_core::window::Screen;

use crate::commands::messages::kept_messages;
use crate::commands::registry;
use crate::commands::tests::{editor, run};

fn choose(editor: &mut Editor, name: &str) -> Result<(), String> {
    let registry = registry();
    let id = registry.lookup("csv-set-separator").unwrap();
    let invocation = Invocation {
        answer: Some(name),
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(editor, invocation);
    registry
        .execute(id, &mut ctx, Args::NONE)
        .map_err(|e| match e {
            ExecuteError::Failed { error, .. } => error.message().to_owned(),
            other => panic!("{other}"),
        })
}

fn columns(editor: &Editor) -> Option<Form> {
    editor.current().1.columns()
}

#[test]
fn every_row_is_a_choice_and_none_reads_no_columns() {
    let mut editor = editor("a;b\n1;2\n");
    assert_eq!(run(&mut editor, "csv-mode", Args::NONE).0, Ok(()));
    let guessed = columns(&editor).map(|form| form.separator);
    assert_eq!(guessed, Some(Separator::Semicolon));
    let rows = super::separator_rows();
    assert_eq!(rows.len(), Separator::ALL.len() + 1);
    for row in rows.iter() {
        assert_eq!(choose(&mut editor, row.text()), Ok(()));
        let chosen = columns(&editor).map(|form| form.separator);
        assert_eq!(chosen, Separator::named(row.text()));
        let said = format!("Separator: {}", row.text());
        assert_eq!(kept_messages(&editor).last(), Some(&said));
    }
    assert_eq!(columns(&editor), None);
    assert_eq!(
        choose(&mut editor, "colon"),
        Err("No such separator".to_owned())
    );
    assert_eq!(editor.current().1.text().to_string(), "a;b\n1;2\n");
}

#[test]
fn the_first_row_names_the_columns_or_not() {
    let mut editor = editor("a,b\n1,2\n");
    let _ = run(&mut editor, "csv-mode", Args::NONE);
    for header in [false, true] {
        assert_eq!(run(&mut editor, "csv-toggle-header", Args::NONE).0, Ok(()));
        assert_eq!(columns(&editor).map(|form| form.header), Some(header));
    }
}

#[test]
fn another_mode_refuses_both() {
    let mut editor = editor("a,b\n");
    let refused = Err("This buffer is not in CSV mode".to_owned());
    assert_eq!(choose(&mut editor, "tab"), refused);
    assert_eq!(run(&mut editor, "csv-toggle-header", Args::NONE).0, refused);
}

fn cursor(editor: &Editor) -> usize {
    editor.window().selections.primary().cursor
}

#[test]
fn moving_by_fields_stops_at_the_ends_and_says_so() {
    let mut editor = editor("a,b\n\"1\",2\n");
    let _ = run(&mut editor, "csv-mode", Args::NONE);
    let mut reached = Vec::new();
    for _ in 0..3 {
        assert_eq!(run(&mut editor, "csv-next-field", Args::NONE).0, Ok(()));
        reached.push(cursor(&editor));
    }
    assert_eq!(reached, [2, 5, 8]);
    let ended = Err("No field after this one".to_owned());
    assert_eq!(run(&mut editor, "csv-next-field", Args::NONE).0, ended);
    assert_eq!(cursor(&editor), 8);
    let back = Args::numeric(3);
    assert_eq!(run(&mut editor, "csv-previous-field", back).0, Ok(()));
    assert_eq!(cursor(&editor), 0);
    let ended = Err("No field before this one".to_owned());
    assert_eq!(run(&mut editor, "csv-previous-field", Args::NONE).0, ended);
    assert_eq!(editor.current().1.text().to_string(), "a,b\n\"1\",2\n");
}

#[test]
fn with_no_columns_tab_indents_as_elsewhere() {
    let mut editor = editor("memo\n");
    let _ = run(&mut editor, "csv-mode", Args::NONE);
    assert_eq!(run(&mut editor, "csv-next-field", Args::NONE).0, Ok(()));
    let text = editor.current().1.text().to_string();
    assert!(text.ends_with("memo\n") && text.len() > 5, "{text:?}");
}

#[test]
fn a_copied_column_has_a_line_a_value() {
    let mut editor = editor("n,name\n1,\"a, b\"\n2,c\n");
    let _ = run(&mut editor, "csv-mode", Args::NONE);
    let _ = run(&mut editor, "csv-next-field", Args::NONE);
    assert_eq!(run(&mut editor, "csv-copy-column", Args::NONE).0, Ok(()));
    let copied = editor
        .kill_ring()
        .get(0)
        .map(|entry| entry.joined().to_string());
    assert_eq!(copied.as_deref(), Some("a, b\nc\n"));
    let said = "Copied 2 values of column 2".to_owned();
    assert_eq!(kept_messages(&editor).last(), Some(&said));
}

#[test]
fn the_table_goes_off_and_on_and_says_why_it_cannot() {
    let mut editor = editor("a,b\n1,2\n");
    let _ = run(&mut editor, "csv-mode", Args::NONE);
    assert!(editor.current().1.shows_table(), "on by itself");
    for shows in [false, true] {
        assert_eq!(run(&mut editor, "csv-toggle-table", Args::NONE).0, Ok(()));
        assert_eq!(editor.current().1.shows_table(), shows);
    }
    let id = editor.window().buffer();
    editor.set_wraps(id, true);
    let wraps = Err("Long lines wrap here, and a table's do not".to_owned());
    assert_eq!(run(&mut editor, "csv-toggle-table", Args::NONE).0, wraps);
    editor.set_wraps(id, false);
    assert_eq!(choose(&mut editor, "none"), Ok(()));
    let none = Err("This buffer is read in no columns".to_owned());
    assert_eq!(run(&mut editor, "csv-toggle-table", Args::NONE).0, none);
}

/// `next-line` keeps to the column as the table shows it.
#[test]
fn next_line_goes_down_a_column() {
    let text = "name,n\nlonger,12\nx,3\n";
    let mut editor = editor(text);
    let _ = run(&mut editor, "csv-mode", Args::NONE);
    editor.line_up_tables();
    let _ = run(&mut editor, "csv-next-field", Args::numeric(3));
    assert_eq!(cursor(&editor), text.find("12").unwrap());
    let _ = run(&mut editor, "forward-char", Args::NONE);
    assert_eq!(run(&mut editor, "next-line", Args::NONE).0, Ok(()));
    assert_eq!(cursor(&editor), text.find("3\n").unwrap());
    let _ = run(&mut editor, "csv-toggle-table", Args::NONE);
}

/// At a field that is cut it opens and cuts it, and elsewhere it breaks the line.
#[test]
fn the_field_at_point_opens_or_the_line_breaks() {
    let text = format!("name,n\n{},12\n", "x".repeat(60));
    let mut editor = editor(&text);
    let _ = run(&mut editor, "csv-mode", Args::NONE);
    let _ = run(&mut editor, "csv-next-field", Args::numeric(2));
    for open in [true, false] {
        assert_eq!(run(&mut editor, "csv-toggle-field", Args::NONE).0, Ok(()));
        editor.line_up_tables();
        let id = editor.tiled().0.id();
        assert_eq!(editor.field_box(id, &mut Screen::default()).is_some(), open);
    }
    assert_eq!(editor.current().1.text().to_string(), text);
    let _ = run(&mut editor, "csv-next-field", Args::NONE);
    assert_eq!(run(&mut editor, "csv-toggle-field", Args::NONE).0, Ok(()));
    let broken = text.replace(",12", ",\n12");
    assert_eq!(editor.current().1.text().to_string(), broken);
}

/// A field's value opened, changed and written back by the commands, each told by what it says.
#[test]
fn a_field_s_value_is_edited_in_a_buffer_of_its_own() {
    let mut editor = editor("a,b\n1,tea\n");
    let refused = Err("Not in a field of a table".to_owned());
    assert_eq!(run(&mut editor, "csv-edit-field", Args::NONE).0, refused);
    let _ = run(&mut editor, "csv-mode", Args::NONE);
    let _ = run(&mut editor, "csv-next-field", Args::numeric(3));
    let table = editor.window().buffer();
    assert_eq!(run(&mut editor, "csv-edit-field", Args::NONE).0, Ok(()));
    assert_eq!(editor.field_source(editor.window().buffer()), Some(table));
    let id = editor.window().buffer();
    let put = Replacement {
        range: 0..0,
        text: "green, ",
    };
    editor.apply_edits(id, &[put]).unwrap();
    assert_eq!(run(&mut editor, "csv-field-save", Args::NONE).0, Ok(()));
    let said = "Value written back into its field".to_owned();
    assert_eq!(kept_messages(&editor).last(), Some(&said));
    assert_eq!(run(&mut editor, "csv-field-exit", Args::NONE).0, Ok(()));
    assert_eq!(editor.window().buffer(), table);
    assert_eq!(
        editor.current().1.text().to_string(),
        "a,b\n1,\"green, tea\"\n"
    );
    assert_eq!(run(&mut editor, "csv-edit-field", Args::NONE).0, Ok(()));
    assert_eq!(run(&mut editor, "csv-field-abort", Args::NONE).0, Ok(()));
    let none = Err("Not a field's buffer".to_owned());
    assert_eq!(run(&mut editor, "csv-field-exit", Args::NONE).0, none);
}

/// Runs `csv-filter` with `words` as its answer.
fn filter(editor: &mut Editor, words: &str) -> Result<(), String> {
    let registry = registry();
    let invocation = Invocation {
        answer: Some(words),
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(editor, invocation);
    let id = registry.lookup("csv-filter").unwrap();
    let ran = registry.execute(id, &mut ctx, Args::NONE);
    ran.map_err(|e| match e {
        ExecuteError::Failed { error, .. } => error.message().to_owned(),
        other => panic!("{other}"),
    })
}

/// Makes the lists that were asked for, as the host does.
fn list(editor: &mut Editor) {
    for (list, ask) in editor.take_list_asks() {
        if let Some(ask) = ask {
            editor.rows_listed(list, ask.run(&|| false));
        }
    }
}

#[test]
fn rows_are_sorted_and_filtered_in_a_list_that_leads_back() {
    let mut editor = editor("n,m\n3,x\n1,y\n2,x\n");
    assert_eq!(run(&mut editor, "csv-mode", Args::NONE).0, Ok(()));
    let table = editor.window().buffer();
    assert_eq!(run(&mut editor, "csv-sort", Args::NONE).0, Ok(()));
    list(&mut editor);
    let text = |editor: &Editor| editor.current().1.text().to_string();
    assert_eq!(text(&editor), "n,m\n1,y\n2,x\n3,x\n");
    let there = "A list is read as its table is: say so there, and then g here";
    assert_eq!(choose(&mut editor, "tab"), Err(there.to_owned()));
    let toggled = run(&mut editor, "csv-toggle-header", Args::NONE).0;
    assert_eq!(toggled, Err(there.to_owned()));
    assert_eq!(filter(&mut editor, "m=x"), Ok(()));
    list(&mut editor);
    assert_eq!(text(&editor), "n,m\n2,x\n3,x\n");
    assert_eq!(run(&mut editor, "csv-list-again", Args::NONE).0, Ok(()));
    // C-g stops what is at work, and the list stays as it is.
    assert_eq!(run(&mut editor, "keyboard-quit", Args::NONE).0, Ok(()));
    assert!(editor.take_list_asks().last().unwrap().1.is_none());
    assert_eq!(run(&mut editor, "csv-list-visit", Args::NONE).0, Ok(()));
    assert_eq!(editor.window().buffer(), table);
    let said = Err("Not in a list of a table's rows".to_owned());
    assert_eq!(run(&mut editor, "csv-list-again", Args::NONE).0, said);
    assert_eq!(
        filter(&mut editor, " "),
        Err("No words to look for".to_owned())
    );
}
