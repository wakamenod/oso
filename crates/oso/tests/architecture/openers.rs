//! Where the openers of a service's pages and data may be called (ADR 0191): the one `http`
//! address oso opens is a page of enghi's that `Route` builds, and an address opens unlogged
//! only from the task list's `o` and from an address a person asked for, in a native session's
//! reply (ADR 0198) or a terminal's link (ADR 0120), and in Brave only from the browser's site
//! rule (ADR 0206, B4f). A file opens in the system's viewer only from pdf-view-mode's `C-c C-o`
//! (ADR 0249), and a listed file or directory in the system's apps only from a listing's `E`
//! (ADR 0319). And where one server gets its own directory first in its `PATH` (ADR 0378).
//!
//! Must not depend on: the file system or the other checks; it sees only tokens.
//!
//! - `open_loopback_link` is named only where it is defined and in `app/enghi.rs`, whose `open`
//!   takes a `Route` and gives it the route's path, and there once.
//! - `open_link_unlogged` is named only where it is defined, in `app/enghi/task_list.rs`, whose
//!   `open_url` opens a row's own address, and in `app/opener/address.rs`, whose `open_address`
//!   opens one a person asked for in a native session's reply or a terminal's link (ADR 0120,
//!   "OSC 52 writes and links, as amended"), once in each.
//! - `open_in_brave` is named only where it is defined and in `app/browser/brave.rs`, whose
//!   `start_brave` opens a page's address in Brave, and there once.
//! - `open_file_in_viewer` is named only where it is defined and in `app/images/viewer.rs`,
//!   whose `open_pdf_externally` opens a PDF buffer's file, and there once.
//! - `open_external` is named only where it is defined and in `app/dired/open.rs`, whose
//!   `start_opening` opens a listing's rows once judged, an unlisted one only after the person's
//!   yes, and there once.
//! - `with_its_directory_first` is named only where it is defined and in
//!   `app/servers/find/switch.rs`, whose `server` finds the OCaml server of a trusted project's own
//!   switch, and there once.
//! - The defining module may name each in its tests, and its comments are not tokens.

use crate::lexer::{Token, tokenize};
use crate::parallel;

/// Where the openers are defined and re-exported, which may name them anywhere.
pub const DEFINED: &str = "crates/oso-platform/src/process";

/// Each guarded opener and the files that may call it, once each. Adding one needs an ADR.
pub const CALLERS: [(&str, &[&str]); 6] = [
    ("open_loopback_link", &["crates/oso/src/app/enghi.rs"]),
    (
        "open_link_unlogged",
        &[
            "crates/oso/src/app/enghi/task_list.rs",
            "crates/oso/src/app/opener/address.rs",
        ],
    ),
    ("open_in_brave", &["crates/oso/src/app/browser/brave.rs"]),
    (
        "open_file_in_viewer",
        &["crates/oso/src/app/images/viewer.rs"],
    ),
    ("open_external", &["crates/oso/src/app/dired/open.rs"]),
    (
        "with_its_directory_first",
        &["crates/oso/src/app/servers/find/switch.rs"],
    ),
];

/// What is wrong with `files`, given as paths and sources: an opener named outside its
/// callers, or named in one other than once, which would also mean the walk missed it.
pub fn problems(files: &[(String, String)]) -> Vec<String> {
    let found = parallel::map(files, |(at, src)| {
        if at.starts_with(DEFINED) {
            return None;
        }
        let tokens = tokenize(src);
        Some(CALLERS.map(|(opener, _)| names(&tokens, opener)))
    });
    let mut problems = Vec::new();
    for (which, (opener, callers)) in CALLERS.iter().enumerate() {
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
                    "{at}:{line}: only {} may call {opener} (ADR 0191, ADR 0198, ADR 0206, ADR 0249, ADR 0319, ADR 0378)",
                    callers.join(" and ")
                ));
            }
        }
        for (caller, calls) in callers.iter().zip(calls) {
            if calls != 1 {
                problems.push(format!(
                    "{caller} must call {opener} once, not {calls} times"
                ));
            }
        }
    }
    problems
}

