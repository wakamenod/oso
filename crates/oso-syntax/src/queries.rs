//! oso's highlight and definitions queries, compiled into the binary, each compiled at its language's first use
//! on the worker and kept for the session (ADR 0111). Nothing is loaded at run time.
//!
//! Must not depend on: `document`; documents borrow the queries, which own none of them.
//!
//! - Each query file names one of oso's highlight classes in every capture, so a capture maps
//!   to a [`Highlight`] by its name alone. A definitions query's captures are its kinds and
//!   `@name`, and those whose name starts with `_`, which only a predicate reads.
//! - Predicates are only those tree-sitter's crate evaluates itself, with `regex`: `#eq?`,
//!   `#match?` and `#any-of?`. A unit test rejects any other.

use oso_core::syntax::{DefunKind, Highlight};
use tree_sitter::Query;

pub(crate) use host::Host;

use crate::language::Language;
use crate::language::Language::{
    Blade, Cabal, Csv, Diff, Dune, Graphql, Groovy, Latex, Literate, Menhir, ObjectiveC, Ocamllex,
    Opam, Org, Perl, Scss, Sql, Terraform, Vue, Xml,
};

const RUST: &str = include_str!("../queries/rust/highlights.scm");
const MARKDOWN: &str = include_str!("../queries/markdown/highlights.scm");
const MARKDOWN_INLINE: &str = include_str!("../queries/markdown_inline/highlights.scm");
const TOML: &str = include_str!("../queries/toml/highlights.scm");
const GO: &str = include_str!("../queries/go/highlights.scm");
// JavaScript, TypeScript and TSX share the ecma part, after the more specific ones: of two
// captures with the same span the first pattern wins, a parent's and its child's too (`paint`).
// TypeScript's `void` is a predefined type only because the typescript part comes before the
// ecma part's keyword `"void"` (ADR 0147).
const JAVASCRIPT: &str = concat!(
    include_str!("../queries/jsx/highlights.scm"),
    include_str!("../queries/ecma/highlights.scm"),
);
const TYPESCRIPT: &str = concat!(
    include_str!("../queries/typescript/highlights.scm"),
    include_str!("../queries/ecma/highlights.scm"),
);
const TSX: &str = concat!(
    include_str!("../queries/typescript/highlights.scm"),
    include_str!("../queries/jsx/highlights.scm"),
    include_str!("../queries/ecma/highlights.scm"),
);
const HTML: &str = include_str!("../queries/html/highlights.scm");
const CSS: &str = include_str!("../queries/css/highlights.scm");
const JSON: &str = include_str!("../queries/json/highlights.scm");
const YAML: &str = include_str!("../queries/yaml/highlights.scm");
// C and C++ share the c part, C++'s own part first (ADR 0192).
const C: &str = include_str!("../queries/c/highlights.scm");
const CPP: &str = concat!(
    include_str!("../queries/cpp/highlights.scm"),
    include_str!("../queries/c/highlights.scm"),
);
const RUBY: &str = include_str!("../queries/ruby/highlights.scm");
const BASH: &str = include_str!("../queries/bash/highlights.scm");
const ELISP: &str = include_str!("../queries/elisp/highlights.scm");
const LUA: &str = include_str!("../queries/lua/highlights.scm");
const DART: &str = include_str!("../queries/dart/highlights.scm");
const SWIFT: &str = include_str!("../queries/swift/highlights.scm");
const PYTHON: &str = include_str!("../queries/python/highlights.scm");
const DOCKERFILE: &str = include_str!("../queries/dockerfile/highlights.scm");
const MAKE: &str = include_str!("../queries/make/highlights.scm");
const JUST: &str = include_str!("../queries/just/highlights.scm");
const JAVA: &str = include_str!("../queries/java/highlights.scm");
// A file's and a fence's grammars have the same nodes (ADR 0366).
const PHP: &str = include_str!("../queries/php/highlights.scm");
const KOTLIN: &str = include_str!("../queries/kotlin/highlights.scm");

