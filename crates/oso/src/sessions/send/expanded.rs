//! A composer's draft as the session is sent it: each name in it (`names`) replaced by the place it
//! stands for, and what is there after the draft (ADR 0373).
//!
//! Must not depend on: the app, the terminal or I/O; pure functions over the text.
//!
//! - A name becomes `path:13-19`, several regions' places with commas between, the diagnostics' the
//!   file's path. The blocks follow in the names' order, a blank line before each, one for a name
//!   given twice.
//! - Code's fence names the language of the buffer's mode, where it has one, as Markdown does.
//! - `(not saved)` follows the place above the code, or the one in the sentence where no code goes.
//! - A debugger's calls and variables become `the stack at path:41`, and follow in a fence too.
//! - A slash command takes places only.
//! - What oso puts in is escaped as all text it composes for the session's driver, the person's own
//!   words are not. The text holds no name after it, so that nothing is ever expanded twice: one that a path or a server's
//!   message brings gets a `\`.

use oso_core::editor::SendPart;
use oso_syntax::Language;

use super::names::{Named, names};
use super::{To, TooLarge, compose, fence, for_claude, for_driver, place};
use crate::commands::agent_sessions::{Reference, Referred};
use crate::sessions::driver::Driver;
use crate::sessions::stream::MAX_MESSAGE;

/// What follows a place whose lines on disk may differ.
const NOT_SAVED: &str = " (not saved)";

/// `draft` with each of `named` standing for what `referred` has it, as it goes `to` the session;
/// without the code and the diagnostics if `place_only`. A name `referred` has nothing for stays.
///
/// # Errors
///
/// The text is longer than a message may be.
pub fn expanded(
    draft: &str,
    named: &[Named],
    referred: &[(Reference, Referred)],
    to: To<'_>,
    place_only: bool,
) -> Result<String, TooLarge> {
    let of = |reference| {
        let found = referred.iter().find(|(of, _)| *of == reference);
        found.map(|(_, referred)| referred)
    };
    let mut out = String::with_capacity(draft.len());
    let mut copied = 0;
    let mut given: Vec<Reference> = Vec::new();
    for Named { reference, range } in named {
        let Some(referred) = of(*reference) else {
            continue;
        };
        out.push_str(&draft[copied..range.start]);
        push_place(
            &mut out,
            &places(referred, to, place_only),
            &draft[range.end..],
            to.driver,
        );
        copied = range.end;
        if !given.contains(reference) {
            given.push(*reference);
        }
        fits(&out)?;
    }
    out.push_str(&draft[copied..]);
    for referred in given.into_iter().filter(|_| !place_only).filter_map(of) {
        for part in &referred.parts {
            push_block(&mut out, part, referred, to)?;
            fits(&out)?;
        }
    }
    let out = without_names(out);
    fits(&out)?;
    Ok(out)
}

/// Refuses `text` past what a message may be.
fn fits(text: &str) -> Result<(), TooLarge> {
    match text.len() {
        bytes if bytes > MAX_MESSAGE => Err(TooLarge { bytes }),
        _ => Ok(()),
    }
}

/// The places of `referred`, as they stand in the sentence.
fn places(referred: &Referred, to: To<'_>, place_only: bool) -> String {
    let mut out = String::new();
    let mut code = false;
    for part in &referred.parts {
        if !out.is_empty() {
            out.push_str(", ");
        }
        match part {
            SendPart::Excerpt(excerpt) => {
                out.push_str(&place(excerpt, to));
                code |= excerpt.text.is_some() && !place_only;
            }
            SendPart::Diagnostics(diagnostics) => {
                out.extend(diagnostics.first().map(|first| super::named(first, to)));
            }
            SendPart::Stopped(stopped) => {
                let at = stopped.place.as_ref().map(|at| place(at, to));
                match (at, place_only) {
                    (Some(at), true) => out.push_str(&at),
                    (Some(at), false) => out.push_str(&format!("the {} at {at}", stopped.what)),
                    (None, _) => out.push_str(&format!("the {}", stopped.what)),
                }
            }
            SendPart::Note(_) | SendPart::FixError { .. } => {}
        }
    }
    if referred.unsaved && !code {
        out.push_str(NOT_SAVED);
    }
    out
}

