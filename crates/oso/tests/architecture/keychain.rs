//! Where the person's keychain may be read (ADR 0212): `oso_platform::keychain::generic_password`
//! takes any service, so it could read any generic password the person keeps; only a dist's
//! check for a newer dist reads one, its token's.
//!
//! Must not depend on: the file system or the other checks; it sees only tokens.
//!
//! - `generic_password` is named only where it is defined and in
//!   `oso-browser/src/update/repository.rs`, whose `token_item` reads `TOKEN_SERVICE`'s item
//!   for a dist's check and a dev install's check for the self-built CEF (ADR 0271), and there
//!   once.
//! - `generic_password_account`, which reads an item's account without its password, is named
//!   there once too, for the question about a theme's font (ADR 0377).
//! - The defining module may name it in its tests, and comments are not tokens.

use crate::lexer::tokenize;
use crate::openers::names;
use crate::parallel;

/// Where the reader is defined, which may name it anywhere.
pub const DEFINED: &str = "crates/oso-platform/src/keychain";

/// The reader, and the one file that may call it, once. Adding one needs an ADR.
pub const CALLERS: [(&str, &[&str]); 2] = [
    (
        "generic_password",
        &["crates/oso-browser/src/update/repository.rs"],
    ),
    (
        "generic_password_account",
        &["crates/oso-browser/src/update/repository.rs"],
    ),
];

/// What is wrong with `files`, given as paths and sources: the reader named outside its
/// caller, or named in it other than once, which would also mean the walk missed it.
pub fn problems(files: &[(String, String)]) -> Vec<String> {
    let found = parallel::map(files, |(at, src)| {
        if at.starts_with(DEFINED) {
            return None;
        }
        let tokens = tokenize(src);
        Some(CALLERS.map(|(reader, _)| names(&tokens, reader)))
    });
    let mut problems = Vec::new();
    for (which, (reader, callers)) in CALLERS.iter().enumerate() {
        let mut calls = vec![0; callers.len()];
        for ((at, _), found) in files.iter().zip(&found) {
            let Some(found) = found else {
                continue;
            };
            let lines = &found[which];
            if let Some(index) = callers.iter().position(|caller| at == caller) {
                calls[index] += lines.len();
                continue;
            }
            for line in lines {
                problems.push(format!(
                    "{at}:{line}: only {} may call {reader}, which reads the person's keychain (ADR 0212)",
                    callers.join(" and ")
                ));
            }
        }
        for (caller, calls) in callers.iter().zip(calls) {
            if calls != 1 {
                problems.push(format!(
                    "{caller} must call {reader} once, not {calls} times"
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::problems;

    fn files(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(at, src)| ((*at).to_owned(), (*src).to_owned()))
            .collect()
    }

    const READER: &str = "fn token_item() { keychain::generic_password(TOKEN_SERVICE) }";
    const ACCOUNT: &str = "fn token_repository() { keychain::generic_password_account(S) }";

    #[test]
    fn the_private_repository_module_is_the_one_caller() {
        let both = format!("{READER} {ACCOUNT}");
        let ok = files(&[
            ("crates/oso-browser/src/update/repository.rs", &both),
            (
                "crates/oso-platform/src/keychain.rs",
                "pub fn generic_password() {} #[test] fn t() { generic_password(\"x\"); }",
            ),
            (
                "crates/oso-browser/src/update/whole_tests.rs",
                "// `generic_password` is not called here",
            ),
        ]);
        assert_eq!(problems(&ok), Vec::<String>::new());
    }

    #[test]
    fn another_caller_or_a_second_call_is_refused() {
        let both = format!("{READER} {ACCOUNT}");
        let elsewhere = files(&[
            ("crates/oso-browser/src/update/repository.rs", &both),
            (
                "crates/oso/src/app/sessions.rs",
                "use oso_platform::keychain::generic_password as read;",
            ),
        ]);
        let found = problems(&elsewhere);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("crates/oso/src/app/sessions.rs:1: only crates/oso-browser/src/update/repository.rs may call generic_password"),
            "{found:?}"
        );
        let twice = files(&[(
            "crates/oso-browser/src/update/repository.rs",
            &format!("{READER} {both}"),
        )]);
        assert_eq!(
            problems(&twice),
            [
                "crates/oso-browser/src/update/repository.rs must call generic_password once, not 2 times"
            ]
        );
        assert_eq!(
            problems(&[]),
            [
                "crates/oso-browser/src/update/repository.rs must call generic_password once, not 0 times",
                "crates/oso-browser/src/update/repository.rs must call generic_password_account once, not 0 times"
            ]
        );
    }
}
