//! Markdown's fenced code: which fenced code blocks another grammar parses, and in which
//! language (ADR 0111); [`super::nested`] parses and paints them.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and the block tree, and runs
//! only on the worker.
//!
//! - A fence's language is the first word of its info string, the grammar's `language` node:
//!   `rust` and `rs` are Rust's, `toml` TOML's, `go` and `golang` Go's, `js`, `javascript`,
//!   `jsx`, `mjs` and `cjs` JavaScript's, `ts`, `typescript`, `mts` and `cts` TypeScript's, and
//!   `tsx` TSX's (ADR 0147); `html`, `htm` and `xhtml` HTML's, `css` CSS's, `json` and `jsonc`
//!   JSON's, and `yaml` and `yml` YAML's (ADR 0157); `c` and `h` C's, `cpp`, `c++`, `cc`,
//!   `cxx` and `hpp` C++'s, `rb` and `ruby` Ruby's, and `sh`, `bash`, `shell`, `shellscript`
//!   and `zsh` Bash's, but not `console`, which holds prompts and output (ADR 0192);
//!   `emacs-lisp` and `elisp` Emacs Lisp's, and `lua` Lua's (ADR 0228); `dart` Dart's (ADR
//!   0343); `swift` Swift's (ADR 0346); `python`, `py` and
//!   `python3` Python's, but not `pycon`, which holds prompts and output (ADR 0347); `dockerfile`,
//!   `docker` and `containerfile` a Dockerfile's, and `make` and `makefile` a Makefile's (ADR
//!   0349); `sql`, `sqlite`, `postgresql`, `postgres`, `pgsql`, `psql`, `mysql`, `mariadb` and
//!   `plpgsql` SQL's (ADR 0348); `php` PHP's (ADR 0366); `haskell` and `hs` Haskell's (ADR 0375); ignoring ASCII case. An HTML fence's `<script>` and `<style>` stay
//!   plain, and a Dockerfile's commands and a Makefile's recipes: code embedded in a fence's
//!   code is not parsed again.
//!   Any other, and a fence with none, stays plain, as does an indented code block. A fence only
//!   picks one of the compiled-in grammars, and nothing reads its content to guess one.
//! - The content of a fence longer than [`MAX_FENCE_BYTES`], its delimiter lines too, stays
//!   plain (its delimiters and info string are still markup), so that the
//!   piece that holds it stays small: a piece widens to the whole of each fence it meets, as typing
//!   inside a fence (opening a block comment) can change its highlights to its end, while the
//!   block tree changes only that line.
//! - Children are walked with a `TreeCursor`, never by recursion.

use oso_core::rope::Rope;
use tree_sitter::Node;

use super::nested::short_text;
use crate::language::Language;

/// The block grammar's node for a fenced code block.
pub(super) const KIND: &str = "fenced_code_block";

/// The longest fence highlighted with its language, in bytes, its delimiter lines too: about 400
/// lines of Rust, parsed and highlighted in under a millisecond (ADR 0111, as built).
pub(crate) const MAX_FENCE_BYTES: usize = 16 << 10;

/// The longest language name read from an info string: longer ones name no grammar here.
const MAX_NAME_BYTES: usize = 16;

/// The content of `node`, if it is a fenced code block short enough whose info string names a
/// language oso injects, with that language.
pub(super) fn injectable<'tree>(text: &Rope, node: Node<'tree>) -> Option<(Node<'tree>, Language)> {
    if node.kind() != KIND || node.byte_range().len() > MAX_FENCE_BYTES {
        return None;
    }
    let (mut language, mut content) = (None, None);
    let mut cursor = node.walk();
    if cursor.goto_first_child() {
        loop {
            let child = cursor.node();
            match child.kind() {
                "info_string" => language = child.named_child(0).and_then(|name| named(text, name)),
                "code_fence_content" => content = Some(child),
                _ => {}
            }
            if !cursor.goto_next_sibling() {
                break;
            }
        }
    }
    let (content, language) = (content?, language?);
    Some((content, php(text, content, language)))
}

