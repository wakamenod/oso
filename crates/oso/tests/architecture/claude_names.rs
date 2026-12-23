//! Which files may name the module of Claude's driver, `sessions::driver::claude` (ADR 0341,
//! step 2e): the rows and the state read the events every driver gives, and only the files listed
//! here still take a type of Claude's own. The list only shrinks.
//!
//! Must not depend on: the file system or the other checks; it sees only paths and tokens.
//!
//! - A path that goes through a module `claude`, by any prefix, in a group or under another name,
//!   names it. No other module of the tree is called so.
//! - The driver's own files may, and so may tests, which make lines for its reader to read: files
//!   under a `tests` directory or whose name ends in `tests.rs`, and test items.
//! - A type that comes on through a file that may name it is not seen: a method's result, or a
//!   child module's `use super::*`. What is listed is where Claude's types come in.

use crate::lexer::{Tok, Token, test_item_lines, tokenize};
use crate::parallel;

/// The driver's own files.
const DRIVER: &str = "crates/oso/src/sessions/driver/claude";

/// The files that may still name it, in order. It may only shrink: a file that no longer names it
/// must go, and adding one needs the author's word and an ADR.
const ALLOWED: &[&str] = &[
    "crates/oso/src/app/sessions/hosting/native/adopt.rs",
    "crates/oso/src/app/sessions/hosting/native/control.rs",
    "crates/oso/src/app/sessions/hosting/native/interrupting.rs",
    "crates/oso/src/app/sessions/hosting/native/mode.rs",
    "crates/oso/src/app/sessions/hosting/native/permissions.rs",
    "crates/oso/src/app/sessions/hosting/native/permissions/orchestrator.rs",
    "crates/oso/src/app/sessions/hosting/native/permissions/stdio.rs",
    "crates/oso/src/app/sessions/hosting/native/pictures.rs",
    "crates/oso/src/app/sessions/hosting/native/remote.rs",
    "crates/oso/src/app/sessions/hosting/native/remote/again.rs",
    "crates/oso/src/app/sessions/hosting/native/sent_files.rs",
    "crates/oso/src/app/sessions/hosting/native/slash.rs",
    "crates/oso/src/app/sessions/hosting/native/status.rs",
    "crates/oso/src/app/sessions/hosting/native/suggesting.rs",
    "crates/oso/src/app/sessions/hosting/native/usage_view.rs",
    "crates/oso/src/sessions/driver/event.rs",
    "crates/oso/src/sessions/native/choice.rs",
    "crates/oso/src/sessions/native/control.rs",
    "crates/oso/src/sessions/native/interrupt.rs",
    "crates/oso/src/sessions/native/mode.rs",
    "crates/oso/src/sessions/native/past.rs",
    "crates/oso/src/sessions/native/remote.rs",
    "crates/oso/src/sessions/native/render/pictures.rs",
    "crates/oso/src/sessions/native/request.rs",
    "crates/oso/src/sessions/native/request/body.rs",
    "crates/oso/src/sessions/native/request/input.rs",
    "crates/oso/src/sessions/native/request/questions.rs",
    "crates/oso/src/sessions/native/rows/calls.rs",
    "crates/oso/src/sessions/native/rows/past.rs",
    "crates/oso/src/sessions/native/side.rs",
    "crates/oso/src/sessions/native/slash.rs",
    "crates/oso/src/sessions/native/status.rs",
    "crates/oso/src/sessions/native/usage.rs",
    "crates/oso/src/sessions/past.rs",
    "crates/oso/src/sessions/start/connect.rs",
    "crates/oso/src/sessions/stream.rs",
    "crates/oso/src/sessions/stream/host.rs",
    "crates/oso/src/sessions/stream/host/replay.rs",
    "crates/oso/src/sessions/stream/kept.rs",
    "crates/oso/src/sessions/stream/read.rs",
    "crates/oso/src/sessions/stream/write.rs",
    "crates/oso/src/sessions/usage_probe.rs",
    "crates/oso/src/sessions/usage_view.rs",
];

