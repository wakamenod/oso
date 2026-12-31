//! The lines a defun starts on, in each mode's way (ADR 0190, Q2): a line's first bytes tell
//! whether it is a defun's head, how deep it sits and how its defun ends.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.

use super::{Kind, Table, lex};

mod brackets;
mod build_files;
mod c;
mod groovy;
pub(super) mod haskell;
mod java;
mod kotlin;
mod objc;
pub(super) mod ocaml;
mod php;

use brackets::after_brackets;
pub(super) use groovy::stands_above as groovy_stands_above;
pub(super) use kotlin::stands_above as kotlin_stands_above;
pub(super) use objc::{is_end as objc_is_end, stands_above as objc_stands_above};

/// The first bytes of a line read to match a head. A head indented further is not seen.
pub(super) const HEAD_MAX: usize = 512;

/// How a defun ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Ends {
    /// After the bracket group from the first `{` past its head, or at a `;` before any,
    /// both outside brackets; or before a blank line or the next head, if either comes first.
    Braces,
    /// As `Braces`, but `[` opens its group too and `,` ends it: a JSON key's value.
    Value,
    /// After the bracket group its head opens.
    Group,
    /// Before the next head of its level or a higher one.
    Level,
    /// Before the next line of code outside brackets that is indented no deeper than the head,
    /// and before the blank lines above that one: a block told by its indentation.
    Indented,
    /// Before the next line at the line's start that is no equation of the same name, and before
    /// the blank lines and comments above that one (ADR 0375).
    Declaration,
    /// Before the next item of a structure or a signature, or what holds it ends (ADR 0378).
    Item,
    /// After the line of the `;` that ends the statement, outside brackets and `$tag$ … $tag$`.
    Statement,
    /// After the line of the `\end{…}` that closes this `\begin{…}`.
    Env(Box<[u8]>),
    /// After the line of its `@end` (ADR 0364).
    AtEnd,
}

/// A defun's head.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Head {
    /// The bytes of blanks before it.
    pub(super) indent: usize,
    /// How deep it sits: a head holds those of a greater level that follow it.
    pub(super) level: usize,
    pub(super) ends: Ends,
}

/// What a line holds, as a head is matched on it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Line<'a> {
    /// Its first bytes, at most [`HEAD_MAX`], with no line break.
    pub(super) start: &'a [u8],
    /// Its last byte that is not a blank, if it has one.
    pub(super) last: Option<u8>,
}

/// The head `line` starts, if it is one. `json_indent` is the indentation of a JSON
/// buffer's top-level keys.
pub(super) fn head(table: Table, line: Line<'_>, json_indent: Option<usize>) -> Option<Head> {
    let indent = (line.start.iter())
        .take_while(|&&b| b == b' ' || b == b'\t')
        .count();
    let text = &line.start[indent..];
    let nested = |found: bool, ends: Ends| {
        found.then_some(Head {
            indent,
            level: indent,
            ends,
        })
    };
    let braces = |found: bool| nested(found, Ends::Braces);
    let level = |level: usize| Head {
        indent,
        level,
        ends: Ends::Level,
    };
    match table {
        Table::Rust => braces(rust(text, line.last)),
        // gofmt puts every declaration at the line's start; `var` in a body is no head.
        Table::Go => braces(indent == 0 && keyword(text, &[b"func", b"type", b"var", b"const"])),
        Table::Script => braces(script(text)),
        Table::Swift => braces(swift(text)),
        Table::C => braces(indent == 0 && c::declares(text, line.last)),
        Table::Ruby => ruby(text).then(|| level(indent)),
        Table::Dart => braces(dart(text, line.last)),
        Table::Java => braces(java::declares(text, line.last)),
        Table::Kotlin => braces(kotlin::declares(text)),
        Table::ObjectiveC => objc::head(text, line.last, indent),
        Table::Groovy => braces(groovy::declares(text, indent)),
        Table::Php => braces(php::declares(text)),
        Table::Python => nested(python(text), Ends::Indented),
        // Which of these lines go on with the one before, `defun` tells.
        Table::Haskell => (indent == 0 && haskell::declared(text).is_some()).then_some(Head {
            indent,
            level: 0,
            ends: Ends::Declaration,
        }),
        // Which of these are in an expression, `defun` tells.
        Table::Ocaml => nested(ocaml::declares(text), Ends::Item),
        Table::Sql => nested(sql(text), Ends::Statement),
        Table::Shell => braces(shell(text)),
        Table::Dockerfile => build_files::from(text).then(|| level(0)),
        Table::Makefile | Table::Just => {
            let found = if table == Table::Just {
                build_files::recipe(text)
            } else {
                crate::indent::is_make_rule(text)
            };
            (indent == 0 && found).then_some(Head {
                indent,
                level: 0,
                ends: Ends::Indented,
            })
        }
        Table::Lua => lua(text).then(|| level(indent)),
        Table::Css => braces(!text.is_empty() && line.last == Some(b'{')),
        Table::Toml => toml(text).then(|| level(0)),
        // A section, as the outline has it: those of the file's own fields are none.
        Table::Cabal => (indent == 0 && cabal(text)).then(|| level(0)),
        Table::Opam => (indent == 0 && crate::opam::starts_item(text)).then(|| level(0)),
        Table::Yaml => (indent == 0 && yaml(text)).then(|| level(0)),
        Table::Json => (Some(indent) == json_indent && json_key(text).is_some()).then_some(Head {
            indent,
            level: indent,
            ends: Ends::Value,
        }),
        Table::Markdown => markdown(text, indent).map(level),
        Table::Latex => latex(text, indent),
        // A line that starts with `(`, as Emacs's `beginning-of-defun` finds one (ADR 0228).
        Table::Fundamental | Table::Lisp | Table::Dune => {
            (indent == 0 && matches!(text.first(), Some(b'(' | b'{'))).then_some(Head {
                indent,
                level: 0,
                ends: Ends::Group,
            })
        }
        Table::Html
        | Table::Vue
        | Table::Blade
        | Table::BladeHtml
        | Table::Literate
        | Table::Lexyacc => None,
    }
}