/// PHP's grammar for a file where `content` starts with `<?`, as then it is a file's (ADR 0366): most
/// PHP in Markdown has no such tag, and that grammar would take it for HTML's text.
fn php(text: &Rope, content: Node, language: Language) -> Language {
    let mut start = (text.chunks_in_range(content.byte_range()))
        .flat_map(str::bytes)
        .skip_while(u8::is_ascii_whitespace);
    if language == Language::PhpOnly && start.next() == Some(b'<') && start.next() == Some(b'?') {
        Language::Php
    } else {
        language
    }
}

/// The language `node`, an info string's first word, names, if oso injects it.
fn named(text: &Rope, node: Node) -> Option<Language> {
    let range = node.byte_range();
    if node.kind() != "language" || range.len() > MAX_NAME_BYTES {
        return None;
    }
    let mut name = [0; MAX_NAME_BYTES];
    let name = short_text(text, range, &mut name)?;
    name.make_ascii_lowercase();
    match &*name {
        b"rust" | b"rs" => Some(Language::Rust),
        b"toml" => Some(Language::Toml),
        b"go" | b"golang" => Some(Language::Go),
        b"js" | b"javascript" | b"jsx" | b"mjs" | b"cjs" => Some(Language::JavaScript),
        b"ts" | b"typescript" | b"mts" | b"cts" => Some(Language::TypeScript),
        b"tsx" => Some(Language::Tsx),
        b"html" | b"htm" | b"xhtml" => Some(Language::Html),
        b"vue" => Some(Language::Vue),
        b"css" => Some(Language::Css),
        b"scss" => Some(Language::Scss),
        b"terraform" | b"hcl" | b"tf" => Some(Language::Terraform),
        b"graphql" | b"gql" => Some(Language::Graphql),
        b"perl" | b"pl" => Some(Language::Perl),
        b"latex" | b"tex" => Some(Language::Latex),
        b"json" | b"jsonc" => Some(Language::Json),
        b"yaml" | b"yml" => Some(Language::Yaml),
        b"c" | b"h" => Some(Language::C),
        b"cpp" | b"c++" | b"cc" | b"cxx" | b"hpp" => Some(Language::Cpp),
        b"rb" | b"ruby" => Some(Language::Ruby),
        b"sh" | b"bash" | b"shell" | b"shellscript" | b"zsh" => Some(Language::Bash),
        b"emacs-lisp" | b"elisp" => Some(Language::Elisp),
        b"lua" => Some(Language::Lua),
        b"dart" => Some(Language::Dart),
        b"swift" => Some(Language::Swift),
        b"python" | b"py" | b"python3" => Some(Language::Python),
        b"dockerfile" | b"docker" | b"containerfile" => Some(Language::Dockerfile),
        b"make" | b"makefile" => Some(Language::Make),
        b"just" | b"justfile" => Some(Language::Just),
        b"java" => Some(Language::Java),
        b"csharp" | b"cs" | b"c#" => Some(Language::CSharp),
        b"kotlin" | b"kt" | b"kts" => Some(Language::Kotlin),
        b"php" => Some(Language::PhpOnly),
        b"haskell" | b"hs" => Some(Language::Haskell),
        b"ocaml" | b"ml" => Some(Language::Ocaml),
        name if super::xml::names(name) => Some(Language::Xml),
        name if super::cabal::names(name) => Some(Language::Cabal),
        name if super::dune::names(name) => Some(Language::Dune),
        name if super::opam::names(name) => Some(Language::Opam),
        name if super::groovy::names(name) => Some(Language::Groovy),
        name if super::objc::names(name) => Some(Language::ObjectiveC),
        name if super::sql::names(name) => Some(Language::Sql),
        name => super::csv::named(name),
    }
}