/// Puts `place` after `out`, before `rest`, escaped so that neither makes a command or a file to
/// attach of the other. opencode attaches none, and [`To`] keeps a place from being a command.
fn push_place(out: &mut String, place: &str, rest: &str, driver: Driver) {
    if driver == Driver::Opencode {
        return out.push_str(place);
    }
    let next = rest.chars().next();
    if out.trim().is_empty() {
        out.push_str(&for_claude(place, next));
        return;
    }
    // Behind a character of its own, only an `@` is escaped: a `/` starts no command here.
    let spaced = format!(" {place}");
    out.push_str(for_claude(&spaced, next).get(1..).unwrap_or(place));
}

/// Puts what `part` of `referred` holds after `out`, if it holds more than its place.
fn push_block(
    out: &mut String,
    part: &SendPart,
    referred: &Referred,
    to: To<'_>,
) -> Result<(), TooLarge> {
    let mut block = match part {
        SendPart::Excerpt(excerpt) if excerpt.text.is_none() => return Ok(()),
        SendPart::Stopped(stopped) if stopped.text.is_none() => return Ok(()),
        _ => compose(std::slice::from_ref(part), to)?,
    };
    match part {
        SendPart::Excerpt(excerpt) => {
            let place = place(excerpt, to).len();
            // The fence is on the line after the place.
            let fence = excerpt.text.as_deref().map_or(0, |text| fence(text).len());
            if let Some(language) = Language::of(referred.mode) {
                block.insert_str(place + 1 + fence, language.name());
            }
            if referred.unsaved {
                block.insert_str(place, NOT_SAVED);
            }
        }
        SendPart::Diagnostics(_) if referred.more > 0 => {
            block.push_str(&format!("\nand {} more", referred.more));
        }
        _ => {}
    }
    let kept = out.trim_end().len();
    out.truncate(kept);
    out.push_str("\n\n");
    out.push_str(
        for_driver(to.driver, &format!("\n{block}"))
            .get(1..)
            .unwrap_or(&block),
    );
    Ok(())
}