/// Whether `b` may be in an identifier.
fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || !b.is_ascii()
}

/// `text` past `word` and the blanks after it, if it starts with that word.
fn after_word<'a>(text: &'a [u8], word: &[u8]) -> Option<&'a [u8]> {
    let rest = text.strip_prefix(word)?;
    if rest.first().is_some_and(|&b| word_byte(b)) {
        return None;
    }
    Some(blanks(rest))
}

fn blanks(text: &[u8]) -> &[u8] {
    let skip = text
        .iter()
        .take_while(|&&b| b == b' ' || b == b'\t')
        .count();
    &text[skip..]
}

/// Whether `text` starts with one of `words`.
fn keyword(text: &[u8], words: &[&[u8]]) -> bool {
    words.iter().any(|word| after_word(text, word).is_some())
}

/// `text` past a bracket group it starts with, `(…)` with no `(` inside, and the blanks
/// after it.
fn after_parens(text: &[u8]) -> Option<&[u8]> {
    let rest = text.strip_prefix(b"(")?;
    let close = rest.iter().position(|&b| b == b')')?;
    Some(blanks(&rest[close + 1..]))
}

fn rust(mut text: &[u8], last: Option<u8>) -> bool {
    loop {
        if let Some(rest) = after_word(text, b"pub") {
            text = after_parens(rest).unwrap_or(rest);
        } else if let Some(rest) =
            after_word(text, b"async").or_else(|| after_word(text, b"unsafe"))
        {
            text = rest;
        } else if let Some(rest) = after_word(text, b"extern") {
            // `extern "C"`, its ABI quoted; `extern crate` is no item.
            let Some(quoted) = rest.strip_prefix(b"\"") else {
                return false;
            };
            let Some(close) = quoted.iter().position(|&b| b == b'"') else {
                return false;
            };
            text = blanks(&quoted[close + 1..]);
        } else if let Some(rest) = after_word(text, b"const")
            && keyword(rest, &[b"fn", b"unsafe", b"async", b"extern"])
        {
            text = rest;
        } else {
            break;
        }
    }
    if text.starts_with(b"macro_rules!") {
        return true;
    }
    if let Some(rest) = after_word(text, b"mod") {
        // `mod m;` names a file: only a `mod` with its items here is a head.
        let name = rest.iter().take_while(|&&b| word_byte(b)).count();
        let after = blanks(&rest[name..]);
        return !(after.starts_with(b";") || (after.is_empty() && last == Some(b';')));
    }
    // `union` is a keyword only before a name.
    if let Some(rest) = after_word(text, b"union") {
        return rest.first().is_some_and(|&b| word_byte(b));
    }
    keyword(
        text,
        &[
            b"fn", b"struct", b"enum", b"trait", b"impl", b"const", b"static", b"type",
        ],
    )
}