/// Finds, in Markdown's block tree, the text another grammar parses, as the grammar's own injection
/// query does: the inline grammar's text, and fenced code blocks, whose info string may name a language.
const MARKDOWN_INJECTIONS: &str =
    "[(inline) (pipe_table_cell)] @inline\n(fenced_code_block) @fence";

/// Finds, in HTML's tree, the elements whose text another grammar, by their start tag, may parse (ADR 0157).
const HTML_INJECTIONS: &str = "[(script_element) (style_element)] @embedded";

/// Finds, in a Dockerfile's tree, the instructions that may run a shell command (ADR 0349).
const DOCKERFILE_INJECTIONS: &str =
    "[(run_instruction) (cmd_instruction) (entrypoint_instruction)] @command";

/// Finds, in a Justfile's tree, the text a shell or a recipe's interpreter runs (ADR 0349): a
/// recipe's lines, its whole body, which may start with `#!`, and a backtick's command. The rule of
/// `document/shell/just.rs` says what in it is read.
const JUST_INJECTIONS: &str = "[(recipe_body) (recipe_line) (backtick)] @code";

/// Finds, in a Makefile's tree, the text a shell runs (ADR 0349): a recipe's line, `$(shell …)`
/// and the value of `!=`.
const MAKE_INJECTIONS: &str = "[(shell_text) (shell_command)] @command";

/// Finds, in PHP's tree, the texts whose name may be a language's (ADR 0366).
const PHP_INJECTIONS: &str = "[(heredoc) (nowdoc)] @code";

/// What C#'s grammar reads as one token: the branches of an `#if` after the first (ADR 0390).
const CSHARP_INJECTIONS: &str = "(preproc_else) @code";

