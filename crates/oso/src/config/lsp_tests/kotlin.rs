//! Tests of Kotlin's server in the built-in table.
//!
//! Must not depend on: the file system, as the tests beside it.

use oso_lsp::protocol::ClassText;

use super::*;

/// ADR 0359, step 5b: `PATH`'s alone, never the project's, told to share no data, and importing only
/// when oso asks.
#[test]
fn kotlin_lsp_is_path_s_alone_and_shares_no_data() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let kotlin = lsp.for_mode(Mode::Kotlin).unwrap();
    assert_eq!(kotlin.name, "kotlin-lsp");
    assert_eq!(
        kotlin.command,
        ["kotlin-lsp", "--stdio", "--data-sharing=none"]
    );
    assert!(kotlin.in_project.is_empty());
    assert_eq!(kotlin.also_in, super::super::lsp::AlsoIn::Nowhere);
    assert_eq!(
        kotlin.env,
        ["GRADLE_USER_HOME", "GRADLE_HOME", "XDG_CACHE_HOME"],
        "not JAVA_HOME"
    );
    assert_eq!(kotlin.options, None);
    assert!(kotlin.watches && !kotlin.settings_by_section);
    assert_eq!(kotlin.shows_classes, Some(ClassText::Decompile));
    assert_eq!(kotlin.keeps_data, Some(crate::config::Keeps::KotlinLsp));
    assert_eq!(kotlin.imports_by, Some(oso_lsp::server::Import::Reload));
}
