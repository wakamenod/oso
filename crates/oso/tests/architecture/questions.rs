//! Where a question whose `n` runs a command may be asked (ADR 0191, E5): `n` runs nothing on
//! any question but enghi's task list's, whose `n` answers "no end" or "no review date".
//!
//! Must not depend on: the file system or the other checks; it sees only tokens.
//!
//! - `ask_with_no` is named only where it is defined and in `app/enghi/task_list.rs`, which asks
//!   the list's questions with it, and there once.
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

/// The guarded way of asking and the one file that may call it, once. Adding one needs an ADR.
pub const CALLER: (&str, &str) = ("ask_with_no", "crates/oso/src/app/enghi/task_list.rs");

/// What is wrong with `files`, given as paths and sources: `ask_with_no` named outside its one
/// caller, or named there other than once, which would also mean the walk missed it.
pub fn problems(files: &[(String, String)]) -> Vec<String> {
    let (asker, caller) = CALLER;
    let mut problems = Vec::new();
    let mut calls = 0;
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
        if at == caller {
            calls += lines.len();
            continue;
        }
        for line in lines {
            problems.push(format!(
                "{at}:{line}: only {caller} may call {asker}, whose `n` runs a command (ADR 0191)"
            ));
        }
    }
    if calls != 1 {
        problems.push(format!(
            "{caller} must call {asker} once, not {calls} times"
        ));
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
    use super::problems;

    fn files(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(at, src)| ((*at).to_owned(), (*src).to_owned()))
            .collect()
    }

    const TASK_LIST: &str =
        "fn ask() { editor.ask_with_no(q, LIST_CONFIRMED, LIST_DECLINED).ok(); }";

    #[test]
    fn the_task_list_asks_with_a_no_and_nothing_else_does() {
        let ok = files(&[
            ("crates/oso/src/app/enghi/task_list.rs", TASK_LIST),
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
        let elsewhere = files(&[
            ("crates/oso/src/app/enghi/task_list.rs", TASK_LIST),
            (
                "crates/oso/src/commands/session.rs",
                "fn quit() { ctx.editor.ask_with_no(q, \"exit\", \"exit-now\"); }",
            ),
        ]);
        let found = problems(&elsewhere);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("crates/oso/src/commands/session.rs:1:"),
            "{found:?}"
        );
        let twice = files(&[(
            "crates/oso/src/app/enghi/task_list.rs",
            &format!("{TASK_LIST} {TASK_LIST}"),
        )]);
        assert_eq!(
            problems(&twice),
            ["crates/oso/src/app/enghi/task_list.rs must call ask_with_no once, not 2 times"]
        );
        // A question built by hand with a `no` other than `None`, in any form.
        for built in [
            "Kind::Question { yes, verbs, third: None, no: Some(\"x\") }",
            "Kind::Question { yes, verbs, third, no }",
            "Kind::Question { no: cmd, yes, verbs, third }",
        ] {
            let by_hand = files(&[
                ("crates/oso/src/app/enghi/task_list.rs", TASK_LIST),
                ("crates/oso/src/app/ime.rs", built),
            ]);
            let found = problems(&by_hand);
            assert_eq!(found.len(), 1, "{built}: {found:?}");
            assert!(
                found[0].starts_with("crates/oso/src/app/ime.rs:1:"),
                "{found:?}"
            );
        }
        assert_eq!(
            problems(&[]),
            ["crates/oso/src/app/enghi/task_list.rs must call ask_with_no once, not 0 times"]
        );
    }
}
