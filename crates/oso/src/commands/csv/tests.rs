//! Tests of the commands for CSV (ADR 0384).
//!
//! Must not depend on: `bindings`; these run the commands through the registry.

use oso_core::command::{Args, Ctx, ExecuteError, Invocation};
use oso_core::csv::{Form, Separator};
use oso_core::editor::Editor;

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
