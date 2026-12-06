//! The tests of Org's native src indentation (ADR 0242): what `TAB` and `RET` did to src blocks
//! in Emacs, from `corpus.txt`, with the toy language `corpus.el` defines, and the header's
//! switches.
//!
//! Must not depend on: `buffer` or `editor`; these run on ropes alone.

use super::{CodeLine, Native, code_line, columns, header, indent_line_to, leading};
use crate::indent::{Answer, Budget, Line, Settings, Style, fundamental};
use crate::rope::Rope;

/// The records `corpus.el` printed.
const CORPUS: &str = include_str!("corpus.txt");

/// A record's text, its escapes undone.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The toy language's column for `row` of `rope`: two columns for each `(` still open before
/// it, one level less if it starts with `)`.
fn probe(rope: &Rope, row: usize) -> Answer {
    let text: String = rope.chunks_in_range(0..rope.len()).collect();
    let start = rope.line_start(row);
    let depth = text[..start].chars().fold(0_i64, |depth, c| match c {
        '(' => depth + 1,
        ')' => depth - 1,
        _ => depth,
    });
    let line = &text[start..];
    let closer = i64::from(line.trim_start_matches([' ', '\t']).starts_with(')'));
    let column = 2 * (depth - closer).max(0);
    Answer::Column(usize::try_from(column).unwrap_or(0))
}

/// The language's setting and rule for `word`, as the corpus's Emacs has them: the toy
/// language under its own two names, in spaces or tabs, and Fundamental mode's rule for any
/// other, as an unknown word opens the edit buffer in it.
fn language(word: Option<&str>) -> (Settings, fn(&Rope, usize) -> Answer) {
    match word {
        Some("probe") => (Settings::new(2, Style::Spaces, 8).unwrap(), probe),
        Some("probe-tabs") => (Settings::new(2, Style::Tabs, 8).unwrap(), probe),
        _ => (Settings::default(), |rope, row| {
            let answers = fundamental(
                rope,
                Settings::default(),
                &[Line::Row(row)],
                &mut Budget::new(),
            );
            answers[0]
        }),
    }
}

/// `TAB` on line `row` of `text`, with `content` columns of content indentation: the native
/// indentation if it is a code line. Returns whether it was one.
fn tab(text: &mut String, row: usize, content: usize) -> bool {
    native(text, row, content, false)
}

/// [`tab`], or with `held` Org's `RET` in a list item on new line `row`.
fn native(text: &mut String, row: usize, content: usize, held: bool) -> bool {
    let rope = Rope::from(text.as_str());
    let Some(line) = code_line(&rope, rope.line_start(row), &mut Budget::new()) else {
        return false;
    };
    let (settings, rule) = language(line.language.as_deref());
    let native = Native {
        base: line.base(content),
        org: Style::Spaces,
        language: settings,
    };
    let code: String = rope.chunks_in_range(line.code.clone()).collect();
    let mut changes = if held && line.in_item {
        native.tab_before(&code, line.row, rule)
    } else {
        native.tab(&code, line.row, rule)
    };
    changes.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    for (range, blanks) in changes {
        let at = line.code.start;
        text.replace_range(at + range.start..at + range.end, &blanks);
    }
    true
}

/// `RET` after character `at` of line `row`, as Org's: a break, the blanks before it gone,
/// then `TAB` on the new line, in a list item before the text after the break comes back.
/// Returns whether it was a code line, and the length of the text it put back after point.
fn ret(text: &mut String, row: usize, at: usize, content: usize) -> (bool, usize) {
    let start = Rope::from(text.as_str()).line_start(row);
    let line = text[start..].split('\n').next().unwrap_or("");
    let point = start + line.char_indices().nth(at).map_or(line.len(), |(i, _)| i);
    let kept = text[..point].trim_end_matches([' ', '\t']).len().max(start);
    text.replace_range(kept..point, "\n");
    let after = text[kept + 1..].split('\n').next().map_or(0, str::len);
    let line = Rope::from(text.as_str()).line_start(row + 1);
    let held = after > 0
        && code_line(&Rope::from(text.as_str()), line, &mut Budget::new())
            .is_some_and(|line| line.in_item);
    (
        native(text, row + 1, content, held),
        if held { after } else { 0 },
    )
}

