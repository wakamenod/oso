//! Where a draft for a native session names something in the editor: `@cursor`, `@region`, `@diagnostics`,
//! `@stack` and `@variables` (ADR 0373).
//!
//! Must not depend on: the app, the terminal or I/O; pure functions over the text.
//!
//! - A name starts at the draft's start, after whitespace, after an opening bracket or quote, or
//!   after a character beyond ASCII, as Japanese puts no space before it. So `me@region.org` holds
//!   none, nor does a `\` or a backquote before the `@` leave one.
//! - It ends where a path would: an ASCII letter or digit, `_`, `-`, `/`, `\` or `@` after it makes
//!   it another word, and so does a `.` or a `:` that an ASCII letter or digit follows.
//!   `@region.rs` is a file, `@region.` the region at a sentence's end.
//! - The full-width `＠`, which an input method types, counts as `@`.
//! - Code holds none: a fence of backticks or tildes to its end, or a run of backticks to the same
//!   run on its line. What is quoted keeps its decorators.

use std::ops::Range;

use crate::commands::agent_sessions::Reference;

/// A name in a draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// What it names.
    pub reference: Reference,
    /// Its bytes in the draft, the `@` with it.
    pub range: Range<usize>,
}

/// The names in a draft.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    /// Each, in the draft's order.
    pub named: Vec<Named>,
    /// A fence is open at the draft's end, so that what is put there would be in it.
    pub open_fence: bool,
}

/// Finds the names in `draft`, in one pass over it.
pub fn names(draft: &str) -> Names {
    let mut found = Names::default();
    let mut fence: Option<(u8, usize)> = None;
    let mut start = 0;
    for line in draft.split_inclusive('\n') {
        let mark = fence_mark(line);
        match (fence, mark) {
            (Some((open, length)), Some((byte, run, bare))) => {
                if bare && byte == open && run >= length {
                    fence = None;
                }
            }
            (Some(_), None) => {}
            (None, Some((byte, run, _))) => fence = Some((byte, run)),
            (None, None) => in_line(line, start, &mut found.named),
        }
        start += line.len();
    }
    found.open_fence = fence.is_some();
    found
}

/// Whether an `@` put after `before`, the draft up to it, may start a name.
pub fn may_start(before: &str) -> bool {
    const PROBE: &str = "@cursor";
    let line = before.rfind('\n').map_or(0, |at| at + 1);
    let mut probed = String::with_capacity(before.len() - line + PROBE.len());
    probed.push_str(&before[line..]);
    probed.push_str(PROBE);
    if names(&before[..line]).open_fence {
        return false;
    }
    let last = names(&probed).named.pop();
    last.is_some_and(|named| named.range.end == probed.len())
}

/// The name `typed` after an `@` starts with, if something follows that ends it.
pub fn ended(typed: &str) -> Option<Reference> {
    Reference::ALL.into_iter().find(|reference| {
        let rest = typed.strip_prefix(reference.name());
        rest.is_some_and(|rest| !rest.is_empty() && Reference::ends_before(rest))
    })
}

/// The fence `line` opens or closes: its byte, its length, and whether nothing follows it.
fn fence_mark(line: &str) -> Option<(u8, usize, bool)> {
    let text = line.trim_start_matches(' ');
    if line.len() - text.len() > 3 {
        return None;
    }
    let byte = *text.as_bytes().first()?;
    if !matches!(byte, b'`' | b'~') {
        return None;
    }
    let run = run_of(text.as_bytes(), byte);
    let rest = &text[run..];
    // A backtick after it makes it code in a line.
    let opens = run >= 3 && !(byte == b'`' && rest.contains('`'));
    opens.then(|| (byte, run, rest.trim().is_empty()))
}

/// How many of `byte` `bytes` starts with.
fn run_of(bytes: &[u8], byte: u8) -> usize {
    bytes.iter().take_while(|&&b| b == byte).count()
}

