//! One of alcotest's tests alone (ADR 0361, step 10c): which number it has in its group, and which program it is in.
//!
//! Must not depend on: the disk, the editor's state, threads or processes; these are rules over text.
//!
//! - alcotest takes a group by a pattern and a test by its **number** there, not by its name. So it is asked for only
//!   where the group is a list that is written out: each element is a call of `test_case`, with one `;` between two
//!   of them and nothing else but blanks, comments, brackets and a module that is opened, as in `A.(test_case …)`.
//! - The program is started by `dune exec`, in dune's root and with nothing of what `dune test` does for a test. So it
//!   has to be one that a `test` or `tests` in the `dune` file beside it names, whose other fields change nothing of how
//!   it runs: no `deps`, `action` or `enabled_if`.

use oso_core::editor::NamedTest;
use oso_core::rope::Rope;

/// The most bytes between two tests.
const MAX_BETWEEN: usize = 4096;

/// How far before a group's first test its list's `[` is looked for, in bytes.
const MAX_BEFORE: usize = 512;

/// The most bytes of a call's function, `Alcotest_lwt.test_case`.
const MAX_FUNCTION: usize = 128;

/// The fields of a test that change nothing of how it runs.
const PLAIN: [&str; 11] = [
    "name",
    "names",
    "libraries",
    "modules",
    "package",
    "preprocess",
    "flags",
    "ocamlopt_flags",
    "ocamlc_flags",
    "link_flags",
    "instrumentation",
];

/// The most lists in lists, and the most elements, of a `dune` file that is read.
const MAX_DEPTH: usize = 64;
const MAX_ELEMENTS: usize = 20_000;

/// The number that the one of `tests` at `at` has in its group, by what `text`, the file, says; `None` where that is not
/// sure, or the test is not one of alcotest's in a group.
pub(in crate::app::runs) fn number(tests: &[NamedTest], at: usize, text: &Rope) -> Option<usize> {
    let test = tests.get(at)?;
    let named = test.modules.len() == 1 && !test.modules[0].is_empty() && !test.name.is_empty();
    if !named || !is_test_case(test, text) {
        return None;
    }
    let mut first = at;
    while first > 0 {
        let (before, own) = (&tests[first - 1], &tests[first]);
        if before.modules != test.modules || !is_test_case(before, text) {
            break;
        }
        let between = between(text, before.range.end, own.range.start)?;
        // Another group of the same name may stand before this one.
        if between.contains('[') {
            break;
        }
        let rest = between.strip_prefix(';')?;
        if !is_opened(rest) {
            return None;
        }
        first -= 1;
    }
    // Before the first: `"group", [`.
    let start = tests[first].range.start;
    let before = text
        .slice(start.saturating_sub(MAX_BEFORE)..start)
        .to_string();
    // It may begin in a comment, which ends here then.
    let before = without_comments(before, true)?;
    let (before, opened) = before.rsplit_once('[')?;
    let is_group = before.ends_with("\",") || before.ends_with("|},");
    (is_opened(opened) && is_group).then_some(at - first)
}

fn is_test_case(test: &NamedTest, text: &Rope) -> bool {
    let end = test.range.end.min(test.range.start + MAX_FUNCTION);
    let call = text.slice(test.range.start..end).to_string();
    let function = call.split(char::is_whitespace).next().unwrap_or_default();
    function.rsplit('.').next() == Some("test_case")
}

/// What stands in `text` from `start` to `end`, but for blanks, comments and brackets; `None` where that is much, or a
/// comment may hold what looks like its end.
fn between(text: &Rope, start: usize, end: usize) -> Option<String> {
    if end.checked_sub(start)? > MAX_BETWEEN {
        return None;
    }
    without_comments(text.slice(start..end).to_string(), false)
}

/// `rest` without its blanks, comments and brackets. With `cut` it may begin in a comment, and starts behind it then.
fn without_comments(mut rest: String, cut: bool) -> Option<String> {
    while let Some(open) = rest.rfind("(*") {
        // The innermost first, as they nest.
        let close = open + rest[open..].find("*)")?;
        if rest[open..close].contains('"') {
            return None;
        }
        rest.replace_range(open..close + 2, " ");
    }
    if let Some(close) = rest.rfind("*)") {
        if !cut {
            return None;
        }
        rest.replace_range(..close + 2, "");
    }
    rest.retain(|c| !c.is_whitespace() && !matches!(c, '(' | ')'));
    Some(rest)
}