#[test]
fn tab_and_ret_indent_src_code_as_emacs_did() {
    let mut records = CORPUS.lines();
    let mut doc = String::new();
    let (mut runs, mut failures) = (0, Vec::new());
    while let Some(record) = records.next() {
        if let Some(text) = record.strip_prefix("doc ") {
            doc = unescape(text);
            continue;
        }
        let run = record.strip_prefix("run ").expect("a run record");
        let gives = unescape(
            records
                .next()
                .and_then(|r| r.strip_prefix("gives "))
                .unwrap(),
        );
        let point = records
            .next()
            .and_then(|r| r.strip_prefix("point "))
            .unwrap();
        let mut words = run.split(' ');
        let content: usize = words.next().unwrap().parse().unwrap();
        let mut text = doc.clone();
        let (mut last_row, mut held) = (0, 0);
        for op in words {
            let parts: Vec<usize> = op.split(':').skip(1).map(|n| n.parse().unwrap()).collect();
            let code = if op.starts_with("tab:") {
                (last_row, held) = (parts[0], 0);
                tab(&mut text, parts[0], content)
            } else {
                last_row = parts[0] + 1;
                let code;
                (code, held) = ret(&mut text, parts[0], parts[1], content);
                code
            };
            assert!(code, "{op} not on a code line of {doc:?}");
        }
        // Point is at the end of the last line's indentation, or before the text `RET` put
        // back in an item.
        let line = text.split('\n').nth(last_row).unwrap_or("");
        let before = if held > 0 {
            &line[..line.len() - held]
        } else {
            leading(line)
        };
        let at = format!("{last_row} {}", columns(before, 8));
        runs += 1;
        if text != gives || at != point {
            failures.push(format!(
                "{doc:?} {run}\n  emacs {gives:?} at {point}\n  oso   {text:?} at {at}"
            ));
        }
    }
    assert!(runs > 800, "{runs} runs");
    assert!(
        failures.is_empty(),
        "{} of {runs} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(8)].join("\n")
    );
}

#[test]
fn the_header_gives_the_language_and_whether_indentation_is_kept() {
    for (line, language, preserve) in [
        ("#+begin_src sh", Some("sh"), false),
        (
            "  #+BEGIN_SRC emacs-lisp -i :tangle no",
            Some("emacs-lisp"),
            true,
        ),
        ("#+begin_src c -n 10 -i", Some("c"), true),
        ("#+begin_src c +n -r -i", Some("c"), true),
        ("#+begin_src c -ix", Some("c"), true),
        ("#+begin_src c :x -i", Some("c"), false),
        ("#+begin_src c -l \"(ref:%s)\" -i", Some("c"), true),
        ("#+begin_src c -l \"x -i\"", Some("c"), true),
        ("#+begin_src c -l  \"x\" -i", Some("c"), false),
        ("#+begin_src c -k", Some("c"), false),
        ("#+begin_src", None, false),
        ("#+begin_src ", None, false),
        ("#+begin_src\tsh -i", None, false),
    ] {
        assert_eq!(
            header(line),
            (language.map(str::to_owned), preserve),
            "{line:?}"
        );
    }
}

#[test]
fn indent_line_to_keeps_or_cuts_blanks_as_emacs_does() {
    for (blanks, goal, style, after) in [
        ("    ", 4, Style::Spaces, "    "),
        ("\t", 8, Style::Spaces, "\t"),
        ("  ", 6, Style::Spaces, "      "),
        ("\t  ", 20, Style::Spaces, "\t            "),
        ("  ", 10, Style::Tabs, "\t  "),
        ("\t", 2, Style::Spaces, "  "),
        ("\t", 2, Style::Tabs, "  "),
        (" \t ", 3, Style::Spaces, "   "),
    ] {
        assert_eq!(
            indent_line_to(blanks, goal, style, 8),
            after,
            "{blanks:?} to {goal}"
        );
    }
}

#[test]
fn only_lines_between_the_begin_and_closing_lines_are_code() {
    let rope = Rope::from("* H\n#+begin_src sh\nx\n\n  y\n#+end_src\nafter\n");
    let line = |row| code_line(&rope, rope.line_start(row), &mut Budget::new());
    for row in [0, 1, 5, 6] {
        assert_eq!(line(row), None, "row {row}");
    }
    let third = line(4).unwrap();
    assert_eq!(
        third,
        CodeLine {
            code: rope.line_start(2)..rope.line_start(5),
            row: 2,
            first: 0,
            language: Some("sh".to_owned()),
            preserve: false,
            in_item: false,
        }
    );
    assert_eq!(third.base(2), Some(2));
    // Past the budget, it is no code line.
    let mut spent = Budget::with_limit(8);
    assert_eq!(code_line(&rope, rope.line_start(2), &mut spent), None);
}