/// The lines that name `name`.
pub fn names(tokens: &[Token], name: &str) -> Vec<usize> {
    tokens
        .iter()
        .filter(|token| token.is_ident(name))
        .map(|token| token.line)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::problems;

    fn files(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(at, src)| ((*at).to_owned(), (*src).to_owned()))
            .collect()
    }

    const ENGHI: &str = "fn open() { oso_platform::process::open_loopback_link(1, &p, None); }";
    const TASK_LIST: &str = "fn open_url() { process::open_link_unlogged(u, None); }";
    const ADDRESS: &str = "fn open_address() { process::open_link_unlogged(u, None); }";
    const BRAVE: &str = "fn start_brave() { process::open_in_brave(&url); }";
    const VIEWER: &str = "fn open_pdf_externally() { process::open_file_in_viewer(&p, r); }";
    const DIRED: &str = "fn start_opening() { process::open_external(e, r) }";
    const SWITCH: &str = "fn server() { Ok(program.with_its_directory_first()) }";

    #[test]
    fn each_opener_has_its_one_caller() {
        let ok = files(&[
            ("crates/oso/src/app/enghi.rs", ENGHI),
            ("crates/oso/src/app/enghi/task_list.rs", TASK_LIST),
            ("crates/oso/src/app/opener/address.rs", ADDRESS),
            ("crates/oso/src/app/browser/brave.rs", BRAVE),
            ("crates/oso/src/app/images/viewer.rs", VIEWER),
            ("crates/oso/src/app/dired/open.rs", DIRED),
            ("crates/oso/src/app/servers/find/switch.rs", SWITCH),
            (
                "crates/oso-platform/src/process/opener.rs",
                "pub fn open_loopback_link() {} pub fn open_link_unlogged() {} pub fn open_in_brave() {} \
                 pub fn open_file_in_viewer() {} pub fn open_external() {}",
            ),
            (
                "crates/oso/src/app/enghi/route.rs",
                "// `open_loopback_link`'s rule",
            ),
        ]);
        assert_eq!(problems(&ok), Vec::<String>::new());
    }

    #[test]
    fn another_caller_or_a_second_call_is_refused() {
        let elsewhere = files(&[
            ("crates/oso/src/app/enghi.rs", ENGHI),
            ("crates/oso/src/app/enghi/task_list.rs", TASK_LIST),
            ("crates/oso/src/app/opener/address.rs", ADDRESS),
            ("crates/oso/src/app/browser/brave.rs", BRAVE),
            ("crates/oso/src/app/images/viewer.rs", VIEWER),
            ("crates/oso/src/app/dired/open.rs", DIRED),
            ("crates/oso/src/app/servers/find/switch.rs", SWITCH),
            (
                "crates/oso/src/app/jejeje.rs",
                "use oso_platform::process::open_link_unlogged as o;",
            ),
            (
                "crates/oso/src/app/browser/pages.rs",
                "fn open() { oso_platform::process::open_in_brave(u); }",
            ),
            (
                "crates/oso/src/app/images/host/pdfs.rs",
                "fn open() { oso_platform::process::open_file_in_viewer(p, None); }",
            ),
            (
                "crates/oso/src/app/dired/browse.rs",
                "fn open() { oso_platform::process::open_external(e, None); }",
            ),
            (
                "crates/oso/src/app/servers/find.rs",
                "fn in_project() { Ok(found.with_its_directory_first()) }",
            ),
        ]);
        let found = problems(&elsewhere);
        assert_eq!(found.len(), 5, "{found:?}");
        assert!(
            found[0].starts_with("crates/oso/src/app/jejeje.rs:1:"),
            "{found:?}"
        );
        assert!(
            found[1].starts_with("crates/oso/src/app/browser/pages.rs:1:"),
            "{found:?}"
        );
        assert!(
            found[2].starts_with("crates/oso/src/app/images/host/pdfs.rs:1:"),
            "{found:?}"
        );
        assert!(
            found[3].starts_with("crates/oso/src/app/dired/browse.rs:1:"),
            "{found:?}"
        );
        assert!(
            found[4].starts_with("crates/oso/src/app/servers/find.rs:1:"),
            "{found:?}"
        );
        let twice = files(&[
            ("crates/oso/src/app/enghi.rs", &format!("{ENGHI} {ENGHI}")),
            ("crates/oso/src/app/enghi/task_list.rs", TASK_LIST),
            ("crates/oso/src/app/opener/address.rs", ADDRESS),
            ("crates/oso/src/app/browser/brave.rs", BRAVE),
            ("crates/oso/src/app/images/viewer.rs", VIEWER),
            ("crates/oso/src/app/dired/open.rs", DIRED),
            ("crates/oso/src/app/servers/find/switch.rs", SWITCH),
        ]);
        assert_eq!(
            problems(&twice),
            ["crates/oso/src/app/enghi.rs must call open_loopback_link once, not 2 times"]
        );
        let missed = files(&[
            ("crates/oso/src/app/enghi.rs", ENGHI),
            ("crates/oso/src/app/enghi/task_list.rs", TASK_LIST),
        ]);
        assert_eq!(
            problems(&missed),
            [
                "crates/oso/src/app/opener/address.rs must call open_link_unlogged once, not 0 times",
                "crates/oso/src/app/browser/brave.rs must call open_in_brave once, not 0 times",
                "crates/oso/src/app/images/viewer.rs must call open_file_in_viewer once, not 0 times",
                "crates/oso/src/app/dired/open.rs must call open_external once, not 0 times",
                "crates/oso/src/app/servers/find/switch.rs must call with_its_directory_first once, not 0 times",
            ]
        );
    }
}