/// Whether `text` is nothing, or a module that is opened: `A.` or `A.B.`.
fn is_opened(text: &str) -> bool {
    let is_part = |part: &str| {
        part.starts_with(|c: char| c.is_ascii_uppercase())
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_'".contains(c))
    };
    text.is_empty() || (text.strip_suffix('.')).is_some_and(|path| path.split('.').all(is_part))
}

/// The pattern that finds the group `name` alone, or `None` for a name that alcotest or dune would read otherwise.
pub(super) fn pattern(name: &str) -> Option<String> {
    // dune fills in `%{…}` in the words of `dune exec`.
    if name.contains(char::is_control) || name.contains("%{") {
        return None;
    }
    let mut pattern = String::from("^");
    for c in name.chars() {
        if "\\^$.|?*+()[]{}".contains(c) {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('$');
    Some(pattern)
}

/// Whether the `dune` file `text` names a program `stem` as a test, once, that runs as `dune exec` starts it.
pub(super) fn is_plain_test(text: &str, stem: &str) -> bool {
    let Some(stanzas) = read(text) else {
        return false;
    };
    let mut found = stanzas.iter().filter_map(Element::list).filter(|stanza| {
        let names = |field: &&[Element]| {
            matches!(field[0].word(), Some("name" | "names"))
                && field[1..].iter().any(|name| name.word() == Some(stem))
        };
        matches!(
            stanza.first().and_then(Element::word),
            Some("test" | "tests")
        ) && fields(stanza).any(|field| names(&field))
    });
    let (Some(stanza), None) = (found.next(), found.next()) else {
        return false;
    };
    let is_plain = |field: &[Element]| field[0].word().is_some_and(|name| PLAIN.contains(&name));
    fields(stanza).count() + 1 == stanza.len() && fields(stanza).all(is_plain)
}

/// The fields of `stanza`, each with its name.
fn fields(stanza: &[Element]) -> impl Iterator<Item = &[Element]> {
    (stanza.iter().skip(1))
        .filter_map(Element::list)
        .filter(|field| !field.is_empty())
}

#[derive(Debug)]
enum Element {
    Word(String),
    List(Vec<Element>),
}

impl Element {
    fn word(&self) -> Option<&str> {
        match self {
            Self::Word(word) => Some(word),
            Self::List(_) => None,
        }
    }

    fn list(&self) -> Option<&[Element]> {
        match self {
            Self::List(list) => Some(list),
            Self::Word(_) => None,
        }
    }
}

/// The elements of a `dune` file; `None` for one in OCaml's syntax, with a comment over lines, or not whole.
fn read(text: &str) -> Option<Vec<Element>> {
    let mut lists: Vec<Vec<Element>> = vec![Vec::new()];
    let mut count = 0;
    let mut rest = text;
    if text.starts_with("(*") {
        return None;
    }
    while let Some(c) = rest.chars().next() {
        let mut length = c.len_utf8();
        let mut done = None;
        match c {
            ';' => length = rest.find('\n').unwrap_or(rest.len()),
            '(' => lists.push(Vec::new()),
            ')' => done = Some(Element::List(lists.pop()?)),
            '"' => {
                length = string(rest)?;
                done = Some(Element::Word(rest[1..length - 1].to_owned()));
            }
            '#' if rest.starts_with("#|") || rest.starts_with("#;") => return None,
            c if c.is_whitespace() => {}
            _ => {
                let ends = |c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"' | ';');
                length = rest.find(ends).unwrap_or(rest.len());
                done = Some(Element::Word(rest[..length].to_owned()));
            }
        }
        if let Some(done) = done {
            count += 1;
            lists.last_mut()?.push(done);
        }
        if lists.len() > MAX_DEPTH || count > MAX_ELEMENTS {
            return None;
        }
        rest = &rest[length..];
    }
    let whole = lists.pop()?;
    lists.is_empty().then_some(whole)
}

/// How long the string is that `text` starts with, with its quotes.
fn string(text: &str) -> Option<usize> {
    let mut escaped = false;
    for (at, c) in text.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return Some(at + 1),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests;
