//! Which dialect of SQL a buffer is in (ADR 0348): the one chosen for it by hand, else the one its
//! file's name and the person's configuration give.
//!
//! Must not depend on: `command` or `keymap`, or the file system.

use super::Editor;
use crate::buffer::{Buffer, BufferId, Mode, SqlDialect, SqlDialects};

impl Editor {
    /// Takes the dialects the configuration gives.
    pub fn set_sql_dialects(&mut self, dialects: SqlDialects) {
        self.sql_dialects = dialects;
    }

    /// The dialect of `buffer`, or none if nothing says one, or it is not in SQL.
    pub fn sql_dialect(&self, buffer: &Buffer) -> Option<SqlDialect> {
        if buffer.mode() != Mode::Sql {
            return None;
        }
        buffer
            .chosen_dialect
            .unwrap_or_else(|| self.sql_dialects.of(buffer.path()))
    }

    /// Chooses `dialect`, or none, for the buffer `id` alone, whatever its name and the
    /// configuration say, for as long as it lives. Returns false if it is not in SQL.
    pub fn choose_sql_dialect(&mut self, id: BufferId, dialect: Option<SqlDialect>) -> bool {
        let Some(buffer) = self.buffer_mut(id) else {
            return false;
        };
        let sql = buffer.mode() == Mode::Sql;
        if sql {
            buffer.chosen_dialect = Some(dialect);
        }
        sql
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn a_dialect_chosen_by_hand_wins_even_none() {
        let mut buffer = Buffer::visiting(PathBuf::from("/p/a.pgsql"));
        assert!(buffer.set_mode(Mode::Sql));
        let mut editor = Editor::with_buffer(buffer);
        let id = editor.current().0.buffer();
        let dialect = |editor: &Editor| editor.sql_dialect(editor.current().1);
        assert_eq!(dialect(&editor), Some(SqlDialect::Postgres));
        assert!(editor.choose_sql_dialect(id, Some(SqlDialect::Sqlite)));
        assert_eq!(dialect(&editor), Some(SqlDialect::Sqlite));
        editor.set_sql_dialects(SqlDialects {
            default: Some(SqlDialect::MySql),
            projects: Vec::new(),
        });
        assert!(editor.choose_sql_dialect(id, None));
        assert_eq!(dialect(&editor), None);
    }

    #[test]
    fn the_modeline_shows_the_dialect_after_the_mode() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a", ""));
        editor.set_view_size(crate::window::ViewSize::new(5, 60));
        let id = editor.current().0.buffer();
        assert!(editor.set_buffer_mode(id, Mode::Sql));
        let mut status = crate::editor::Status::default();
        editor.status_into(editor.window().id(), &mut status);
        assert!(status.modeline().contains("SQL"), "{}", status.modeline());
        assert!(!status.modeline().contains("SQL["), "{}", status.modeline());
        assert!(editor.choose_sql_dialect(id, Some(SqlDialect::Postgres)));
        editor.status_into(editor.window().id(), &mut status);
        assert!(
            status.modeline().contains("SQL[postgres]"),
            "{}",
            status.modeline()
        );
    }

    #[test]
    fn only_a_buffer_in_sql_has_a_dialect() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a", ""));
        editor.set_sql_dialects(SqlDialects {
            default: Some(SqlDialect::MySql),
            projects: Vec::new(),
        });
        let id = editor.current().0.buffer();
        assert_eq!(editor.sql_dialect(editor.current().1), None);
        assert!(!editor.choose_sql_dialect(id, Some(SqlDialect::Sqlite)));
        assert!(editor.set_buffer_mode(id, Mode::Sql));
        assert_eq!(
            editor.sql_dialect(editor.current().1),
            Some(SqlDialect::MySql)
        );
    }
}
