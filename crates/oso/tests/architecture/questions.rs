//! Where a question whose `n` runs a command may be asked (ADR 0191, E5): `n` runs nothing on
//! any question but enghi's task list's, whose `n` answers "no end" or "no review date", and,
//! as the author extended it on 2026-12-06, wdired's two, as Emacs's `y-or-n-p` (ADR 0134,
//! "Editing names"): a file at a new name, whose `n` leaves that row, and `C-x C-q`'s save,
//! whose `n` gives the names back; and the question at an exit about the devices oso turned on,
//! whose `n` leaves them on and exits (ADR 0357). A question with keys of its own (ADR 0072,
//! "Questions with keys of their own, as amended") runs its command on every key, `n` too, so
//! `ask_keyed` has its callers named as well: `C-x s`, the question about unsaved files
//! before a run (ADR 0361), whether a program to be debugged was built from the files as they are,
//! whose `n` starts it with no breakpoint (ADR 0371), and whether to lend a device to an agent, whose
//! `y` lends it to look, `A` to look and act, and `n` lends nothing (ADR 0357, step 8). The agent
//! channel's question of that kind, `ask_for_agent_keyed`, is guarded the same: `device_ask`'s alone
//! asks with it, whose `n` refuses the session (ADR 0382).
//!
//! Must not depend on: the file system or the other checks; it sees only tokens.
//!
//! - `ask_with_no` is named only where it is defined and in its callers, each of which asks
//!   with it once.
//! - Nor is the question built by hand: a `Question { .. }` literal with `verbs`, the
//!   minibuffer's, sets `no: None` anywhere else. A pattern, which holds `..`, is not a
//!   literal: an enum variant takes no struct update.
//! - The defining file may name it and build one, and so may `oso-core`'s tests of questions;
//!   comments are not tokens.

use crate::lexer::{Tok, Token, skip_group, tokenize};
use crate::openers::names;
use crate::parallel;

/// Where `ask_with_no` is defined, and the tests of questions, which may name it anywhere.
pub const DEFINED: [&str; 2] = [
    "crates/oso-core/src/editor/prompts/third.rs",
    "crates/oso-core/src/editor/prompt_tests.rs",
];

/// The guarded way of asking.
pub const ASKER: &str = "ask_with_no";

/// The files that may call [`ASKER`], each once. Adding one needs the author's word and an ADR.
pub const CALLERS: [&str; 5] = [
    "crates/oso/src/app/enghi/task_list.rs",
    "crates/oso/src/app/dired/names.rs",
    "crates/oso/src/commands/dired/names.rs",
    "crates/oso/src/app/sessions/spaces/duplicate.rs",
    "crates/oso/src/commands/session.rs",
];

/// Where [`KEYED_ASKER`] is defined, and its callers. Another needs the author's word and an
/// ADR.
pub const KEYED: [&str; 5] = [
    "crates/oso-core/src/editor/prompts/keyed.rs",
    "crates/oso/src/commands/save_some.rs",
    "crates/oso/src/app/runs/unsaved.rs",
    "crates/oso/src/app/debug/start.rs",
    "crates/oso/src/app/device/lending.rs",
];

/// The way of asking a question with keys of its own.
pub const KEYED_ASKER: &str = "ask_keyed";

/// The tests of questions with keys of their own, which may name either asker anywhere.
pub const KEYED_TESTS: &str = "crates/oso-core/src/editor/prompts/keyed/tests.rs";

/// Where [`AGENTS_KEYED_ASKER`] is defined, and its caller. Another needs the author's word and an
/// ADR.
pub const AGENTS_KEYED: [&str; 2] = [
    "crates/oso-core/src/editor/prompts/keyed.rs",
    "crates/oso/src/app/device/asking.rs",
];

/// The way of asking a question of the agent channel's with keys of its own.
pub const AGENTS_KEYED_ASKER: &str = "ask_for_agent_keyed";