fn script(text: &[u8]) -> bool {
    if keyword(text, &[b"function", b"class", b"interface", b"export"]) {
        return true;
    }
    if let Some(rest) = after_word(text, b"async") {
        return keyword(rest, &[b"function"]);
    }
    // `const f = (…) =>` and `const f = async (…) =>`.
    let Some(rest) = after_word(text, b"const") else {
        return false;
    };
    let name = rest
        .iter()
        .take_while(|&&b| word_byte(b) || b == b'$')
        .count();
    let rest = blanks(&rest[name..]);
    let Some(rest) = rest.strip_prefix(b"=") else {
        return false;
    };
    let rest = blanks(rest);
    let rest = after_word(rest, b"async").unwrap_or(rest);
    name > 0 && after_parens(rest).is_some_and(|rest| rest.starts_with(b"=>"))
}

/// Whether a line of Swift holds attributes alone, as `@MainActor` or `@available(iOS 17, *)`: no
/// declaration after them, and none that goes on over the lines below.
pub(super) fn swift_attributes(text: &[u8]) -> bool {
    let mut text = blanks(text).trim_ascii_end();
    while let Some(rest) = text.strip_prefix(b"@") {
        let name = rest
            .iter()
            .take_while(|&&b| word_byte(b) || b == b'.')
            .count();
        let mut depth = 0_usize;
        let mut end = name;
        if name > 0 && rest.get(name) == Some(&b'(') {
            for &b in &rest[name..] {
                end += 1;
                match b {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    break;
                }
            }
        }
        if name == 0 || depth > 0 {
            return false;
        }
        text = blanks(&rest[end..]);
    }
    text.is_empty() || text.starts_with(b"//")
}

fn swift(mut text: &[u8]) -> bool {
    const MODIFIERS: &[&[u8]] = &[
        b"public",
        b"private",
        b"fileprivate",
        b"internal",
        b"open",
        b"final",
        b"static",
        b"class",
        b"override",
        b"mutating",
        b"nonmutating",
        b"indirect",
        b"convenience",
        b"required",
        b"dynamic",
        b"lazy",
    ];
    const HEADS: &[&[u8]] = &[
        b"func",
        b"class",
        b"struct",
        b"enum",
        b"extension",
        b"protocol",
    ];
    loop {
        if let Some(rest) = text.strip_prefix(b"@") {
            // An attribute, `@objc` or `@available(…)`.
            let name = rest.iter().take_while(|&&b| word_byte(b)).count();
            let rest = &rest[name..];
            text = blanks(after_parens(rest).unwrap_or(rest));
            if name == 0 {
                return false;
            }
        } else if keyword(text, HEADS) {
            return true;
        } else if let Some(rest) = MODIFIERS.iter().find_map(|word| after_word(text, word)) {
            text = rest;
        } else {
            return false;
        }
    }
}

/// A type's declaration after its modifiers, or a function's, a method's, a getter's or a
/// constructor's whose line ends with the `{` of its body (ADR 0343). One with a `=>` body, or
/// over several lines, has no head here.
fn dart(text: &[u8], last: Option<u8>) -> bool {
    const MODIFIERS: &[&[u8]] = &[
        b"abstract",
        b"base",
        b"final",
        b"interface",
        b"sealed",
        b"mixin",
    ];
    const TYPES: &[&[u8]] = &[b"class", b"mixin", b"enum", b"extension", b"typedef"];
    let mut rest = text;
    loop {
        // Some of these are names too, as in `extension.a()`: a type's name follows, or an
        // unnamed extension's type parameters.
        let named = TYPES
            .iter()
            .find_map(|word| after_word(rest, word))
            .and_then(|after| after.first())
            .is_some_and(|&b| word_byte(b) || matches!(b, b'$' | b'<'));
        if named {
            return true;
        }
        match MODIFIERS.iter().find_map(|word| after_word(rest, word)) {
            Some(after) => rest = after,
            None => break,
        }
    }
    last == Some(b'{') && dart_body_opens(text)
}