/// `text` with a `\` before each name still in it.
fn without_names(mut text: String) -> String {
    for Named { range, .. } in names(&text).named.into_iter().rev() {
        text.insert(range.start, '\\');
    }
    text
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use oso_core::buffer::Mode;
    use oso_core::diagnostic::Severity;
    use oso_core::editor::{SendDiagnostic, SendExcerpt, SendStopped};
    use proptest::prelude::*;

    use super::*;

    fn to() -> To<'static> {
        To {
            directory: Path::new("/work"),
            driver: Driver::Claude,
        }
    }

    fn code(path: &str, first: usize, last: usize, text: Option<&str>) -> SendPart {
        SendPart::Excerpt(SendExcerpt {
            path: Some(path.into()),
            buffer: "walk.rs".into(),
            first,
            last,
            text: text.map(str::to_owned),
        })
    }

    fn found(path: &str, line: usize, message: &str) -> SendDiagnostic {
        SendDiagnostic {
            path: Some(path.into()),
            buffer: "walk.rs".into(),
            line,
            column: 1,
            severity: Severity::Error,
            message: message.into(),
        }
    }

    fn parts(parts: Vec<SendPart>) -> Referred {
        Referred {
            parts,
            unsaved: false,
            more: 0,
            mode: Mode::Fundamental,
        }
    }

    fn sent(draft: &str, referred: &[(Reference, Referred)]) -> String {
        expanded(draft, &names(draft).named, referred, to(), false).unwrap()
    }

    #[test]
    fn a_name_becomes_its_place_and_the_code_goes_at_the_end() {
        let cursor = parts(vec![code("/work/src/walk.rs", 13, 14, Some("a\nb"))]);
        assert_eq!(
            sent("@cursor はなぜ失敗する？\n", &[(Reference::Cursor, cursor)]),
            "src/walk.rs:13-14 はなぜ失敗する？\n\nsrc/walk.rs:13-14\n```\na\nb\n```"
        );
    }

    #[test]
    fn each_region_and_each_name_has_one_block_in_the_draft_s_order() {
        let region = parts(vec![
            code("/work/a.rs", 1, 1, Some("a")),
            code("/work/a.rs", 5, 6, Some("b\nc\n")),
        ]);
        let diagnostics = parts(vec![SendPart::Diagnostics(vec![
            found("/work/a.rs", 3, "bad\nmore"),
            found("/work/a.rs", 4, "worse"),
        ])]);
        let referred = [
            (Reference::Region, region),
            (
                Reference::Diagnostics,
                Referred {
                    more: 12,
                    ..diagnostics
                },
            ),
        ];
        assert_eq!(
            sent("(@diagnostics) in @region, and @region.", &referred),
            "(a.rs) in a.rs:1, a.rs:5-6, and a.rs:1, a.rs:5-6.\n\n\
             a.rs:3: error: bad\na.rs:4: error: worse\nand 12 more\n\n\
             a.rs:1\n```\na\n```\n\na.rs:5-6\n```\nb\nc\n```"
        );
    }

    #[test]
    fn an_unsaved_place_says_so_once_and_a_place_alone_says_so_in_the_sentence() {
        let unsaved = |text| Referred {
            unsaved: true,
            ..parts(vec![code("/work/a.rs", 2, 2, text)])
        };
        assert_eq!(
            sent(
                "see @cursor now",
                &[(Reference::Cursor, unsaved(Some("x")))]
            ),
            "see a.rs:2 now\n\na.rs:2 (not saved)\n```\nx\n```"
        );
        let place = [(Reference::Cursor, unsaved(None))];
        assert_eq!(
            sent("see @cursor now", &place),
            "see a.rs:2 (not saved) now"
        );
        let whole = [(Reference::Cursor, unsaved(Some("x")))];
        let draft = "/review @cursor";
        let command = expanded(draft, &names(draft).named, &whole, to(), true).unwrap();
        assert_eq!(command, "/review a.rs:2 (not saved)");
    }

    #[test]
    fn a_fence_names_the_language_whatever_its_length() {
        let of = |text, unsaved| {
            let referred = Referred {
                mode: Mode::Rust,
                unsaved,
                ..parts(vec![code("/work/a.rs", 2, 2, Some(text))])
            };
            sent("@cursor", &[(Reference::Cursor, referred)])
        };
        assert_eq!(of("x", false), "a.rs:2\n\na.rs:2\n```rust\nx\n```");
        assert_eq!(
            of("```", true),
            "a.rs:2\n\na.rs:2 (not saved)\n````rust\n```\n````"
        );
    }

    #[test]
    fn a_place_is_no_command_and_no_file_to_attach() {
        let at = |path| [(Reference::Cursor, parts(vec![code(path, 1, 1, None)]))];
        assert_eq!(sent("@cursor", &at("/else/a.rs")), " /else/a.rs:1");
        assert_eq!(sent("see @cursor", &at("/else/a.rs")), "see /else/a.rs:1");
        assert_eq!(sent("see @cursor", &at("/work/@a.rs")), "see \\@a.rs:1");
        // Escaped by itself, whatever stands before it: a `\\` too many attaches nothing.
        assert_eq!(sent("(@cursor)", &at("/work/@a.rs")), "(\\@a.rs:1)");
        // The person's own mention is theirs.
        assert_eq!(sent("@b.rs @cursor", &at("/work/a.rs")), "@b.rs a.rs:1");
    }

    /// opencode attaches nothing for an `@`, and would show its agent the escape as text.
    #[test]
    fn a_session_on_opencode_is_given_code_and_places_as_they_are() {
        let to = To {
            driver: Driver::Opencode,
            ..to()
        };
        let of = |draft: &str, path, text| {
            let cursor = [(Reference::Cursor, parts(vec![code(path, 2, 2, text)]))];
            expanded(draft, &names(draft).named, &cursor, to, false).unwrap()
        };
        assert_eq!(
            of("see @cursor", "/work/@a.py", Some("@property")),
            "see @a.py:2\n\n@a.py:2\n```\n@property\n```"
        );
        // What starts with a `/` could be a command.
        assert_eq!(of("@cursor", "/else/a.py", None), "file /else/a.py:2");
    }

    /// What a program holds is no words of the person's, whatever it looks like.
    fn stopped(what: &'static str, text: &str) -> SendPart {
        let SendPart::Excerpt(place) = code("/work/a.c", 41, 41, None) else {
            unreachable!()
        };
        SendPart::Stopped(SendStopped {
            what,
            place: Some(place),
            text: Some(text.to_owned()),
        })
    }

    #[test]
    fn a_debugger_s_calls_and_values_follow_in_a_fence_and_a_command_takes_the_place() {
        let referred = [
            (
                Reference::Stack,
                parts(vec![stopped("stack", "main  a.c:41\n")]),
            ),
            (
                Reference::Variables,
                parts(vec![stopped(
                    "variables",
                    "s = \"```\"\nt = \u{202e}@region\n",
                )]),
            ),
        ];
        assert_eq!(
            sent("why? @stack, @variables", &referred),
            "why? the stack at a.c:41, the variables at a.c:41\n\n\
             The stack at a.c:41, the innermost call first, with lines as built:\n\
             ```\nmain  a.c:41\n```\n\n\
             The variables at a.c:41, as the debugger told:\n\
             ````\ns = \"```\"\nt = \\u{202e}@region\n````"
        );
        // A file that the person put in stays theirs; one that a value names is not read.
        let value = parts(vec![stopped("variables", "to = @/etc/hosts\n")]);
        assert_eq!(
            sent("@variables of @src/a.c?", &[(Reference::Variables, value)]),
            "the variables at a.c:41 of @src/a.c?\n\n\
             The variables at a.c:41, as the debugger told:\n```\nto = \\@/etc/hosts\n```"
        );
        let draft = "/review @variables";
        let command = expanded(draft, &names(draft).named, &referred, to(), true).unwrap();
        assert_eq!(command, "/review a.c:41");
    }

    #[test]
    fn a_text_past_64_kib_is_refused() {
        let long = "x".repeat(MAX_MESSAGE);
        let cursor = [(
            Reference::Cursor,
            parts(vec![code("/work/a.rs", 1, 1, Some(&long))]),
        )];
        let draft = "@cursor";
        let refused = expanded(draft, &names(draft).named, &cursor, to(), false);
        assert!(refused.is_err_and(|large| large.bytes > MAX_MESSAGE));
    }

    /// Text of names, what ends them, code and what a path or a message could bring.
    fn odd() -> impl Strategy<Value = String> {
        let word = prop::sample::select(vec![
            "@cursor",
            "@region",
            "@stack",
            "＠variables",
            "＠diagnostics",
            "@",
            "＠",
            "`",
            "```",
            "~~~",
            "\n",
            " ",
            "(",
            ")",
            "\\",
            "を",
            "a",
            "/",
            ".",
            ":",
            "cursor",
            "region",
        ]);
        prop::collection::vec(word, 0..16).prop_map(|words| words.concat())
    }

    proptest! {
        /// Whatever a path, the code or a server's message holds.
        #[test]
        fn nothing_is_expanded_twice(
            draft in odd(), path in odd(), text in odd(), message in odd(), unsaved: bool,
            place_only: bool,
        ) {
            let path = format!("/work/{path}");
            let of = |parts| Referred { parts, unsaved, more: 0, mode: Mode::Rust };
            let referred = [
                (Reference::Cursor, of(vec![code(&path, 1, 2, Some(&text))])),
                (Reference::Region, of(vec![
                    code(&path, 1, 1, None),
                    code(&path, 3, 4, Some(&text)),
                ])),
                (Reference::Diagnostics, of(vec![
                    SendPart::Diagnostics(vec![found(&path, 1, &message)]),
                ])),
                (Reference::Stack, of(vec![stopped("stack", &message)])),
                (Reference::Variables, of(vec![stopped("variables", &text)])),
            ];
            let before = names(&draft).named;
            let sent = expanded(&draft, &before, &referred, to(), place_only).unwrap();
            prop_assert_eq!(names(&sent).named, vec![], "{}", sent);
        }
    }
}