/// Adds the names in `line`, no part of a fence, which starts at `start` in the draft.
fn in_line(line: &str, start: usize, named: &mut Vec<Named>) {
    let code = code_spans(line);
    let mut code = code.iter().peekable();
    let mut before = None;
    for (at, c) in line.char_indices() {
        while code.next_if(|span| span.end <= at).is_some() {}
        let quoted = code.peek().is_some_and(|span| span.contains(&at));
        if !quoted && matches!(c, '@' | '＠') && starts_after(before) {
            let after = &line[at + c.len_utf8()..];
            if let Some(reference) = Reference::at_start(after) {
                let end = at + c.len_utf8() + reference.name().len();
                named.push(Named {
                    reference,
                    range: start + at..start + end,
                });
            }
        }
        before = Some(c);
    }
}

/// The code in `line`: from a run of backticks to the next of the same length. A run with none is
/// text.
fn code_spans(line: &str) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let mut runs: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let run = run_of(&bytes[at..], b'`');
        if run > 0 {
            runs.push(at..at + run);
        }
        at += run.max(1);
    }
    // The next run of each length, looked up from the end, so that many runs stay one pass.
    let mut next: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut closes = vec![None; runs.len()];
    for (index, run) in runs.iter().enumerate().rev() {
        closes[index] = next.insert(run.len(), index);
    }
    let mut spans = Vec::new();
    let mut index = 0;
    while index < runs.len() {
        match closes[index] {
            Some(close) => {
                spans.push(runs[index].start..runs[close].end);
                index = close + 1;
            }
            None => index += 1,
        }
    }
    spans
}

/// Whether an `@` after `before` may start a name.
fn starts_after(before: Option<char>) -> bool {
    before.is_none_or(|c| {
        c.is_whitespace() || !c.is_ascii() || matches!(c, '(' | '[' | '{' | '<' | '"' | '\'')
    })
}

#[cfg(test)]
mod tests {
    use oso_core::editor::ReferenceFiles;
    use proptest::prelude::*;

    use super::*;
    use crate::commands::agent_sessions::put_file;

    /// The words found, as written.
    fn found(draft: &str) -> Vec<&str> {
        let names = names(draft).named;
        names.into_iter().map(|named| &draft[named.range]).collect()
    }

    #[test]
    fn a_name_is_found_where_a_sentence_holds_it() {
        for (draft, name) in [
            ("@cursor", "@cursor"),
            ("why does @cursor fail?", "@cursor"),
            ("これを@regionを直して", "@region"),
            ("@region、", "@region"),
            ("see @region.", "@region"),
            ("see @region: it", "@region"),
            ("(@region)", "@region"),
            ("\"@diagnostics\"", "@diagnostics"),
            ("a\n@diagnostics\nb", "@diagnostics"),
            ("これを＠regionを", "＠region"),
            ("it`s @cursor", "@cursor"),
        ] {
            assert_eq!(found(draft), [name], "{draft}");
        }
        assert_eq!(found("@cursor @region,@cursor"), ["@cursor", "@region"]);
    }

    #[test]
    fn a_path_an_address_an_escape_and_code_hold_none() {
        for draft in [
            "@regions/list.py",
            "@region.rs",
            "@region:12",
            "@region/x",
            "@cursor-old",
            "@cursor_old",
            "@cursor2",
            "@Cursor",
            "@@cursor",
            "user@cursor",
            "\\@cursor",
            "`@cursor`",
            "``a ` @cursor``",
            "```\n@cursor\n```",
            "~~~py\n@cursor\n```\n@region\n~~~",
            "````\n```\n@cursor\n````",
            "```\n@cursor",
        ] {
            assert_eq!(found(draft), [""; 0], "{draft}");
        }
    }