/// What is wrong with `files`, given as paths and sources: a file outside `allowed` that names
/// Claude's driver, or one of `allowed` that does not.
fn found(files: &[(String, String)], allowed: &[&str]) -> Vec<String> {
    let mut problems = Vec::new();
    let named = parallel::map(files, |(at, src)| {
        if may(at) {
            Vec::new()
        } else {
            lines(&tokenize(src))
        }
    });
    for ((at, _), lines) in files.iter().zip(&named) {
        if !allowed.contains(&at.as_str()) {
            problems.extend(lines.iter().map(|line| {
                format!(
                    "{at}:{line}: names Claude's driver; read what every driver gives, in \
                     sessions::driver::event (ADR 0341)"
                )
            }));
        }
    }
    for listed in allowed {
        let names =
            (files.iter().zip(&named)).any(|((at, _), lines)| at == listed && !lines.is_empty());
        if !names {
            problems.push(format!(
                "{listed} no longer names Claude's driver: take it off the list in \
                 crates/oso/tests/architecture/claude_names.rs"
            ));
        }
    }
    problems
}

/// What is wrong with `files`, against the list.
pub fn problems(files: &[(String, String)]) -> Vec<String> {
    found(files, ALLOWED)
}

/// Whether `at` may name the driver unlisted: its own file, or a test's.
fn may(at: &str) -> bool {
    at == format!("{DRIVER}.rs")
        || at.starts_with(&format!("{DRIVER}/"))
        || at.ends_with("tests.rs")
        || at
            .split('/')
            .any(|part| part == "tests" || part.ends_with("_tests"))
}

/// The lines outside test items where a path goes through `claude`, or a `use` brings it in.
fn lines(tokens: &[Token]) -> Vec<usize> {
    let tests = test_item_lines(tokens);
    let separates = |at: Option<usize>| {
        at.and_then(|at| tokens.get(at))
            .is_some_and(|token| token.tok == Tok::PathSep)
    };
    let mut in_use = false;
    let mut lines = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        if token.is_ident("use") {
            in_use = true;
        } else if token.is_punct(';') {
            in_use = false;
        }
        let names = token.is_ident("claude")
            && (in_use || separates(at.checked_sub(1)) || separates(Some(at + 1)));
        if names
            && !tests
                .iter()
                .any(|(from, to)| (*from..=*to).contains(&token.line))
        {
            lines.push(token.line);
        }
    }
    lines.dedup();
    lines
}

#[cfg(test)]
mod tests {
    use super::found;

    const ROWS: &str = "crates/oso/src/sessions/native/rows.rs";

    fn check(at: &str, src: &str, allowed: &[&str]) -> Vec<String> {
        found(&[(at.to_owned(), src.to_owned())], allowed)
    }

    #[test]
    fn a_file_that_is_not_listed_may_not_name_the_driver() {
        for src in [
            "use crate::sessions::driver::claude::wire::Own;",
            "use super::driver::claude;",
            "use crate::sessions::driver::{claude::wire::Own, event::Event};",
            "use super::claude as other;",
            "use crate::sessions::driver::{event::Event, claude as other};",
            "fn f() { crate::sessions::driver::claude::wire::parse(b\"\"); }",
        ] {
            let found = check(ROWS, src, &[]);
            assert_eq!(found.len(), 1, "{src}: {found:?}");
            assert!(found[0].starts_with(&format!("{ROWS}:1: ")), "{found:?}");
            assert_eq!(check(ROWS, src, &[ROWS]), Vec::<String>::new(), "{src}");
        }
    }

    #[test]
    fn the_driver_tests_and_other_words_may() {
        let named = "use crate::sessions::driver::claude::wire::parse;";
        for at in [
            "crates/oso/src/sessions/driver/claude.rs",
            "crates/oso/src/sessions/driver/claude/wire.rs",
            "crates/oso/src/sessions/native/tests.rs",
            "crates/oso/src/sessions/native/fuzz_tests.rs",
            "crates/oso/src/sessions/native/tests/peer.rs",
            "crates/oso/src/app/sessions/hosting/native/before_tests/reader.rs",
        ] {
            assert_eq!(check(at, named, &[]), Vec::<String>::new(), "{at}");
        }
        let test = format!("fn f() {{}}\n#[cfg(test)]\nmod tests {{\n    {named}\n}}");
        assert_eq!(check(ROWS, &test, &[]), Vec::<String>::new());
        let words = "// driver::claude\nlet claude = \"driver::claude\"; use driver::event::Event; run(claude);";
        assert_eq!(check(ROWS, words, &[]), Vec::<String>::new());
    }

    #[test]
    fn a_listed_file_that_no_longer_names_it_must_go() {
        let found = check(ROWS, "use crate::sessions::driver::event::Event;", &[ROWS]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("take it off the list"), "{found:?}");
        assert_eq!(super::found(&[], &[ROWS]).len(), 1);
    }
}