/// Finds, in JavaScript's and TypeScript's trees, the template strings in GraphQL (ADR 0388): one with a tag, one a
/// function of that name takes first, and one after a comment that names it.
const SCRIPT_INJECTIONS: &str = r#"
((call_expression
  function: (identifier) @_tag
  arguments: [(template_string) @code (arguments . (template_string) @code)])
 (#any-of? @_tag "gql" "graphql"))
((comment) @_tag . (template_string) @code
 (#match? @_tag "^/\\*\\s*(GraphQL|graphql)\\s*\\*/$"))
"#;

// The definitions each grammar's defuns are (ADR 0190, step 7). TypeScript's and TSX's put the
// typescript part before the part they share with JavaScript, and C++'s the cpp part before the
// part it shares with C (ADR 0192).
const RUST_DEFINITIONS: &str = include_str!("../queries/rust/definitions.scm");
const GO_DEFINITIONS: &str = include_str!("../queries/go/definitions.scm");
const JAVASCRIPT_DEFINITIONS: &str = include_str!("../queries/ecma/definitions.scm");
const TYPESCRIPT_DEFINITIONS: &str = concat!(
    include_str!("../queries/typescript/definitions.scm"),
    include_str!("../queries/ecma/definitions.scm"),
);
const C_DEFINITIONS: &str = include_str!("../queries/c/definitions.scm");
const CPP_DEFINITIONS: &str = concat!(
    include_str!("../queries/cpp/definitions.scm"),
    include_str!("../queries/c/definitions.scm"),
);
const RUBY_DEFINITIONS: &str = include_str!("../queries/ruby/definitions.scm");
const BASH_DEFINITIONS: &str = include_str!("../queries/bash/definitions.scm");
const ELISP_DEFINITIONS: &str = include_str!("../queries/elisp/definitions.scm");
const LUA_DEFINITIONS: &str = include_str!("../queries/lua/definitions.scm");
const DART_DEFINITIONS: &str = include_str!("../queries/dart/definitions.scm");
const SWIFT_DEFINITIONS: &str = include_str!("../queries/swift/definitions.scm");
const PYTHON_DEFINITIONS: &str = include_str!("../queries/python/definitions.scm");
const DOCKERFILE_DEFINITIONS: &str = include_str!("../queries/dockerfile/definitions.scm");
const MAKE_DEFINITIONS: &str = include_str!("../queries/make/definitions.scm");
const JUST_DEFINITIONS: &str = include_str!("../queries/just/definitions.scm");
const JAVA_DEFINITIONS: &str = include_str!("../queries/java/definitions.scm");
const CSHARP: &str = include_str!("../queries/csharp/highlights.scm");
const CSHARP_DEFINITIONS: &str = include_str!("../queries/csharp/definitions.scm");
const PHP_DEFINITIONS: &str = include_str!("../queries/php/definitions.scm");
const KOTLIN_DEFINITIONS: &str = include_str!("../queries/kotlin/definitions.scm");
// Of both grammars, which name what they share alike (ADR 0378).
const OCAML_INTERFACE: &str = include_str!("../queries/ocaml/highlights.scm");
const OCAML: &str = concat!(
    include_str!("../queries/ocaml/highlights.scm"),
    include_str!("../queries/ocaml/implementation.scm"),
);
const HASKELL: &str = include_str!("../queries/haskell/highlights.scm");
const HASKELL_DEFINITIONS: &str = include_str!("../queries/haskell/definitions.scm");

/// A query once compiled, with the class each of its captures names; or the note that it
/// could not be.
enum Compiled {
    Ready(Prepared),
    Broken,
}

/// A compiled query and the class of each capture, by capture index; in a definitions query,
/// the kind of defun each capture names, and which capture is a defun's name.
pub(crate) struct Prepared {
    pub(crate) query: Query,
    pub(crate) classes: Vec<Option<Highlight>>,
    /// The capture `@plain`: a part of a wider capture left plain.
    pub(crate) plain: Option<u32>,
    pub(crate) kinds: Vec<Option<DefunKind>>,
    pub(crate) name: Option<u32>,
    /// The capture `@top`: its match counts only where the node stands directly in the file.
    pub(crate) top: Option<u32>,
}

/// The compiled highlight queries, one per language. The worker owns it and lends it to each
/// document; [`Queries::new`] compiles nothing.
pub struct Queries {
    /// By [`slot`].
    compiled: [Option<Compiled>; Kind::ALL.len()],
}

/// Which query of a language: its highlights, the one that finds the text other grammars
/// parse in a host's tree, or the one that finds its defuns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Highlights(Language),
    Injections(Host),
    Definitions(Defined),
}

/// A language whose defuns a query finds (ADR 0190, step 7); the others' are found by their
/// lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Defined {
    Rust,
    Go,
    JavaScript,
    TypeScript,
    Tsx,
    C,
    Cpp,
    Ruby,
    Bash,
    Elisp,
    Lua,
    Dart,
    Swift,
    Python,
    Dockerfile,
    Make,
    Just,
    Java,
    CSharp,
    Kotlin,
    Php,
    Haskell,
}

impl Defined {
    /// Every one, once each.
    const ALL: [Self; 22] = [
        Self::Rust,
        Self::Go,
        Self::JavaScript,
        Self::TypeScript,
        Self::Tsx,
        Self::C,
        Self::Cpp,
        Self::Ruby,
        Self::Bash,
        Self::Elisp,
        Self::Lua,
        Self::Dart,
        Self::Swift,
        Self::Python,
        Self::Dockerfile,
        Self::Make,
        Self::Just,
        Self::Java,
        Self::CSharp,
        Self::Kotlin,
        Self::Php,
        Self::Haskell,
    ];

    /// The one `language` is, if a query finds its defuns.
    pub(crate) fn of(language: Language) -> Option<Self> {
        match language {
            Language::Rust => Some(Self::Rust),
            Language::Go => Some(Self::Go),
            Language::JavaScript => Some(Self::JavaScript),
            Language::TypeScript => Some(Self::TypeScript),
            Language::Tsx => Some(Self::Tsx),
            Language::C => Some(Self::C),
            Language::Cpp => Some(Self::Cpp),
            Language::Ruby => Some(Self::Ruby),
            Language::Bash => Some(Self::Bash),
            Language::Elisp => Some(Self::Elisp),
            Language::Lua => Some(Self::Lua),
            Language::Dart => Some(Self::Dart),
            Language::Swift => Some(Self::Swift),
            Language::Python => Some(Self::Python),
            Language::Dockerfile => Some(Self::Dockerfile),
            Language::Make => Some(Self::Make),
            Language::Just => Some(Self::Just),
            Language::Java => Some(Self::Java),
            Language::CSharp => Some(Self::CSharp),
            Language::Kotlin => Some(Self::Kotlin),
            Language::Php => Some(Self::Php),
            Language::Haskell => Some(Self::Haskell),
            // `document::defuns::ocaml` walks the tree (ADR 0378).
            Language::Ocaml
            | Language::OcamlInterface
            | Language::Markdown
            | Language::MarkdownInline
            | Language::Toml
            | Language::Html
            | Language::Css
            | Language::Json
            | Language::Yaml
            | Language::PhpOnly
            | Language::Org
            | Language::Diff
            | Language::Sql
            | Language::Xml
            | Language::Groovy
            | Language::Cabal
            | Language::Dune
            | Language::Opam
            | Language::Scss
            | Language::Terraform
            | Language::Graphql
            | Language::Perl
            | Language::Latex
            | Language::Ocamllex
            | Language::Menhir
            | Language::Vue
            | Language::Blade
            | Language::Literate
            | Language::ObjectiveC
            | Language::Csv(_) => None,
        }
    }
}

impl Kind {
    /// Every query, once each: each language's highlights, then each host's injections, then
    /// each definitions query.
    pub(crate) const ALL: [Self; Language::ALL.len() + Host::ALL.len() + Defined::ALL.len()] = {
        let hosts = Language::ALL.len();
        let defined = hosts + Host::ALL.len();
        let mut all = [Self::Injections(Host::Markdown);
            Language::ALL.len() + Host::ALL.len() + Defined::ALL.len()];
        let mut at = 0;
        while at < hosts {
            all[at] = Self::Highlights(Language::ALL[at]);
            at += 1;
        }
        while at < defined {
            all[at] = Self::Injections(Host::ALL[at - hosts]);
            at += 1;
        }
        while at < all.len() {
            all[at] = Self::Definitions(Defined::ALL[at - defined]);
            at += 1;
        }
        all
    };
}

impl Default for Queries {
    fn default() -> Queries {
        // The standard library's `Default` stops at arrays of 32.
        Self {
            compiled: [const { None }; Kind::ALL.len()],
        }
    }
}

impl Queries {
    /// No query compiled yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Compiles the query if it is not yet, and says whether it compiled; Org has none.
    pub(crate) fn prepare(&mut self, kind: Kind) -> bool {
        let Some(slot) = slot(kind) else {
            return false;
        };
        let compiled = self.compiled[slot].get_or_insert_with(|| {
            let Some((grammar, source)) = source(kind) else {
                return Compiled::Broken;
            };
            // A unit test compiles every query, so this fails only with a broken build.
            match Query::new(&grammar, source) {
                Ok(query) => {
                    let classes = query
                        .capture_names()
                        .iter()
                        .map(|name| class(name))
                        .collect();
                    let kinds = query
                        .capture_names()
                        .iter()
                        .map(|name| defun_kind(name))
                        .collect();
                    let name = query.capture_index_for_name("name");
                    let top = query.capture_index_for_name("top");
                    let plain = query.capture_index_for_name("plain");
                    Compiled::Ready(Prepared {
                        query,
                        classes,
                        plain,
                        kinds,
                        name,
                        top,
                    })
                }
                Err(_) => Compiled::Broken,
            }
        });
        matches!(compiled, Compiled::Ready(_))
    }

    /// Whether [`Self::prepare`] has tried to compile the query, whether or not it compiled: a
    /// query that cannot be, Org's, counts as tried.
    pub(crate) fn tried(&self, kind: Kind) -> bool {
        slot(kind).is_none_or(|slot| self.compiled[slot].is_some())
    }

    /// The query, once [`Self::prepare`] compiled it.
    pub(crate) fn get(&self, kind: Kind) -> Option<&Prepared> {
        match &self.compiled[slot(kind)?] {
            Some(Compiled::Ready(prepared)) => Some(prepared),
            Some(Compiled::Broken) | None => None,
        }
    }
}

/// Where a query is kept in [`Queries`], each in its own place; none for a language with no grammar.
fn slot(kind: Kind) -> Option<usize> {
    Some(match kind {
        Kind::Highlights(Language::Rust) => 0,
        Kind::Highlights(Language::Markdown) => 1,
        Kind::Highlights(Language::MarkdownInline) => 2,
        Kind::Highlights(Language::Toml) => 3,
        Kind::Injections(Host::Markdown) => 4,
        Kind::Highlights(Language::Go) => 5,
        Kind::Highlights(Language::JavaScript) => 6,
        Kind::Highlights(Language::TypeScript) => 7,
        Kind::Highlights(Language::Tsx) => 8,
        Kind::Highlights(Language::Html) => 9,
        Kind::Highlights(Language::Css) => 10,
        Kind::Highlights(Language::Json) => 11,
        Kind::Highlights(Language::Yaml) => 12,
        Kind::Injections(Host::Html) => 13,
        Kind::Definitions(Defined::Rust) => 14,
        Kind::Definitions(Defined::Go) => 15,
        Kind::Definitions(Defined::JavaScript) => 16,
        Kind::Definitions(Defined::TypeScript) => 17,
        Kind::Definitions(Defined::Tsx) => 18,
        Kind::Highlights(Language::C) => 19,
        Kind::Highlights(Language::Cpp) => 20,
        Kind::Definitions(Defined::C) => 21,
        Kind::Definitions(Defined::Cpp) => 22,
        Kind::Highlights(Language::Ruby) => 23,
        Kind::Definitions(Defined::Ruby) => 24,
        Kind::Highlights(Language::Bash) => 25,
        Kind::Definitions(Defined::Bash) => 26,
        Kind::Highlights(Language::Elisp) => 27,
        Kind::Definitions(Defined::Elisp) => 28,
        Kind::Highlights(Language::Lua) => 29,
        Kind::Definitions(Defined::Lua) => 30,
        Kind::Highlights(Language::Dart) => 31,
        Kind::Definitions(Defined::Dart) => 32,
        Kind::Highlights(Language::Swift) => 33,
        Kind::Definitions(Defined::Swift) => 34,
        Kind::Highlights(Language::Python) => 35,
        Kind::Definitions(Defined::Python) => 36,
        Kind::Highlights(Language::Dockerfile) => 37,
        Kind::Injections(Host::Dockerfile) => 38,
        Kind::Definitions(Defined::Dockerfile) => 39,
        Kind::Highlights(Language::Make) => 40,
        Kind::Injections(Host::Make) => 41,
        Kind::Definitions(Defined::Make) => 42,
        Kind::Highlights(Language::Just) => 43,
        Kind::Injections(Host::Just) => 44,
        Kind::Definitions(Defined::Just) => 45,
        Kind::Highlights(Language::Java) => 46,
        Kind::Definitions(Defined::Java) => 47,
        Kind::Highlights(Language::Kotlin) => 48,
        Kind::Definitions(Defined::Kotlin) => 49,
        Kind::Highlights(Language::Php) => 50,
        Kind::Highlights(Language::PhpOnly) => 51,
        Kind::Injections(Host::Php) => 52,
        Kind::Definitions(Defined::Php) => 53,
        Kind::Highlights(Language::Haskell) => 54,
        Kind::Definitions(Defined::Haskell) => 55,
        Kind::Highlights(Language::Ocaml) => 56,
        Kind::Highlights(Language::OcamlInterface) => 57,
        Kind::Injections(Host::JavaScript) => 58,
        Kind::Injections(Host::TypeScript) => 59,
        Kind::Injections(Host::Tsx) => 60,
        Kind::Highlights(Language::CSharp) => 61,
        Kind::Definitions(Defined::CSharp) => 62,
        Kind::Injections(Host::CSharp) => 63,
        Kind::Highlights(
            Sql | Xml | Groovy | Cabal | Dune | Opam | Scss | Terraform | ObjectiveC | Csv(_),
        )
        | Kind::Highlights(Graphql | Latex | Perl)
        | Kind::Highlights(Org | Diff | Vue | Blade | Literate | Ocamllex | Menhir) => return None,
    })
}

/// The grammar a query is for, and its text; none for Org, which has no grammar.
fn source(kind: Kind) -> Option<(tree_sitter::Language, &'static str)> {
    let (language, text) = match kind {
        Kind::Highlights(Language::Rust) => (Language::Rust, RUST),
        Kind::Highlights(Language::Markdown) => (Language::Markdown, MARKDOWN),
        Kind::Highlights(Language::MarkdownInline) => (Language::MarkdownInline, MARKDOWN_INLINE),
        Kind::Highlights(Language::Toml) => (Language::Toml, TOML),
        Kind::Injections(Host::Markdown) => (Language::Markdown, MARKDOWN_INJECTIONS),
        Kind::Highlights(Language::Go) => (Language::Go, GO),
        Kind::Highlights(Language::JavaScript) => (Language::JavaScript, JAVASCRIPT),
        Kind::Highlights(Language::TypeScript) => (Language::TypeScript, TYPESCRIPT),
        Kind::Highlights(Language::Tsx) => (Language::Tsx, TSX),
        Kind::Highlights(Language::Html) => (Language::Html, HTML),
        Kind::Highlights(Language::Css) => (Language::Css, CSS),
        Kind::Highlights(Language::Json) => (Language::Json, JSON),
        Kind::Highlights(Language::Yaml) => (Language::Yaml, YAML),
        Kind::Injections(Host::Html) => (Language::Html, HTML_INJECTIONS),
        Kind::Definitions(Defined::Rust) => (Language::Rust, RUST_DEFINITIONS),
        Kind::Definitions(Defined::Go) => (Language::Go, GO_DEFINITIONS),
        Kind::Definitions(Defined::JavaScript) => (Language::JavaScript, JAVASCRIPT_DEFINITIONS),
        Kind::Definitions(Defined::TypeScript) => (Language::TypeScript, TYPESCRIPT_DEFINITIONS),
        Kind::Definitions(Defined::Tsx) => (Language::Tsx, TYPESCRIPT_DEFINITIONS),
        Kind::Highlights(Language::C) => (Language::C, C),
        Kind::Highlights(Language::Cpp) => (Language::Cpp, CPP),
        Kind::Definitions(Defined::C) => (Language::C, C_DEFINITIONS),
        Kind::Definitions(Defined::Cpp) => (Language::Cpp, CPP_DEFINITIONS),
        Kind::Highlights(Language::Ruby) => (Language::Ruby, RUBY),
        Kind::Definitions(Defined::Ruby) => (Language::Ruby, RUBY_DEFINITIONS),
        Kind::Highlights(Language::Bash) => (Language::Bash, BASH),
        Kind::Definitions(Defined::Bash) => (Language::Bash, BASH_DEFINITIONS),
        Kind::Highlights(Language::Elisp) => (Language::Elisp, ELISP),
        Kind::Definitions(Defined::Elisp) => (Language::Elisp, ELISP_DEFINITIONS),
        Kind::Highlights(Language::Lua) => (Language::Lua, LUA),
        Kind::Definitions(Defined::Lua) => (Language::Lua, LUA_DEFINITIONS),
        Kind::Highlights(Language::Dart) => (Language::Dart, DART),
        Kind::Definitions(Defined::Dart) => (Language::Dart, DART_DEFINITIONS),
        Kind::Highlights(Language::Swift) => (Language::Swift, SWIFT),
        Kind::Definitions(Defined::Swift) => (Language::Swift, SWIFT_DEFINITIONS),
        Kind::Highlights(Language::Python) => (Language::Python, PYTHON),
        Kind::Definitions(Defined::Python) => (Language::Python, PYTHON_DEFINITIONS),
        Kind::Highlights(Language::Dockerfile) => (Language::Dockerfile, DOCKERFILE),
        Kind::Injections(Host::Dockerfile) => (Language::Dockerfile, DOCKERFILE_INJECTIONS),
        Kind::Definitions(Defined::Dockerfile) => (Language::Dockerfile, DOCKERFILE_DEFINITIONS),
        Kind::Highlights(Language::Make) => (Language::Make, MAKE),
        Kind::Injections(Host::Make) => (Language::Make, MAKE_INJECTIONS),
        Kind::Definitions(Defined::Make) => (Language::Make, MAKE_DEFINITIONS),
        Kind::Highlights(Language::Just) => (Language::Just, JUST),
        Kind::Injections(Host::Just) => (Language::Just, JUST_INJECTIONS),
        Kind::Definitions(Defined::Just) => (Language::Just, JUST_DEFINITIONS),
        Kind::Highlights(Language::Java) => (Language::Java, JAVA),
        Kind::Definitions(Defined::Java) => (Language::Java, JAVA_DEFINITIONS),
        Kind::Highlights(Language::CSharp) => (Language::CSharp, CSHARP),
        Kind::Definitions(Defined::CSharp) => (Language::CSharp, CSHARP_DEFINITIONS),
        Kind::Highlights(Language::Kotlin) => (Language::Kotlin, KOTLIN),
        Kind::Definitions(Defined::Kotlin) => (Language::Kotlin, KOTLIN_DEFINITIONS),
        Kind::Highlights(Language::Php) => (Language::Php, PHP),
        Kind::Highlights(Language::PhpOnly) => (Language::PhpOnly, PHP),
        Kind::Injections(Host::Php) => (Language::Php, PHP_INJECTIONS),
        Kind::Definitions(Defined::Php) => (Language::Php, PHP_DEFINITIONS),
        Kind::Highlights(Language::Haskell) => (Language::Haskell, HASKELL),
        Kind::Definitions(Defined::Haskell) => (Language::Haskell, HASKELL_DEFINITIONS),
        Kind::Highlights(Language::Ocaml) => (Language::Ocaml, OCAML),
        Kind::Highlights(Language::OcamlInterface) => (Language::OcamlInterface, OCAML_INTERFACE),
        Kind::Injections(Host::JavaScript) => (Language::JavaScript, SCRIPT_INJECTIONS),
        Kind::Injections(Host::TypeScript) => (Language::TypeScript, SCRIPT_INJECTIONS),
        Kind::Injections(Host::Tsx) => (Language::Tsx, SCRIPT_INJECTIONS),
        Kind::Injections(Host::CSharp) => (Language::CSharp, CSHARP_INJECTIONS),
        Kind::Highlights(
            Sql | Xml | Groovy | Cabal | Dune | Opam | Scss | Terraform | ObjectiveC | Csv(_),
        )
        | Kind::Highlights(Graphql | Latex | Perl)
        | Kind::Highlights(Org | Diff | Vue | Blade | Literate | Ocamllex | Menhir) => return None,
    };
    Some((language.grammar()?, text))
}

/// The class a capture names, or none for a name that is not one.
pub(crate) fn class(capture: &str) -> Option<Highlight> {
    Some(match capture {
        "comment" => Highlight::Comment,
        "string" => Highlight::String,
        "keyword" => Highlight::Keyword,
        "type" => Highlight::Type,
        "function" => Highlight::Function,
        "constant" => Highlight::Constant,
        "property" => Highlight::Property,
        "macro" => Highlight::Macro,
        "heading" => Highlight::Heading,
        "strong" => Highlight::Strong,
        "emphasis" => Highlight::PlainEmphasis,
        "link" => Highlight::Link,
        "markup" => Highlight::Markup,
        _ => return None,
    })
}

/// The kind of defun a capture names, `@definition.<kind>`, or none for one that names none.
pub(crate) fn defun_kind(capture: &str) -> Option<DefunKind> {
    Some(match capture.strip_prefix("definition.")? {
        "function" => DefunKind::Function,
        "method" => DefunKind::Method,
        "class" | "type" => DefunKind::Type,
        "interface" => DefunKind::Interface,
        "module" => DefunKind::Module,
        "implementation" => DefunKind::Implementation,
        "macro" => DefunKind::Macro,
        "constant" => DefunKind::Constant,
        "variable" => DefunKind::Variable,
        "preview" => DefunKind::Preview,
        "mark" => DefunKind::Mark,
        "annotation" => DefunKind::Annotation,
        "test" => DefunKind::Test,
        "case" => DefunKind::Case,
        "suite" => DefunKind::Suite,
        _ => return None,
    })
}

mod host;
#[cfg(test)]
mod tests;