/// What is wrong with `files`: [`KEYED_ASKER`] named outside [`KEYED`], or in one of them other
/// than once, and [`AGENTS_KEYED_ASKER`] the same of [`AGENTS_KEYED`].
pub fn keyed_problems(files: &[(String, String)]) -> Vec<String> {
    let found = parallel::map(files, |(_, src)| {
        let tokens = tokenize(src);
        [KEYED_ASKER, AGENTS_KEYED_ASKER].map(|asker| names(&tokens, asker))
    });
    let mut problems = Vec::new();
    for (which, asker, allowed) in [
        (0, KEYED_ASKER, &KEYED[..]),
        (1, AGENTS_KEYED_ASKER, &AGENTS_KEYED[..]),
    ] {
        let mut named = vec![0; allowed.len()];
        for ((at, _), found) in files.iter().zip(&found) {
            let lines = &found[which];
            if let Some(file) = allowed.iter().position(|file| at == file) {
                named[file] += lines.len();
                continue;
            }
            for line in lines.iter().filter(|_| at != KEYED_TESTS) {
                problems.push(format!(
                    "{at}:{line}: only {} may call {asker}, whose every key runs a command (ADR 0072)",
                    allowed[1..].join(" and ")
                ));
            }
        }
        for (file, named) in allowed.iter().zip(named) {
            if named != 1 {
                problems.push(format!("{file} must name {asker} once, not {named} times"));
            }
        }
    }
    problems
}

/// What is wrong with `files`, given as paths and sources: `ask_with_no` named outside its
/// callers, or named in one other than once, which would also mean the walk missed it.
pub fn problems(files: &[(String, String)]) -> Vec<String> {
    let asker = ASKER;
    let mut problems = Vec::new();
    let mut calls = [0; CALLERS.len()];
    let found = parallel::map(files, |(at, src)| {
        if DEFINED.contains(&at.as_str()) {
            return None;
        }
        let tokens = tokenize(src);
        Some((set_no(&tokens), names(&tokens, asker)))
    });
    for ((at, _), found) in files.iter().zip(found) {
        let Some((set, lines)) = found else {
            continue;
        };
        for line in set {
            problems.push(format!(
                "{at}:{line}: a question's `no` is set only through {asker} (ADR 0191)"
            ));
        }
        if let Some(which) = CALLERS.iter().position(|caller| at == caller) {
            calls[which] += lines.len();
            continue;
        }
        for line in lines {
            problems.push(format!(
                "{at}:{line}: only {} may call {asker}, whose `n` runs a command (ADR 0191)",
                CALLERS.join(", ")
            ));
        }
    }
    for (caller, calls) in CALLERS.iter().zip(calls) {
        if calls != 1 {
            problems.push(format!(
                "{caller} must call {asker} once, not {calls} times"
            ));
        }
    }
    problems
}

/// The lines of `Question { .. }` literals with `verbs` whose `no` is not `None`: shorthand,
/// `Some(..)` or anything else; the variant's definition, whose `no` is a type, is none.
fn set_no(tokens: &[Token]) -> Vec<usize> {
    let mut lines = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        if !token.is_ident("Question") || !tokens.get(at + 1).is_some_and(|t| t.is_punct('{')) {
            continue;
        }
        let end = skip_group(tokens, at + 1).saturating_sub(1).max(at + 2);
        let body = &tokens[at + 2..end];
        let fields = fields(body);
        let pattern = (body.windows(2)).any(|pair| pair[0].is_punct('.') && pair[1].is_punct('.'));
        if pattern || !fields.iter().any(|&i| body[i].is_ident("verbs")) {
            continue;
        }
        for &i in &fields {
            let none = body.get(i + 1).is_some_and(|t| t.is_punct(':'))
                && body.get(i + 2).is_some_and(|t| t.is_ident("None"))
                && body.get(i + 3).is_none_or(|t| t.is_punct(','));
            // `no: Option<..>` is the variant's own definition, a type, not a value.
            let definition = body.get(i + 2).is_some_and(|t| t.is_ident("Option"))
                && body.get(i + 3).is_some_and(|t| t.is_punct('<'));
            if body[i].is_ident("no") && !none && !definition {
                lines.push(body[i].line);
            }
        }
    }
    lines
}

