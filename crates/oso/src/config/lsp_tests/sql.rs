//! Tests of SQL's server in the built-in table.
//!
//! Must not depend on: the file system, as the tests beside it.

use super::*;

/// ADR 0348, step 5: `PATH`'s, then `~/.local/bin`'s, never the project's, with nothing of the
/// environment, and keywords kept as written unless the person says otherwise.
#[test]
fn sql_language_server_is_never_the_project_s_and_keeps_keywords() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let sql = lsp.for_mode(Mode::Sql).unwrap();
    assert_eq!(sql.name, "sql-language-server");
    assert_eq!(sql.command, ["sql-language-server", "--stdio"]);
    assert!(sql.in_project.is_empty() && sql.env.is_empty());
    assert_eq!(sql.also_in, super::super::lsp::AlsoIn::LocalBin);
    assert_eq!(sql.section.as_deref(), Some("sqlLanguageServer"));
    assert_eq!(
        sql.options,
        Some(json!({"format": {"keywordCase": "preserve"}}))
    );
    assert!(sql.watches);

    let (lsp, said) =
        parsed("[lsp.servers.sql-language-server.options.format]\nkeywordCase = \"upper\"\n");
    assert!(said.is_empty());
    assert_eq!(
        lsp.for_mode(Mode::Sql).unwrap().options,
        Some(json!({"format": {"keywordCase": "upper"}}))
    );

    // A server of the person's takes the mode, one that connects to a database too.
    let (lsp, said) = parsed(
        "[lsp.servers.postgres]\nmodes = [\"sql\"]\ncommand = [\"postgres-language-server\", \"lsp-proxy\"]\n",
    );
    assert!(said.is_empty());
    assert_eq!(lsp.for_mode(Mode::Sql).unwrap().name, "postgres");
}