/// Whether `text`, a line that ends with `{`, declares the function of the body it opens: it
/// starts with a name that starts no statement, its brackets are closed before the `{`, and it
/// has parameters or is a getter. A callback in a call has the call's `(` open, a named
/// argument has `:` after its name, and a value has a `=`.
fn dart_body_opens(text: &[u8]) -> bool {
    const NOT_HEADS: &[&[u8]] = &[
        b"if", b"for", b"while", b"switch", b"do", b"try", b"catch", b"on", b"else", b"finally",
        b"return", b"case", b"default", b"await", b"yield", b"throw",
    ];
    let starts = text
        .first()
        .is_some_and(|&b| b.is_ascii_alphabetic() || matches!(b, b'_' | b'$') || !b.is_ascii());
    if !starts || keyword(text, NOT_HEADS) {
        return false;
    }
    let mut runs = Vec::new();
    lex::lex(Table::Dart, text, 0, &mut runs);
    let code: Vec<u8> = runs
        .into_iter()
        .filter(|(_, kind)| *kind == Kind::Code)
        .flat_map(|(range, _)| text[range].iter().copied())
        .collect();
    let Some(code) = code.trim_ascii_end().strip_suffix(b"{") else {
        return false;
    };
    let word = |word: &[u8]| {
        code.split(|&b| !word_byte(b) && b != b'$')
            .any(|found| found == word)
    };
    // `operator ==`.
    let operator = word(b"operator");
    let (mut depth, mut parameters, mut initializers) = (0_usize, false, false);
    for &b in code {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                let Some(outer) = depth.checked_sub(1) else {
                    return false;
                };
                depth = outer;
                parameters |= b == b')' && depth == 0;
            }
            _ if depth > 0 => {}
            // A constructor's initializers follow its parameters.
            b':' if parameters => initializers = true,
            b':' | b';' => return false,
            b'=' if !operator && !initializers => return false,
            _ => {}
        }
    }
    depth == 0 && (parameters || word(b"get"))
}

/// A function's declaration (ADR 0228): `function`, `local function` or `global function`. A
/// function assigned, `f = function`, has no head here.
fn lua(text: &[u8]) -> bool {
    let text = after_word(text, b"local")
        .or_else(|| after_word(text, b"global"))
        .unwrap_or(text);
    keyword(text, &[b"function"])
}

/// `def`, `class` or `module`, after an access modifier on the same line (ADR 0192).
fn ruby(mut text: &[u8]) -> bool {
    const MODIFIERS: &[&[u8]] = &[
        b"private",
        b"protected",
        b"public",
        b"private_class_method",
        b"public_class_method",
        b"module_function",
    ];
    if let Some(rest) = MODIFIERS.iter().find_map(|word| after_word(text, word)) {
        text = rest;
    }
    keyword(text, &[b"def", b"class", b"module"])
}

/// A `def`, an `async def` or a `class` with its name (ADR 0347).
fn python(text: &[u8]) -> bool {
    let text = after_word(text, b"async").unwrap_or(text);
    [b"def".as_slice(), b"class"]
        .iter()
        .find_map(|word| after_word(text, word))
        .and_then(|name| name.first())
        .is_some_and(|&b| word_byte(b))
}

/// A statement that creates something, in any case (ADR 0348).
fn sql(text: &[u8]) -> bool {
    const CREATE: &[u8] = b"create";
    text.get(..CREATE.len())
        .is_some_and(|word| word.eq_ignore_ascii_case(CREATE))
        && matches!(text.get(CREATE.len()), Some(b' ' | b'\t'))
}

/// A function's definition (ADR 0192): `function NAME`, or `NAME()` with blanks allowed
/// around the parentheses. A shell function's name may hold `-`, `.`, `:` and `@`.
fn shell(text: &[u8]) -> bool {
    if let Some(rest) = after_word(text, b"function") {
        return rest.first().is_some_and(|&b| shell_name_byte(b));
    }
    let name = text.iter().take_while(|&&b| shell_name_byte(b)).count();
    let rest = blanks(&text[name..]);
    name > 0
        && rest
            .strip_prefix(b"(")
            .is_some_and(|rest| blanks(rest).starts_with(b")"))
}

fn shell_name_byte(b: u8) -> bool {
    word_byte(b) || matches!(b, b'-' | b'.' | b':' | b'@')
}

