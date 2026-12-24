//! SQL's server in the running app (ADR 0348): told each document's dialect, told again when it
//! changes, and what is shown of another program of its name, which ends at once.
//!
//! Must not depend on: a `sql-language-server` installed; the fake server stands in for it.

use std::path::Path;

use serde_json::json;

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{fake_as, lsp_log_with, modeline_has};
use super::starts::{project, record_line};

/// The app visiting `file`, the project at `root` trusted.
fn visiting(scratch: &Scratch, config: &Path, root: &Path, file: &Path) -> App {
    let record = scratch.write("conf/trusted-projects", record_line(root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(file, scratch.path(), config, &[]);
    app.wait_until_ready();
    app
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_sql_server_is_told_the_dialect_and_again_when_it_changes() {
    let scratch = Scratch::new("sql-dialect");
    set_mode(scratch.path(), 0o700);
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
        }}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = fake_as(&scratch, "sql-language-server", &rules);
    let by_name = scratch.write("proj-sql/a.pgsql", b"SELECT 1;\n");
    let plain = scratch.write("proj-sql/b.sql", b"SELECT 2;\n");
    let root = project(&scratch, "proj-sql", &[]);
    let mut app = visiting(&scratch, &config, &root, &by_name);
    lsp_log_with(&mut app, "a.pgsql", "stderr: language postgres ", 1);
    app.open_file(&plain);
    lsp_log_with(&mut app, "b.sql", "stderr: language sql ", 1);

    app.send_keys(&format!(
        "M-x {} RET {} RET",
        super::typing("sql-set-dialect"),
        super::typing("mysql")
    ));
    let log = lsp_log_with(&mut app, "b.sql", "stderr: language mysql ", 1);
    // The one buffer alone, closed before it opened again.
    assert_eq!(log.matches("stderr: closed ").count(), 1, "{log}");
    assert_eq!(log.matches("stderr: language ").count(), 3, "{log}");
    let closed = log.find("stderr: closed ").unwrap();
    assert!(
        closed < log.find("stderr: language mysql ").unwrap(),
        "{log}"
    );
    assert!(
        log[closed..].lines().next().unwrap().ends_with("/b.sql"),
        "{log}"
    );
}

/// A stand-in for the older `sql-language-server`, which wants a command before its options: the
/// real one was not tried.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn another_program_of_the_sql_server_s_name_that_ends_at_once_is_said() {
    let scratch = Scratch::new("sql-other");
    set_mode(scratch.path(), 0o700);
    let program = scratch.write(
        "conf/sql-language-server",
        b"#!/bin/sh\necho 'made up: name a command first' >&2\nexit 1\n",
    );
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&program, 0o755);
    let toml = format!("[lsp.servers.sql-language-server]\ncommand = [{program:?}, \"--stdio\"]\n");
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&config, 0o644);
    let file = scratch.write("proj-sql/a.sql", b"SELECT 1;\n");
    let root = project(&scratch, "proj-sql", &[]);
    let mut app = visiting(&scratch, &config, &root, &file);
    modeline_has(&mut app, "the server stopped", "proj-sql  lsp!  ");
    let echo = app.state()["echo"].as_str().unwrap_or_default().to_owned();
    assert!(
        echo.starts_with("sql-language-server: stopped after crashing 3 times"),
        "{echo}"
    );
    let log = lsp_log_with(&mut app, "a.sql", "] crashed: ", 3);
    assert!(log.contains("made up: name a command first"), "{log}");
}
