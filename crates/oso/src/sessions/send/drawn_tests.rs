//! How Claude Code's input box reads with each character's ink (ADR 0248): a faint placeholder,
//! the prompt suggested once a turn ends among it, is no draft; typed text is.
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the pure functions over screens
//! written as Claude Code draws them, with no window and no terminal.

use super::{Ink, InputBox, box_draft, input_box, input_box_drawn};

/// The rows and inks of `screen`, a capture with the only escapes Claude Code's box uses for
/// these: faint (`ESC[2m`, `ESC[22m`), inverse (`ESC[7m`, `ESC[27m`) and resets (`ESC[m`,
/// `ESC[0m`). Any other escape is dropped.
fn drawn(screen: &str) -> (Vec<String>, Vec<Vec<Ink>>) {
    let (mut rows, mut inks) = (Vec::new(), Vec::new());
    let mut ink = Ink::default();
    for line in screen.lines() {
        let (mut text, mut row) = (String::new(), Vec::new());
        let mut chars = line.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch != '\u{1b}' {
                text.push(ch);
                row.push(ink);
                continue;
            }
            chars.next_if_eq(&'[');
            let mut code = String::new();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    if next == 'm' {
                        match code.as_str() {
                            "" | "0" => ink = Ink::default(),
                            "2" => ink.dim = true,
                            "22" => ink.dim = false,
                            "7" => ink.inverse = true,
                            "27" => ink.inverse = false,
                            _ => {}
                        }
                    }
                    break;
                }
                code.push(next);
            }
        }
        let kept = text.trim_end().chars().count();
        row.truncate(kept);
        text.truncate(text.trim_end().len());
        rows.push(text);
        inks.push(row);
    }
    (rows, inks)
}

/// A screen of `columns` with the box holding `rows`, as Claude Code 2.1.337 draws it, the
/// mode line under it.
fn boxed(rows: &[&str]) -> String {
    let rule = "─".repeat(60);
    let inside = rows.join("\n");
    format!("● Done.\n\n{rule}\n{inside}\n{rule}\n  ⏸ manual mode on · ? for shortcuts\n")
}

fn read(screen: &str) -> InputBox {
    let (rows, inks) = drawn(screen);
    input_box_drawn(&rows, &inks)
}

fn draft(screen: &str) -> Option<Vec<String>> {
    let (rows, inks) = drawn(screen);
    box_draft(&rows, &inks)
}

#[test]
fn a_suggested_prompt_is_no_draft_as_its_text_alone_would_read() {
    let suggested = include_str!("../screens/suggested.ansi");
    let (rows, _) = drawn(suggested);
    // Its text alone reads as typed: what refused a removal (2026-12-07).
    assert_eq!(input_box(&rows), InputBox::Held);
    assert_eq!(read(suggested), InputBox::Empty);
    assert_eq!(draft(suggested), None);
}

#[test]
fn a_placeholder_reads_empty_with_the_cursor_on_it_or_not_and_wrapped() {
    for screen in [
        // The cursor on its first character, as a focused terminal draws it.
        boxed(&["❯\u{a0}\u{1b}[7mr\u{1b}[27m\u{1b}[2mun the tests\u{1b}[22m"]),
        // No cursor: the terminal is not focused, or the caret is parked.
        boxed(&["❯\u{a0}\u{1b}[2mrun the tests\u{1b}[22m"]),
        // Wrapped over two rows under the box's indent.
        boxed(&[
            "❯\u{a0}\u{1b}[7mr\u{1b}[27m\u{1b}[2mun the tests and then fix\u{1b}[22m",
            "  \u{1b}[2mwhat fails\u{1b}[22m",
        ]),
        // A suggestion in Japanese, in wide cells.
        boxed(&["❯\u{a0}\u{1b}[7mテ\u{1b}[27m\u{1b}[2mストを実行して\u{1b}[22m"]),
        // The new session's hint, as before.
        boxed(&["❯\u{a0}\u{1b}[7mT\u{1b}[27m\u{1b}[2mry \"fix lint errors\"\u{1b}[22m"]),
        // Nothing but the cursor.
        boxed(&["❯\u{a0}\u{1b}[7m \u{1b}[27m"]),
    ] {
        assert_eq!(read(&screen), InputBox::Empty, "{screen}");
        assert_eq!(draft(&screen), None, "{screen}");
    }
}

#[test]
fn typed_text_is_a_draft_whatever_follows_it() {
    let cases: [(String, &[&str]); 6] = [
        // One row, the cursor after it, as captured.
        (boxed(&["❯\u{a0}hello\u{1b}[7m \u{1b}[27m"]), &["hello"]),
        // The cursor moved back onto it.
        (boxed(&["❯\u{a0}hel\u{1b}[7ml\u{1b}[27mo"]), &["hello"]),
        // Several rows.
        (
            boxed(&[
                "❯\u{a0}first line",
                "  second line",
                "  third\u{1b}[7m \u{1b}[27m",
            ]),
            &["first line", "second line", "third"],
        ),
        // Japanese.
        (
            boxed(&["❯\u{a0}テストを直して\u{1b}[7m \u{1b}[27m"]),
            &["テストを直して"],
        ),
        // A draft with faint text after it, as a completion's ghost.
        (
            boxed(&["❯\u{a0}run the te\u{1b}[7ms\u{1b}[27m\u{1b}[2mts\u{1b}[22m"]),
            &["run the tests"],
        ),
        // One character with the cursor on it, and faint text after: still typed.
        (
            boxed(&["❯\u{a0}\u{1b}[7my\u{1b}[27m \u{1b}[2mes\u{1b}[22m"]),
            &["y es"],
        ),
    ];
    for (screen, expected) in cases {
        assert_eq!(read(&screen), InputBox::Held, "{screen}");
        let expected: Vec<String> = expected.iter().map(|row| (*row).to_owned()).collect();
        assert_eq!(draft(&screen), Some(expected), "{screen}");
    }
}

#[test]
fn faint_typed_text_with_no_faint_cursor_shape_is_still_a_draft() {
    // A lone inverse character with nothing faint after it: a one-character draft.
    let one = boxed(&["❯\u{a0}\u{1b}[7my\u{1b}[27m"]);
    assert_eq!(read(&one), InputBox::Held);
    assert_eq!(draft(&one), Some(vec!["y".to_owned()]));
    // Plain text on a row under a faint first row.
    let mixed = boxed(&["❯\u{a0}\u{1b}[2mrun the tests\u{1b}[22m", "  and this"]);
    assert_eq!(read(&mixed), InputBox::Held);
    // Inverse anywhere but the first place.
    let late = boxed(&["❯\u{a0}\u{1b}[2mrun\u{1b}[22m\u{1b}[7mx\u{1b}[27m\u{1b}[2mthe\u{1b}[22m"]);
    assert_eq!(read(&late), InputBox::Held);
    // No inks at all, as a caller with text only gives: today's reading.
    let (rows, _) = drawn(&boxed(&["❯\u{a0}\u{1b}[2mrun the tests\u{1b}[22m"]));
    assert_eq!(input_box_drawn(&rows, &[]), InputBox::Held);
}

#[test]
fn a_pasted_reference_is_a_draft_quoted_as_shown() {
    let pasted = boxed(&["❯\u{a0}look at [Pasted text #1 +12 lines]\u{1b}[7m \u{1b}[27m"]);
    assert_eq!(
        draft(&pasted),
        Some(vec!["look at [Pasted text #1 +12 lines]".to_owned()])
    );
}
