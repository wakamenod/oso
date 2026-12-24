//! Tests of `sql-set-dialect` (ADR 0348).
//!
//! Must not depend on: `bindings`; these run the command through the registry.

use oso_core::buffer::{Mode, SqlDialect};
use oso_core::command::{Args, Ctx, ExecuteError, Invocation};
use oso_core::editor::Editor;

use crate::commands::messages::kept_messages;
use crate::commands::registry;
use crate::commands::tests::{editor, run};

fn choose(editor: &mut Editor, name: &str) -> Result<(), String> {
    let registry = registry();
    let id = registry.lookup("sql-set-dialect").unwrap();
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

fn dialect(editor: &Editor) -> Option<SqlDialect> {
    editor.sql_dialect(editor.current().1)
}

#[test]
fn every_row_is_a_choice_and_the_last_is_none() {
    let mut editor = editor("select 1;\n");
    assert_eq!(run(&mut editor, "sql-mode", Args::NONE).0, Ok(()));
    assert_eq!(editor.current().1.mode(), Mode::Sql);
    let rows = super::dialect_rows();
    assert_eq!(rows.len(), SqlDialect::ALL.len() + 1);
    for row in rows.iter() {
        assert_eq!(choose(&mut editor, row.text()), Ok(()));
        assert_eq!(dialect(&editor), SqlDialect::named(row.text()));
        let said = format!("SQL dialect: {}", row.text());
        assert_eq!(kept_messages(&editor).last(), Some(&said));
    }
    assert_eq!(dialect(&editor), None);
}

#[test]
fn another_name_or_another_mode_changes_nothing() {
    let mut editor = editor("x\n");
    let refused = Err("This buffer is not in SQL mode".to_owned());
    assert_eq!(choose(&mut editor, "sqlite"), refused);
    let _ = run(&mut editor, "sql-mode", Args::NONE);
    assert_eq!(dialect(&editor), None);
    assert_eq!(choose(&mut editor, "sqlite"), Ok(()));
    for name in ["", "oracle", "SQLite"] {
        assert_eq!(
            choose(&mut editor, name),
            Err("No such dialect of SQL".to_owned()),
            "{name}"
        );
    }
    assert_eq!(dialect(&editor), Some(SqlDialect::Sqlite));
}
