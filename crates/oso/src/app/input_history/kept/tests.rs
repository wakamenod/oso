//! The lists of histories against the commands that read, and what of an answer may be kept.
//!
//! Must not depend on: the disk or the window.

use oso_core::command::ArgSpec;

use super::*;
use crate::commands;

/// The histories that `spec`'s prompts record in. Each spec is named, so that a new one is
/// judged here. A replace's are `query-replace` and `query-replace-regexp`, which the dispatcher
/// names.
fn histories(spec: ArgSpec) -> Vec<&'static str> {
    match spec {
        ArgSpec::DirectoryAndTextOnPrefix {
            choice,
            directory_history,
            history,
            ..
        } => (choice.map(|choice| choice.history).into_iter())
            .chain([directory_history, history])
            .collect(),
        ArgSpec::ListedAndNoteUnlessRegion {
            history,
            note_history,
            ..
        } => vec![history, note_history],
        ArgSpec::Number { history, .. }
        | ArgSpec::Line { history, .. }
        | ArgSpec::Text { history, .. }
        | ArgSpec::TextOnPrefix { history, .. }
        | ArgSpec::BranchAndBaseOnPrefix { history, .. }
        | ArgSpec::Command { history, .. }
        | ArgSpec::CommandName { history, .. }
        | ArgSpec::Theme { history, .. }
        | ArgSpec::Listed { history, .. }
        | ArgSpec::ListedOnPrefix { history, .. }
        | ArgSpec::Project { history, .. }
        | ArgSpec::Buffer { history, .. }
        | ArgSpec::RecentFile { history, .. }
        | ArgSpec::File { history, .. }
        | ArgSpec::Directory { history, .. }
        | ArgSpec::Target { history, .. }
        | ArgSpec::ProjectFile { history }
        | ArgSpec::ProjectSearch { history }
        | ArgSpec::BufferLines { history }
        | ArgSpec::ConversationSearch { history }
        | ArgSpec::Menu { history, .. }
        | ArgSpec::NewName { history } => vec![history],
        ArgSpec::None
        | ArgSpec::Count
        | ArgSpec::Passphrase { .. }
        | ArgSpec::Date { .. }
        | ArgSpec::Mark { .. }
        | ArgSpec::Definitions { .. }
        | ArgSpec::Diagnostics { .. }
        | ArgSpec::Xref
        | ArgSpec::CodeAction
        | ArgSpec::Key
        | ArgSpec::CountAndClipboard
        | ArgSpec::CountAndChar { .. }
        | ArgSpec::KillEntry { .. }
        | ArgSpec::PastPrompt { .. }
        | ArgSpec::Replace { .. }
        | ArgSpec::ReplaceSearched { .. } => Vec::new(),
    }
}

/// Every name of both lists.
fn listed() -> Vec<&'static str> {
    (KEPT.iter().map(|(_, names)| names))
        .chain(NOT_KEPT.iter().map(|(_, names)| names))
        .flat_map(|names| names.iter().copied())
        .collect()
}

/// A history a command reads is in one of the lists: whether it is kept is decided, not missed.
/// Those of the host's own prompts are not seen here, and are not kept unless listed.
#[test]
fn every_history_a_command_reads_is_in_one_list() {
    let listed = listed();
    let mut once = std::collections::HashSet::new();
    for name in &listed {
        assert!(once.insert(name), "{name:?} is listed twice");
    }
    let registry = commands::registry();
    let mut read = 0;
    for (_, command) in registry.iter() {
        for history in histories(command.args) {
            read += 1;
            // A project's files have a history for each root, which is kept.
            let named = history == "project-file" || listed.contains(&history);
            assert!(named, "{}: is {history:?} kept? kept.rs says", command.name);
        }
    }
    assert!(read > 100, "{read}");
}

#[test]
fn a_history_no_list_has_is_not_kept() {
    for name in [
        "new-history",
        "",
        "shell-command",
        "isearch",
        "project-file",
        "project-files:/w",
    ] {
        assert!(!may_be_kept(name, "ls"), "{name:?}");
    }
    assert!(may_be_kept("command", "find-file"));
}

#[test]
fn a_text_that_is_empty_too_long_or_holds_control_characters_is_not_kept() {
    let longest = "x".repeat(MAX_ENTRY_BYTES);
    assert!(may_be_kept("apropos", &longest));
    for text in ["", "a\nb", "a\u{7f}", &format!("{longest}x")] {
        assert!(!may_be_kept("apropos", text));
    }
    assert!(!may_be_kept("project-file:/w\n", "a.rs"));
}

#[cfg(unix)]
#[test]
fn a_place_is_a_whole_path_with_no_secret_name_and_no_address() {
    for (name, text) in [
        ("file", "/w/notes.md"),
        ("recent-file", "~/notes.md"),
        ("project", "~/src/oso"),
        ("project-file:/w", "src/main.rs"),
        ("buffer", "~/notes.md"),
        ("buffer", "main.rs<src>"),
    ] {
        assert!(may_be_kept(name, text), "{name} {text}");
    }
    for (name, text) in [
        ("file", "hunter2"),
        ("file", "/w/https://person:token@host/x"),
        ("file", "/w/.env"),
        ("file", "/w/prod.tfvars~"),
        ("recent-file", "~/.ssh/config"),
        ("project", "~/.aws"),
        ("project-file:/w", "deploy/server.pem"),
        ("project-file:/home/a/.ssh", "config"),
        ("project-file:w", "src/main.rs"),
        ("buffer", "~/.netrc"),
        ("buffer", ".env<work>"),
        ("buffer", "id_ed25519"),
    ] {
        assert!(!may_be_kept(name, text), "{name} {text}");
    }
}

#[cfg(unix)]
#[test]
fn a_places_path_is_from_the_home_directory_or_the_projects_root() {
    let home = Path::new("/home/a");
    let of = |name, text| place(name, text, Some(home));
    assert_eq!(of("file", "~/a.md"), Some("/home/a/a.md".into()));
    assert_eq!(of("file", "/w/a.md"), Some("/w/a.md".into()));
    assert_eq!(
        of("project-file:/w", "src/a.rs"),
        Some("/w/src/a.rs".into())
    );
    assert_eq!(of("file", "a.md"), None);
    assert_eq!(place("file", "~/a.md", None), None);
}