/// `[table]` or `[[table]]`, with nothing but a comment after.
fn toml(text: &[u8]) -> bool {
    let Some(rest) = text.strip_prefix(b"[") else {
        return false;
    };
    let rest = rest.strip_prefix(b"[").unwrap_or(rest);
    let Some(close) = rest.iter().position(|&b| b == b']') else {
        return false;
    };
    let key = &rest[..close];
    let after = rest[close..].iter().skip_while(|&&b| b == b']');
    let after: Vec<u8> = after.copied().collect();
    let after = blanks(&after);
    !key.is_empty()
        && key
            .iter()
            .all(|&b| word_byte(b) || matches!(b, b'-' | b'.' | b'"' | b'\'' | b' '))
        && key.iter().any(|&b| !b.is_ascii_digit() && b != b' ')
        && (after.is_empty() || after[0] == b'#')
}

/// Whether `text` starts a section of a `.cabal` file or a `cabal.project`.
fn cabal(text: &[u8]) -> bool {
    str::from_utf8(text).is_ok_and(crate::cabal::starts_section)
}

/// A key at the line's start: a plain or quoted key and a `:` before a blank or the end.
fn yaml(text: &[u8]) -> bool {
    if matches!(
        text.first(),
        None | Some(b'#' | b'-' | b'%' | b'[' | b'{' | b']' | b'}' | b'.' | b'|' | b'>')
    ) {
        return false;
    }
    let key_end = match text[0] {
        quote @ (b'"' | b'\'') => match text[1..].iter().position(|&b| b == quote) {
            Some(close) => close + 2,
            None => return false,
        },
        _ => 0,
    };
    text[key_end..]
        .windows(2)
        .position(|pair| pair[0] == b':' && (pair[1] == b' ' || pair[1] == b'\t'))
        .is_some()
        || text.ends_with(b":")
}

/// The end of a quoted key and its `:`, as `"a": 1` starts.
fn json_key(text: &[u8]) -> Option<usize> {
    let rest = text.strip_prefix(b"\"")?;
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            b'\\' => i += 2,
            b'"' => break,
            _ => i += 1,
        }
    }
    let after = rest.get(i + 1..)?;
    let colon = blanks(after).strip_prefix(b":")?;
    Some(text.len() - colon.len())
}

/// An ATX heading's level, 1 to 6: at most 3 blanks before it, and a blank or the end
/// after its marks.
fn markdown(text: &[u8], indent: usize) -> Option<usize> {
    let marks = text.iter().take_while(|&&b| b == b'#').count();
    let after = text.get(marks);
    (indent <= 3 && (1..=6).contains(&marks) && after.is_none_or(|&b| b == b' ' || b == b'\t'))
        .then_some(marks)
}

