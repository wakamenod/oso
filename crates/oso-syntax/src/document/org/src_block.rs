//! Org's src blocks: which grammar a block's language word names (ADR 0228, step 4). The
//! table of [`super`] notes each block with it, and paints a piece with the grammars of the
//! blocks it meets.
//!
//! Must not depend on: buffers, windows or faces; it sees one line's text, and runs only on the
//! worker.
//!
//! - The word is read by a copy of the rule [`oso_core::org::Outline`] reads it with, private
//!   there; a property test holds the two to the same blocks. The word picks a grammar from a
//!   fixed table, and nothing reads a body to guess one.

use std::ops::Range;

use crate::language::Language;

/// The longest language word read from a `#+begin_src` line: a longer one names no grammar here.
const MAX_NAME_BYTES: usize = 16;

/// A src block whose language word names a grammar oso has, as [`oso_core::org::SrcBlock`]
/// has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Src {
    /// From its `#+begin_src` line's start to its `#+end_src` line's end, without that line's
    /// break: what [`oso_core::org::MAX_SRC_BYTES`] measures.
    pub(super) block: Range<usize>,
    /// Its lines between the two, each with its line break.
    pub(super) body: Range<usize>,
    pub(super) language: Language,
}

/// If `line` opens a src block, its language word's bytes in the line, if it has one: as
/// [`oso_core::org::Outline`] reads them, which a test holds it to.
#[expect(
    clippy::option_option,
    reason = "whether the line opens a src block, then whether it names a language"
)]
pub(super) fn src_language(line: &str) -> Option<Option<Range<usize>>> {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let rest = &line[indent..];
    let head = rest.get(.."#+begin_src".len())?;
    if !head.eq_ignore_ascii_case("#+begin_src") {
        return None;
    }
    let after = indent + head.len();
    // The name ends here, or it is another block's, such as `#+begin_srcx`.
    match line.as_bytes().get(after) {
        None => return Some(None),
        Some(byte) if byte.is_ascii_whitespace() => {}
        Some(_) => return None,
    }
    let start = line.len() - line[after..].trim_start().len();
    let len = line[start..]
        .find(char::is_whitespace)
        .unwrap_or(line.len() - start);
    Some((len > 0).then_some(start..start + len))
}

/// The grammar an Org src block's language word names, ignoring ASCII case: Org's own names for
/// the languages oso parses, those `org-src-lang-modes` maps to a mode and those that name a
/// mode `<word>-mode` (ADR 0228, step 4). `markdown` and any other word name none.
pub(super) fn block_language(word: &str) -> Option<Language> {
    if word.len() > MAX_NAME_BYTES {
        return None;
    }
    let mut name = [0; MAX_NAME_BYTES];
    let name = &mut name[..word.len()];
    name.copy_from_slice(word.as_bytes());
    name.make_ascii_lowercase();
    match &*name {
        b"emacs-lisp" | b"elisp" => Some(Language::Elisp),
        // Org opens all four in `sh-mode`; its other shells are not POSIX ones.
        b"sh" | b"shell" | b"bash" | b"zsh" => Some(Language::Bash),
        b"toml" => Some(Language::Toml),
        b"json" => Some(Language::Json),
        b"lua" => Some(Language::Lua),
        b"dart" => Some(Language::Dart),
        b"swift" => Some(Language::Swift),
        b"python" | b"py" | b"python3" => Some(Language::Python),
        b"dockerfile" | b"docker" | b"containerfile" => Some(Language::Dockerfile),
        b"make" | b"makefile" => Some(Language::Make),
        b"just" | b"justfile" => Some(Language::Just),
        b"java" => Some(Language::Java),
        b"csharp" | b"cs" => Some(Language::CSharp),
        b"kotlin" => Some(Language::Kotlin),
        b"haskell" | b"hs" => Some(Language::Haskell),
        b"ocaml" | b"ml" => Some(Language::Ocaml),
        b"php" => Some(Language::PhpOnly),
        b"js" | b"javascript" => Some(Language::JavaScript),
        b"ts" | b"typescript" => Some(Language::TypeScript),
        b"tsx" => Some(Language::Tsx),
        b"yaml" => Some(Language::Yaml),
        b"html" => Some(Language::Html),
        b"vue" => Some(Language::Vue),
        b"css" => Some(Language::Css),
        b"scss" => Some(Language::Scss),
        b"terraform" | b"hcl" | b"tf" => Some(Language::Terraform),
        b"graphql" | b"gql" => Some(Language::Graphql),
        b"perl" => Some(Language::Perl),
        b"latex" | b"tex" => Some(Language::Latex),
        b"c" => Some(Language::C),
        b"c++" | b"cpp" => Some(Language::Cpp),
        b"ruby" => Some(Language::Ruby),
        b"rust" => Some(Language::Rust),
        b"go" => Some(Language::Go),
        name if super::super::xml::names(name) => Some(Language::Xml),
        name if super::super::cabal::names(name) => Some(Language::Cabal),
        name if super::super::dune::names(name) => Some(Language::Dune),
        name if super::super::opam::names(name) => Some(Language::Opam),
        name if super::super::groovy::names(name) => Some(Language::Groovy),
        name if super::super::objc::names(name) => Some(Language::ObjectiveC),
        name if super::super::sql::names(name) => Some(Language::Sql),
        name => super::super::csv::named(name),
    }
}
