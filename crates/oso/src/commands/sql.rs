//! The command that says which SQL a buffer holds (ADR 0348).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state and
//! does not know its keys.

use std::sync::Arc;

use oso_core::buffer::SqlDialect;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::complete::Candidate;

/// The list `sql-set-dialect` completes over, which the host gives the editor once.
pub const DIALECTS_LIST: &str = "sql-dialects";

/// The answer that chooses no dialect.
const NONE: &str = "none";

/// The rows of [`DIALECTS_LIST`]: each dialect, and none.
pub fn dialect_rows() -> Arc<[Candidate]> {
    let dialects = SqlDialect::ALL.into_iter().map(|dialect| {
        let product = match dialect {
            SqlDialect::Postgres => "PostgreSQL",
            SqlDialect::MySql => "MySQL",
            SqlDialect::MariaDb => "MariaDB",
            SqlDialect::Sqlite => "SQLite",
        };
        Candidate::new(dialect.name(), "", product)
    });
    let none = Candidate::new(NONE, "", "What every dialect takes");
    dialects.chain([none]).collect()
}

/// The commands for SQL.
pub const COMMANDS: &[Command] = &[Command {
    name: "sql-set-dialect",
    doc: "Say which dialect of SQL the current buffer holds: `postgres`, `mysql`, `mariadb`, `sqlite` or `none`.\n\nIt holds for this buffer alone, until the buffer is killed, over what the file's extension and `[sql]` in the configuration say. The header shows it, as `SQL[postgres]`.",
    args: ArgSpec::Listed {
        list: DIALECTS_LIST,
        prompt: "SQL dialect: ",
        history: "sql-dialect",
    },
    reach: Reach::Look,
    run: set_dialect,
    state: None,
}];

fn set_dialect(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let name = ctx.answer().unwrap_or_default();
    let dialect = SqlDialect::named(name);
    if dialect.is_none() && name != NONE {
        return Err(CommandError::new("No such dialect of SQL"));
    }
    let said = format!("SQL dialect: {name}");
    let id = ctx.editor.window().buffer();
    if !ctx.editor.choose_sql_dialect(id, dialect) {
        return Err(CommandError::new("This buffer is not in SQL mode"));
    }
    ctx.editor.done(said);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests;