fn latex(text: &[u8], indent: usize) -> Option<Head> {
    const SECTIONS: &[&[u8]] = &[
        b"part",
        b"chapter",
        b"section",
        b"subsection",
        b"subsubsection",
        b"paragraph",
        b"subparagraph",
    ];
    let command = text.strip_prefix(b"\\")?;
    if let Some(rest) = command.strip_prefix(b"begin{") {
        let close = rest.iter().position(|&b| b == b'}')?;
        return (close > 0).then(|| Head {
            indent,
            level: SECTIONS.len(),
            ends: Ends::Env(rest[..close].into()),
        });
    }
    let name = command
        .iter()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    let level = SECTIONS
        .iter()
        .position(|section| *section == &command[..name])?;
    let rest = &command[name..];
    let rest = rest.strip_prefix(b"*").unwrap_or(rest);
    matches!(rest.first(), Some(b'{' | b'[')).then_some(Head {
        indent,
        level,
        ends: Ends::Level,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Line<'_> {
        Line {
            start: text.as_bytes(),
            last: text.bytes().rev().find(|b| !b.is_ascii_whitespace()),
        }
    }

    fn is_head(table: Table, text: &str) -> bool {
        head(table, line(text), Some(2)).is_some()
    }

    #[track_caller]
    fn heads(table: Table, yes: &[&str], no: &[&str]) {
        for text in yes {
            assert!(is_head(table, text), "{table:?} head: {text:?}");
        }
        for text in no {
            assert!(!is_head(table, text), "{table:?} not a head: {text:?}");
        }
    }

    #[test]
    fn rust_items_after_their_qualifiers() {
        heads(
            Table::Rust,
            &[
                "fn a() {",
                "    pub fn a(&self) -> u32 {",
                "pub(crate) async unsafe fn a() {",
                "pub(in crate::x) struct S;",
                "extern \"C\" fn a() {}",
                "const fn a() {",
                "pub const unsafe fn a() {",
                "enum E {",
                "union U {",
                "pub trait T<A> {",
                "impl<T> S<T> {",
                "unsafe impl Send for S {}",
                "mod m {",
                "const C: u32 = 1;",
                "static S: u32 = 1;",
                "pub type T = u32;",
                "macro_rules! m {",
                "\tfn tabbed() {",
            ],
            &[
                "use a::b;",
                "pub use a::b;",
                "mod m;",
                "pub mod m; // A comment.",
                "let fn_x = 1;",
                "fnord()",
                "// fn a() {",
                "extern crate a;",
                "union(a, b)",
                "impls {",
                "",
            ],
        );
    }

    #[test]
    fn go_declarations_at_the_line_start() {
        heads(
            Table::Go,
            &[
                "func main() {",
                "func (s *S) M() {",
                "type S struct {",
                "var x = 1",
                "const (",
            ],
            &["\tvar x = 1", "\tfunc() {", "funcs()", "// func a()"],
        );
    }

    #[test]
    fn script_functions_classes_and_exports() {
        heads(
            Table::Script,
            &[
                "function a() {",
                "  function inner() {",
                "async function a() {",
                "class A extends B {",
                "export default class {",
                "export const a = 1;",
                "interface I {",
                "const f = (a, b) => {",
                "const f = async (a) => a;",
                "  const g = () => 1",
            ],
            &[
                "const a = 1;",
                "const f = (a, b);",
                "let f = () => 1",
                "functional()",
                "async () => {",
                "return function () {",
            ],
        );
    }

    #[test]
    fn swift_declarations_after_their_modifiers() {
        heads(
            Table::Swift,
            &[
                "func a() {",
                "    public func a() -> Int {",
                "final class A {",
                "@objc private static func a() {",
                "struct S {",
                "enum E {",
                "extension A: P {",
                "protocol P {",
                "fileprivate override func a() {",
            ],
            &["let a = 1", "funcs()", "return a"],
        );
    }

    #[test]
    fn dart_types_after_their_modifiers() {
        heads(
            Table::Dart,
            &[
                "class A extends B {",
                "abstract class A {",
                "abstract interface class A {",
                "abstract base mixin class A",
                "sealed class A {}",
                "final class A = B with C;",
                "base mixin M on A {",
                "mixin M {",
                "enum E { a, b }",
                "extension E on String {",
                "extension on String {",
                "extension<T> on List<T> {",
                "extension type Id(int id) {",
                "typedef F = void Function(int);",
                "class $A {",
            ],
            &[
                "// class A {",
                "/// class A {",
                "classes.add(a);",
                "final a = 1;",
                "final enums = {",
                "extension.a();",
                "mixin = 1;",
                "import 'a.dart';",
                "'class A {",
                "",
            ],
        );
    }

    #[test]
    fn dart_functions_whose_line_opens_their_body() {
        heads(
            Table::Dart,
            &[
                "void main() {",
                "main(List<String> args) async {",
                "  Widget build(BuildContext context) {",
                "  static Future<void> a({int b = 1, String c = '('}) async {",
                "  Stream<int> a() async* {",
                "  int get a {",
                "  static List<int> get a {",
                "  get a {",
                "  set a(int b) {",
                "  Foo(this.a) {",
                "  _Foo.of(this.a) : b = a, super(a) {",
                "  factory Foo.a(int b) {",
                "  bool operator ==(Object other) {",
                "  void operator []=(int i, int b) {",
                "  T a<T extends B>(T b) {",
                "  void Function(int) a(int b) {",
                "$a() {",
                "  iffy(int a) {",
                "  void a() /* ( */ {",
            ],
            &[
                "  if (a) {",
                "  for (final a in b) {",
                "  while (a) {",
                "  switch (a) {",
                "  do {",
                "  try {",
                "  catch (e) {",
                "  on A catch (e) {",
                "  } on A catch (e) {",
                "  else {",
                "  } else if (a) {",
                "  finally {",
                "  return a(b) {",
                "  return switch (a) {",
                "  case A(): {",
                "  default: {",
                "  await for (final a in b) {",
                "  yield switch (a) {",
                "  throw switch (a) {",
                "  builder: (context) {",
                "  builder : (context) {",
                "  setState(() {",
                "  onTap(() {",
                "  test('a', () async {",
                "  a.then((b) {",
                "  (a) {",
                "  }) {",
                "  int b) {",
                "  final a = {",
                "  final a = (b) {",
                "  a = switch (b) {",
                "  a(b).c = () {",
                "  int a(int b) => switch (b) {",
                "  a(); if (b) {",
                "  a() // {",
                "  // a() {",
                "  outer: {",
                "  const {",
                // Missed until the tree finds them.
                "  int a() => 1;",
                "  int get a => 1;",
                "  void a() {}",
                "  void a(",
            ],
        );
        assert_eq!(
            head(Table::Dart, line("  void a() {"), None),
            Some(Head {
                indent: 2,
                level: 2,
                ends: Ends::Braces
            })
        );
    }

    #[test]
    fn python_definitions_with_a_name() {
        heads(
            Table::Python,
            &[
                "def f():",
                "    def f(self, a=1) -> int:",
                "async  def f():",
                "def f(",
                "def f[T](a: T): return a",
                "class A:",
                "  class A(B, metaclass=C):",
                "def é():",
            ],
            &[
                "# def f():",
                "define()",
                "default = 1",
                "classes = 1",
                "class_ = 1",
                "async with a:",
                "async for a in b:",
                "lambda: 1",
                "if a:",
                "@def",
                "def",
                "x = 'def f():'",
                "",
            ],
        );
        assert_eq!(
            head(Table::Python, line("    def f():"), None),
            Some(Head {
                indent: 4,
                level: 4,
                ends: Ends::Indented
            })
        );
    }

    #[test]
    fn sql_statements_that_create() {
        heads(
            Table::Sql,
            &[
                "CREATE TABLE t (",
                "create or replace function f()",
                "  Create\tview v as",
            ],
            &[
                "CREATE",
                "created_at timestamp,",
                "-- CREATE TABLE t (",
                "ALTER TABLE t",
                "SELECT 1;",
                "",
            ],
        );
    }

    #[test]
    fn c_declarations_at_the_line_start() {
        heads(
            Table::C,
            &[
                "int main(void) {",
                "static void",
                "struct point {",
                "typedef struct a a;",
                "class A : public B {",
                "Foo::~Foo() {",
                "~Foo() {",
                "std::vector<int> f();",
                "enum class E {",
                "int x = 1;",
            ],
            &[
                "    return 0;",
                "  int f() {",
                "#include <stdio.h>",
                "#define A(x) \\",
                "namespace a {",
                "extern \"C\" {",
                "template <typename T>",
                "using a = b;",
                "out:",
                "foo(int a,",
                "}",
                "// int f() {",
                "/* int f() */",
                "{",
                "",
            ],
        );
        assert_eq!(
            head(Table::C, line("int f() {"), None).unwrap().ends,
            Ends::Braces
        );
    }

    #[test]
    fn ruby_definitions_at_any_depth_end_by_level() {
        heads(
            Table::Ruby,
            &[
                "def a",
                "  def a(b) = b",
                "class A < B",
                "class << self",
                "module M",
                "  private def a",
                "  def self.a",
                "\tdef tabbed",
            ],
            &[
                "defined?(a)",
                "define_method(:a) do",
                "# def a",
                "a.class",
                "end",
                "classify",
            ],
        );
        assert_eq!(
            head(Table::Ruby, line("  def a"), None),
            Some(Head {
                indent: 2,
                level: 2,
                ends: Ends::Level
            })
        );
    }

    #[test]
    fn lisp_forms_at_the_line_start_and_lua_functions_at_any_depth() {
        heads(
            Table::Lisp,
            &["(defun a ()", "(use-package b", "(setq c 1)"],
            &["  (defun a ()", ";; (defun a", "'(a)", "a"],
        );
        heads(
            Table::Lua,
            &[
                "function a()",
                "local function a()",
                "global function a()",
                "  function M.a(x)",
                "function M:a()",
            ],
            &[
                "-- function a()",
                "a = function()",
                "functions = 1",
                "local a = 1",
                "return function()",
            ],
        );
        assert_eq!(
            head(Table::Lua, line("  local function a()"), None),
            Some(Head {
                indent: 2,
                level: 2,
                ends: Ends::Level
            })
        );
    }

    #[test]
    fn shell_functions_by_both_forms() {
        heads(
            Table::Shell,
            &[
                "f() {",
                "  f () {",
                "f ( ) {",
                "my-func.x() {",
                "function f {",
                "function f() {",
                "\tinner() (",
            ],
            &[
                "f a b",
                "functions",
                "# f() {",
                "f(a)",
                "function",
                "(cd a)",
            ],
        );
    }

    #[test]
    fn rules_stages_and_recipes() {
        heads(
            Table::Makefile,
            &["all: a b", "%.o: %.c", "a b:"],
            &["\tb: c", "A := b", ".PHONY: a", "# a: b", "a: B = c", ""],
        );
        heads(
            Table::Dockerfile,
            &["FROM a", "from a AS b", "  FROM a"],
            &[
                "FROMAGE a",
                "RUN echo FROM",
                "COPY --from=a b c",
                "# FROM a",
                "FROM",
            ],
        );
        heads(
            Table::Just,
            &[
                "a:",
                "@a b c='d:e': f",
                "build-all *args: (a \"b\")",
                "a $b=`c:d`:",
                "a: # :=",
            ],
            &[
                "    a:",
                "a := 'b:c'",
                "alias a := b",
                "set shell := ['a']",
                "export A := 'b'",
                "import 'a:b'",
                "mod a",
                "# a:",
                "[group: 'a']",
                "",
            ],
        );
    }

    #[test]
    fn css_rules_and_data_heads() {
        heads(
            Table::Css,
            &["a {", "  .b > c, d {", "@media (x) {"],
            &["  color: red;", "}", "a,"],
        );
        heads(
            Table::Toml,
            &["[table]", "[[array.of]]", "  [a.\"b c\"]  # Comment."],
            &["a = 1", "  [1, 2],", "[a, b]", "# [x]"],
        );
        heads(
            Table::Yaml,
            &["a:", "a: 1", "\"a b\": x", "a-b: [1]"],
            &["  a: 1", "- a: 1", "# a:", "---", "a", "http://x"],
        );
        heads(
            Table::Cabal,
            &[
                "library",
                "test-suite a",
                "Flag b",
                "package c",
                "library {",
            ],
            &[
                "name: a",
                "  library",
                "-- library",
                "library: a",
                "libraries",
                "if os(a)",
            ],
        );
        // The top level's keys are indented by 2 here.
        heads(
            Table::Json,
            &["  \"a\": 1,", "  \"b\": {"],
            &["    \"c\": 2", "\"d\": 1", "  \"e\"", "  1,"],
        );
    }

    #[test]
    fn markdown_headings_and_latex_sections() {
        heads(
            Table::Markdown,
            &["# A", "## B", "   ###### C", "#"],
            &["#hashtag", "    # Code", "####### Seven", "text # no"],
        );
        let level = |text| head(Table::Markdown, line(text), None).map(|head| head.level);
        assert_eq!((level("# A"), level("### C")), (Some(1), Some(3)));
        heads(
            Table::Latex,
            &[
                "\\section{A}",
                "\\subsection*{B}",
                "  \\chapter[Short]{Long}",
                "\\begin{itemize}",
                "\\paragraph{P}",
            ],
            &[
                "\\sectionmark{A}",
                "% \\section{A}",
                "text \\section{A}",
                "\\end{x}",
            ],
        );
        let latex = |text| head(Table::Latex, line(text), None);
        assert!(latex("\\section{A}").unwrap().level < latex("\\subsection{A}").unwrap().level);
        assert_eq!(
            latex("\\begin{itemize} x").unwrap().ends,
            Ends::Env(b"itemize".to_vec().into())
        );
    }

    #[test]
    fn fundamental_at_column_0_and_what_each_ends_by() {
        heads(
            Table::Fundamental,
            &["(defun a ()", "{"],
            &[" (a", "a", "["],
        );
        assert_eq!(
            head(Table::Fundamental, line("(a"), None).unwrap().ends,
            Ends::Group
        );
        assert_eq!(
            head(Table::Rust, line("    fn a() {"), None),
            Some(Head {
                indent: 4,
                level: 4,
                ends: Ends::Braces
            })
        );
        assert_eq!(
            head(Table::Json, line("  \"a\": 1"), Some(2)).unwrap().ends,
            Ends::Value
        );
        assert_eq!(
            head(Table::Toml, line("[a]"), None).unwrap().ends,
            Ends::Level
        );
        // A JSON buffer with no keys found has no heads.
        assert_eq!(head(Table::Json, line("  \"a\": 1"), None), None);
        assert_eq!(head(Table::Html, line("<div>"), None), None);
    }
}