    #[test]
    fn a_name_after_a_fence_is_found_and_an_open_fence_is_told() {
        let draft = "```\n@cursor\n```\n@region";
        assert_eq!(found(draft), ["@region"]);
        assert!(!names(draft).open_fence);
        assert!(names("@region\n```rust\nfn").open_fence);
        assert!(!names("```a``` @region").open_fence);
        // Four spaces before it make it no fence.
        assert!(!names("    ```\n").open_fence);
    }

    #[test]
    fn a_list_opens_only_where_a_name_may_start() {
        for before in ["", "a ", "a\n", "これを", "(", "`a` "] {
            assert!(may_start(before), "{before}");
        }
        for before in ["a", "@", "\\", "`", "```\n", "```\na "] {
            assert!(!may_start(before), "{before}");
        }
    }

    /// Text made of what the rules look at.
    fn drafts() -> impl Strategy<Value = String> {
        let word = prop::sample::select(vec![
            "@",
            "＠",
            "cursor",
            "region",
            "diagnostics",
            "`",
            "```",
            "~~~",
            "\n",
            " ",
            ".",
            ":",
            "/",
            "\\",
            "を",
            "a",
            "(",
            "@cursor",
            "@region",
        ]);
        prop::collection::vec(word, 0..24).prop_map(|words| words.concat())
    }

    /// Whatever its path, a file put in from the list is never read as a name of oso's own.
    #[test]
    fn no_file_put_in_holds_a_name() {
        let files = ReferenceFiles {
            root: "".into(),
            directory: "".into(),
            mentions: true,
            put: put_file,
        };
        let parts = [
            "cursor",
            "region",
            "diagnostics",
            "@",
            "＠",
            "/",
            ".",
            "+",
            "-",
            " ",
            "(",
            "日",
            "a",
            "`",
        ];
        for n in 0..parts.len().pow(4) {
            let path: String = (0..4)
                .map(|i| parts[n / parts.len().pow(i) % parts.len()])
                .collect();
            for (withheld, before) in [(false, ""), (true, ""), (false, "日"), (true, "x")] {
                let last = before.chars().next_back();
                if let Some(put) = put_file(&files, &path, withheld, last) {
                    let draft = format!("{before}{}", put.text);
                    assert!(names(&draft).named.is_empty(), "{draft:?}");
                }
            }
        }
    }

    proptest! {
        #[test]
        fn every_name_found_is_one_and_they_are_in_order(draft in drafts()) {
            let mut last = 0;
            for Named { reference, range } in names(&draft).named {
                prop_assert!(range.start >= last);
                last = range.end;
                let word = draft[range.clone()].trim_start_matches(['@', '＠']);
                prop_assert_eq!(word, reference.name());
                prop_assert!(starts_after(draft[..range.start].chars().next_back()));
                prop_assert!(Reference::ends_before(&draft[range.end..]));
            }
        }

        #[test]
        fn text_with_no_backquote_or_tilde_misses_none(draft in drafts()) {
            let draft = draft.replace(['`', '~'], "");
            let expected = draft.char_indices().filter(|&(at, c)| {
                matches!(c, '@' | '＠')
                    && starts_after(draft[..at].chars().next_back())
                    && Reference::ALL.iter().any(|reference| {
                        draft[at + c.len_utf8()..]
                            .strip_prefix(reference.name())
                            .is_some_and(Reference::ends_before)
                    })
            });
            prop_assert_eq!(names(&draft).named.len(), expected.count());
        }

        #[test]
        fn what_is_in_a_fence_of_its_own_is_never_found(draft in drafts()) {
            let fence = super::super::fence(&draft);
            let whole = format!("{fence}\n{draft}\n{fence}\n");
            prop_assert_eq!(names(&whole), Names::default());
        }

        #[test]
        fn a_list_opens_exactly_where_a_name_put_there_is_found(draft in drafts()) {
            let whole = format!("{draft}@cursor");
            let at_end = names(&whole).named.last().is_some_and(|n| n.range.end == whole.len());
            prop_assert_eq!(may_start(&draft), at_end);
        }
    }
}