/// Where each field of a struct literal's body starts: an identifier first or after a comma,
/// outside any group within it.
fn fields(body: &[Token]) -> Vec<usize> {
    let mut depth = 0usize;
    let mut starts = Vec::new();
    for (i, token) in body.iter().enumerate() {
        match token.tok {
            Tok::Punct(')' | ']' | '}') => depth = depth.saturating_sub(1),
            Tok::Punct('(' | '[' | '{') => depth += 1,
            Tok::Ident(_) if depth == 0 && (i == 0 || body[i - 1].is_punct(',')) => {
                starts.push(i);
            }
            _ => {}
        }
    }
    starts
}

#[cfg(test)]
mod tests {
    use super::{keyed_problems, problems};

    fn files(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(at, src)| ((*at).to_owned(), (*src).to_owned()))
            .collect()
    }

    #[test]
    fn the_files_named_ask_a_question_with_keys_of_its_own_and_no_other() {
        let ask = "fn ask() { editor.ask_keyed(q, NAME, ANSWERS).ok(); }";
        let mut list = vec![
            (
                "crates/oso-core/src/editor/prompts/keyed.rs",
                "pub fn ask_keyed() {} pub fn ask_for_agent_keyed() {}",
            ),
            (
                "crates/oso-core/src/editor/prompts/keyed/tests.rs",
                "fn a() { editor.ask_for_agent_keyed(q, NAME, ANSWERS); editor.ask_keyed(q, NAME, ANSWERS); }",
            ),
            ("crates/oso/src/commands/save_some.rs", ask),
            ("crates/oso/src/app/runs/unsaved.rs", ask),
            ("crates/oso/src/app/debug/start.rs", ask),
            (
                "crates/oso/src/app/device/asking.rs",
                "fn ask() { editor.ask_for_agent_keyed(q, NAME, ANSWERS).ok(); }",
            ),
            ("crates/oso/src/app/device/lending.rs", ask),
        ];
        assert_eq!(keyed_problems(&files(&list)), Vec::<String>::new());
        list.push(("crates/oso/src/commands/restart.rs", ask));
        let found = keyed_problems(&files(&list));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("crates/oso/src/commands/restart.rs:1:"),
            "{found:?}"
        );
        assert_eq!(keyed_problems(&files(&list[..6])).len(), 1);
    }

    #[test]
    fn a_device_s_ask_alone_asks_for_the_agent_with_keys_of_its_own() {
        let ask = "fn ask() { editor.ask_keyed(q, NAME, ANSWERS).ok(); }";
        let agents = "fn ask() { editor.ask_for_agent_keyed(q, NAME, ANSWERS).ok(); }";
        let mut list: Vec<(&str, &str)> = super::KEYED.iter().map(|file| (*file, ask)).collect();
        list[0].1 = "pub fn ask_keyed() {} pub fn ask_for_agent_keyed() {}";
        list.push((super::AGENTS_KEYED[1], agents));
        assert_eq!(keyed_problems(&files(&list)), Vec::<String>::new());
        list.push(("crates/oso/src/app/browser/agent/start.rs", agents));
        let found = keyed_problems(&files(&list));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("crates/oso/src/app/browser/agent/start.rs:1: only crates/oso/src/app/device/asking.rs may"),
            "{found:?}"
        );
        // Gone from where it is defined, or asked with twice, the guard says so.
        list.pop();
        list[0].1 = "pub fn ask_keyed() {}";
        assert_eq!(keyed_problems(&files(&list)).len(), 1);
    }

    const TASK_LIST: &str =
        "fn ask() { editor.ask_with_no(q, LIST_CONFIRMED, LIST_DECLINED).ok(); }";

    const CALL: &str = "fn ask() { editor.ask_with_no(q, YES, NO).ok(); }";

    /// Each caller with its one call, and `more` besides.
    fn callers_and(more: &[(&str, &str)]) -> Vec<(String, String)> {
        let mut list = vec![
            ("crates/oso/src/app/enghi/task_list.rs", TASK_LIST),
            ("crates/oso/src/app/dired/names.rs", CALL),
            ("crates/oso/src/commands/dired/names.rs", CALL),
            ("crates/oso/src/app/sessions/spaces/duplicate.rs", CALL),
            ("crates/oso/src/commands/session.rs", CALL),
        ];
        list.extend_from_slice(more);
        files(&list)
    }

    #[test]
    fn the_task_list_and_wdired_ask_with_a_no_and_nothing_else_does() {
        let ok = callers_and(&[
            (
                "crates/oso-core/src/editor/prompts/third.rs",
                "pub fn ask_with_no() {}",
            ),
            (
                "crates/oso-core/src/editor/prompt_tests.rs",
                "fn t() { editor.ask_with_no(q, y, n).unwrap(); }",
            ),
            (
                "crates/oso/src/app/enghi/asking.rs",
                "// asked with `ask_with_no` by the host",
            ),
            // A literal with `no: None`, a pattern, the builder itself and another `Question`.
            (
                "crates/oso/src/app/ime.rs",
                "const Q: Kind = Kind::Question { yes: \"exit\", verbs: V, third: None, no: None };",
            ),
            (
                "crates/oso-core/src/editor/prompts.rs",
                "let Some(Kind::Question { yes: run, no, .. }) = kind else { return };",
            ),
            (
                "crates/oso-core/src/editor/prompts/third.rs",
                "let kind = Kind::Question { yes, verbs, third, no };",
            ),
            (
                "crates/oso-core/src/minibuffer.rs",
                "pub enum Kind { Question { yes: &'static str, verbs: V, no: Option<&'static str> } }",
            ),
            (
                "crates/oso/src/sessions/native/card.rs",
                "let q = Question { label, no: Some(x) };",
            ),
        ]);
        assert_eq!(problems(&ok), Vec::<String>::new());
    }

    #[test]
    fn another_caller_or_a_second_call_is_refused() {
        let elsewhere = callers_and(&[(
            "crates/oso/src/commands/restart.rs",
            "fn quit() { ctx.editor.ask_with_no(q, \"exit\", \"exit-now\"); }",
        )]);
        let found = problems(&elsewhere);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("crates/oso/src/commands/restart.rs:1:"),
            "{found:?}"
        );
        let mut twice = callers_and(&[]);
        twice[1].1 = format!("{CALL} {CALL}");
        assert_eq!(
            problems(&twice),
            ["crates/oso/src/app/dired/names.rs must call ask_with_no once, not 2 times"]
        );
        // A question built by hand with a `no` other than `None`, in any form.
        for built in [
            "Kind::Question { yes, verbs, third: None, no: Some(\"x\") }",
            "Kind::Question { yes, verbs, third, no }",
            "Kind::Question { no: cmd, yes, verbs, third }",
        ] {
            let by_hand = callers_and(&[("crates/oso/src/app/ime.rs", built)]);
            let found = problems(&by_hand);
            assert_eq!(found.len(), 1, "{built}: {found:?}");
            assert!(
                found[0].starts_with("crates/oso/src/app/ime.rs:1:"),
                "{found:?}"
            );
        }
        assert_eq!(
            problems(&[]),
            [
                "crates/oso/src/app/enghi/task_list.rs must call ask_with_no once, not 0 times",
                "crates/oso/src/app/dired/names.rs must call ask_with_no once, not 0 times",
                "crates/oso/src/commands/dired/names.rs must call ask_with_no once, not 0 times",
                "crates/oso/src/app/sessions/spaces/duplicate.rs must call ask_with_no once, not 0 times",
                "crates/oso/src/commands/session.rs must call ask_with_no once, not 0 times",
            ]
        );
    }
}
