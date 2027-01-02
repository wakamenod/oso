//! Which grammar a mode uses (ADR 0111). The grammars are compiled in, pinned to exact
//! versions; nothing is loaded at run time.
//!
//! Must not depend on: `document` or `edit`.

use std::path::Path;

use oso_core::buffer::Mode;
use oso_core::csv::{Form, Separator};

/// A grammar oso parses with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    /// Rust (`tree-sitter-rust`).
    Rust,
    /// Markdown's blocks: headings, lists, quotes and code blocks (`tree-sitter-md`).
    Markdown,
    /// Markdown's inline text, parsed one block's text at a time (`tree-sitter-md`).
    MarkdownInline,
    /// TOML (`tree-sitter-toml-ng`).
    Toml,
    /// Go (`tree-sitter-go`).
    Go,
    /// JavaScript, JSX among it (`tree-sitter-javascript`).
    JavaScript,
    /// TypeScript (`tree-sitter-typescript`).
    TypeScript,
    /// TypeScript with JSX, a grammar of its own (`tree-sitter-typescript`).
    Tsx,
    /// HTML (`tree-sitter-html`); the code in its `<script>` and `<style>` elements is parsed
    /// with JavaScript's, JSON's or CSS's grammar.
    Html,
    /// CSS (`tree-sitter-css`).
    Css,
    /// JSON, comments allowed (`tree-sitter-json`).
    Json,
    /// YAML (`tree-sitter-yaml`, built from oso's copy).
    Yaml,
    /// C (`tree-sitter-c`).
    C,
    /// C++ (`tree-sitter-cpp`).
    Cpp,
    /// Ruby (`tree-sitter-ruby`, built from oso's copy).
    Ruby,
    /// Bash, zsh's files too (`tree-sitter-bash`).
    Bash,
    /// Emacs Lisp (`tree-sitter-elisp`).
    Elisp,
    /// Lua (`tree-sitter-lua`, built from oso's copy).
    Lua,
    /// Dart (`tree-sitter-dart`, built from oso's copy).
    Dart,
    /// Swift (`tree-sitter-swift`, built from oso's copy).
    Swift,
    /// Python (`tree-sitter-python`, built from oso's copy).
    Python,
    /// Dockerfiles (`tree-sitter-containerfile`); the commands in them are parsed with Bash's
    /// grammar.
    Dockerfile,
    /// Makefiles (`tree-sitter-make`, built from oso's copy); the recipes in them are parsed with
    /// Bash's grammar.
    Make,
    /// Justfiles (`codebook-tree-sitter-just`); the recipes in them are parsed with Bash's
    /// grammar, or their interpreter's.
    Just,
    /// Java (`tree-sitter-java`).
    Java,
    /// C# (`tree-sitter-c-sharp`).
    CSharp,
    /// Kotlin (`tree-sitter-kotlin-codanna`).
    Kotlin,
    /// PHP, in a file: the HTML around it is plain (`tree-sitter-php`, built from oso's copy).
    Php,
    /// PHP with no `<?php` before it, as most fences have it (`tree-sitter-php`'s second grammar).
    PhpOnly,
    /// Haskell (`tree-sitter-haskell`, built from oso's copy).
    Haskell,
    /// An OCaml implementation (`tree-sitter-ocaml`, built from oso's copy).
    Ocaml,
    /// An OCaml interface, an `.mli` file (`tree-sitter-ocaml`'s second grammar).
    OcamlInterface,
    /// Org (ADR 0228): read by `oso_core::org`'s line parser, with no tree-sitter grammar.
    Org,
    /// A unified diff (ADR 0334): read by `oso_core::diff`'s line reader, with no tree-sitter
    /// grammar.
    Diff,
    /// SQL, in any dialect (ADR 0348): read by `oso_core::sql`'s reader, with no tree-sitter
    /// grammar.
    Sql,
    /// XML, in any vocabulary (ADR 0362): read by `oso_core::xml`'s reader, with no tree-sitter
    /// grammar.
    Xml,
    /// Groovy (ADR 0363): read by `oso_core::groovy`'s reader, with no tree-sitter grammar.
    Groovy,
    /// `.cabal` files and `cabal.project` (ADR 0375): read by `oso_core::cabal`'s reader, with no
    /// tree-sitter grammar.
    Cabal,
    /// A Vue component (ADR 0367): its parts read with the grammars of the languages they are in,
    /// with no grammar of its own.
    Vue,
    /// A Blade template (ADR 0372): its HTML and its PHP read with their grammars, and Blade's marks by
    /// `oso_core::blade`'s reader.
    Blade,
    /// dune's files (ADR 0378): read by `oso_core::dune`'s reader, with no tree-sitter grammar.
    Dune,
    /// opam's files (ADR 0378): read by `oso_core::opam`'s reader, with no tree-sitter grammar.
    Opam,
    /// SCSS (ADR 0386): read by `oso_core::scss`'s reader, with no tree-sitter grammar.
    Scss,
    /// HCL (ADR 0387): read by `oso_core::hcl`'s reader, with no tree-sitter grammar.
    Terraform,
    /// GraphQL (ADR 0388): read by `oso_core::graphql`'s reader, with no tree-sitter grammar.
    Graphql,
    /// Perl (ADR 0391): read by `oso_core::perl`'s reader, with no tree-sitter grammar.
    Perl,
    /// LaTeX (ADR 0389): read by `oso_core::latex`'s reader, with no tree-sitter grammar.
    Latex,
    /// ocamllex's files (ADR 0378): OCaml read with its grammar, and the rest by `oso_core::lexyacc`.
    Ocamllex,
    /// menhir's and ocamlyacc's files (ADR 0378), read as [`Self::Ocamllex`].
    Menhir,
    /// Literate Haskell (ADR 0375): its code read with Haskell's grammar, and found by `oso_core::literate`.
    Literate,
    /// Objective-C (ADR 0364): read by `oso_core::objc`'s reader, with no tree-sitter grammar.
    ObjectiveC,
    /// Rows of fields (ADR 0384), as their buffer says they are parted: read by `oso_core::csv`'s reader,
    /// with no tree-sitter grammar. [`Self::of`] gives a comma and a first row of names.
    Csv(Form),
}

impl Language {
    /// Every language with a tree-sitter grammar, once each: all but [`Self::Org`],
    /// [`Self::Diff`], [`Self::Sql`], [`Self::Xml`], [`Self::Groovy`], [`Self::Cabal`], [`Self::Dune`], [`Self::Opam`], [`Self::Scss`], [`Self::Terraform`], [`Self::Graphql`], [`Self::Perl`], [`Self::Latex`], [`Self::Ocamllex`],
    /// [`Self::Menhir`], [`Self::Vue`],
    /// [`Self::Blade`], [`Self::Literate`] and [`Self::ObjectiveC`].
    pub(crate) const ALL: [Self; 32] = [
        Self::Rust,
        Self::Markdown,
        Self::MarkdownInline,
        Self::Toml,
        Self::Go,
        Self::JavaScript,
        Self::TypeScript,
        Self::Tsx,
        Self::Html,
        Self::Css,
        Self::Json,
        Self::Yaml,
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
        Self::PhpOnly,
        Self::Haskell,
        Self::Ocaml,
        Self::OcamlInterface,
    ];

    /// The grammar a buffer in `mode` is parsed with, if any. Markdown's inline grammar is never
    /// a buffer's: it parses the text inside Markdown's blocks. A caller that knows the file asks
    /// [`Self::for_file`], as a mode may have two grammars.
    #[expect(
        clippy::too_many_lines,
        reason = "an arm for each mode, with no wildcard, so that a new mode says"
    )]
    pub fn of(mode: Mode) -> Option<Self> {
        match mode {
            Mode::Rust => Some(Self::Rust),
            // A native session's plan, edited before it is approved (ADR 0165, part 3d).
            Mode::Markdown | Mode::Plan => Some(Self::Markdown),
            Mode::Toml => Some(Self::Toml),
            Mode::Go => Some(Self::Go),
            Mode::JavaScript => Some(Self::JavaScript),
            Mode::TypeScript => Some(Self::TypeScript),
            Mode::Tsx => Some(Self::Tsx),
            Mode::Html => Some(Self::Html),
            Mode::Css => Some(Self::Css),
            Mode::Json => Some(Self::Json),
            Mode::Yaml => Some(Self::Yaml),
            Mode::C => Some(Self::C),
            Mode::Cpp => Some(Self::Cpp),
            Mode::Ruby => Some(Self::Ruby),
            // zsh's files too (ADR 0192).
            Mode::Bash => Some(Self::Bash),
            // ADR 0228.
            Mode::EmacsLisp => Some(Self::Elisp),
            Mode::Lua => Some(Self::Lua),
            Mode::Dart => Some(Self::Dart),
            Mode::Swift => Some(Self::Swift),
            Mode::Python => Some(Self::Python),
            Mode::Dockerfile => Some(Self::Dockerfile),
            Mode::Makefile => Some(Self::Make),
            Mode::Just => Some(Self::Just),
            Mode::Java => Some(Self::Java),
            Mode::CSharp => Some(Self::CSharp),
            Mode::Kotlin => Some(Self::Kotlin),
            Mode::Php => Some(Self::Php),
            Mode::Haskell => Some(Self::Haskell),
            Mode::Ocaml => Some(Self::Ocaml),
            Mode::Org => Some(Self::Org),
            Mode::Diff => Some(Self::Diff),
            Mode::Sql => Some(Self::Sql),
            Mode::Xml => Some(Self::Xml),
            Mode::Groovy => Some(Self::Groovy),
            Mode::Cabal => Some(Self::Cabal),
            Mode::Dune => Some(Self::Dune),
            Mode::Opam => Some(Self::Opam),
            Mode::Scss => Some(Self::Scss),
            Mode::Terraform => Some(Self::Terraform),
            Mode::Graphql => Some(Self::Graphql),
            Mode::Perl => Some(Self::Perl),
            Mode::Latex => Some(Self::Latex),
            Mode::Ocamllex => Some(Self::Ocamllex),
            Mode::Menhir => Some(Self::Menhir),
            Mode::Vue => Some(Self::Vue),
            Mode::Blade => Some(Self::Blade),
            Mode::LiterateHaskell => Some(Self::Literate),
            Mode::ObjectiveC => Some(Self::ObjectiveC),
            Mode::Csv => Some(Self::Csv(Form {
                separator: Separator::Comma,
                header: true,
            })),
            // A `.env` file is never parsed (ADR 0385).
            Mode::Fundamental
            | Mode::Dotenv
            | Mode::CopyList
            | Mode::CopyView
            | Mode::Brief
            | Mode::Composer
            | Mode::Worktrees
            | Mode::SpacePulls
            | Mode::SpaceFinish
            | Mode::SpaceDelete
            | Mode::SessionHosts
            | Mode::Report
            | Mode::PdfOutline
            | Mode::PdfOccur
            | Mode::SearchResults
            | Mode::Help
            | Mode::Review
            | Mode::ReviewFiles
            | Mode::ReviewCommits
            | Mode::Terminal
            | Mode::TerminalCopy
            | Mode::Page
            | Mode::PageText
            | Mode::Directory
            | Mode::GitStatus
            | Mode::GitGraph
            | Mode::GitBlame
            | Mode::GitPr
            | Mode::GitPrList
            | Mode::GitIssueList
            | Mode::GitIssue
            | Mode::GitCommit
            | Mode::GitPrMessage
            | Mode::ReviewMessage
            | Mode::GitLog
            | Mode::ShellOutput
            | Mode::Run
            | Mode::Tests
            | Mode::FlutterLog
            | Mode::DebugOutput
            | Mode::Debug
            | Mode::Device
            | Mode::Previews
            | Mode::Jejeje
            | Mode::Usage
            | Mode::SideQuestion
            | Mode::PageList
            | Mode::Tangle
            | Mode::Image(_)
            | Mode::Pdf
            | Mode::Conversation
            | Mode::RenamePreview
            | Mode::SessionMove
            | Mode::NativeSession
            | Mode::Request
            | Mode::Questions
            | Mode::Answer
            | Mode::Todo
            | Mode::Enghi
            | Mode::GitDiscarded
            | Mode::Sessions => None,
        }
    }

    /// The grammar the file at `path` is parsed with in `mode`, if any: [`Self::of`]'s, but for an
    /// OCaml interface, which its name alone tells (ADR 0378). With no path, an implementation's.
    pub fn for_file(mode: Mode, path: Option<&Path>) -> Option<Self> {
        let is_interface = || {
            path.and_then(Path::extension)
                .is_some_and(|extension| extension.eq_ignore_ascii_case("mli"))
        };
        match mode {
            Mode::Ocaml if is_interface() => Some(Self::OcamlInterface),
            mode => Self::of(mode),
        }
    }

    /// The grammar's name, for log lines.
    pub fn name(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Markdown => "markdown",
            Self::MarkdownInline => "markdown_inline",
            Self::Toml => "toml",
            Self::Go => "go",
            Self::JavaScript => "javascript",
            Self::TypeScript => "typescript",
            Self::Tsx => "tsx",
            Self::Html => "html",
            Self::Css => "css",
            Self::Json => "json",
            Self::Yaml => "yaml",
            Self::C => "c",
            Self::Cpp => "cpp",
            Self::Ruby => "ruby",
            Self::Bash => "bash",
            Self::Elisp => "elisp",
            Self::Lua => "lua",
            Self::Dart => "dart",
            Self::Swift => "swift",
            Self::Python => "python",
            Self::Dockerfile => "dockerfile",
            Self::Make => "makefile",
            Self::Just => "just",
            Self::Java => "java",
            Self::CSharp => "csharp",
            Self::Kotlin => "kotlin",
            Self::Php => "php",
            Self::PhpOnly => "php_only",
            Self::Haskell => "haskell",
            Self::Ocaml => "ocaml",
            Self::OcamlInterface => "ocaml-interface",
            Self::Org => "org",
            Self::Diff => "diff",
            Self::Sql => "sql",
            Self::Xml => "xml",
            Self::Groovy => "groovy",
            Self::Cabal => "cabal",
            Self::Dune => "dune",
            Self::Opam => "opam",
            Self::Scss => "scss",
            Self::Terraform => "terraform",
            Self::Graphql => "graphql",
            Self::Perl => "perl",
            Self::Latex => "latex",
            Self::Ocamllex => "ocamllex",
            Self::Menhir => "menhir",
            Self::Vue => "vue",
            Self::Blade => "blade",
            Self::Literate => "literate-haskell",
            Self::ObjectiveC => "objective-c",
            Self::Csv(_) => "csv",
        }
    }

    /// The compiled-in grammar; none for Org, which `oso_core::org` reads, for a diff, which
    /// `oso_core::diff` reads, for SQL, XML, Groovy, Cabal, dune, opam, SCSS, HCL and Objective-C, which `oso_core::sql`,
    /// `oso_core::xml`, `oso_core::groovy`, `oso_core::cabal`, `oso_core::dune`, `oso_core::opam`, `oso_core::scss`, `oso_core::hcl`, `oso_core::graphql`, `oso_core::perl`, `oso_core::latex` and `oso_core::objc` read, nor for Vue, Blade and literate Haskell,
    /// whose parts have their own.
    pub(crate) fn grammar(self) -> Option<tree_sitter::Language> {
        Some(match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::Markdown => tree_sitter_md::LANGUAGE.into(),
            Self::MarkdownInline => tree_sitter_md::INLINE_LANGUAGE.into(),
            Self::Toml => tree_sitter_toml_ng::LANGUAGE.into(),
            Self::Go => tree_sitter_go::LANGUAGE.into(),
            Self::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::Html => tree_sitter_html::LANGUAGE.into(),
            Self::Css => tree_sitter_css::LANGUAGE.into(),
            Self::Json => tree_sitter_json::LANGUAGE.into(),
            Self::Yaml => tree_sitter_yaml::LANGUAGE.into(),
            Self::C => tree_sitter_c::LANGUAGE.into(),
            Self::Cpp => tree_sitter_cpp::LANGUAGE.into(),
            Self::Ruby => tree_sitter_ruby::LANGUAGE.into(),
            Self::Bash => tree_sitter_bash::LANGUAGE.into(),
            Self::Elisp => tree_sitter_elisp::LANGUAGE.into(),
            Self::Lua => tree_sitter_lua::LANGUAGE.into(),
            Self::Dart => tree_sitter_dart::LANGUAGE.into(),
            Self::Swift => tree_sitter_swift::LANGUAGE.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::Dockerfile => tree_sitter_containerfile::LANGUAGE.into(),
            Self::Make => tree_sitter_make::LANGUAGE.into(),
            Self::Just => codebook_tree_sitter_just::LANGUAGE.into(),
            Self::Java => tree_sitter_java::LANGUAGE.into(),
            Self::CSharp => tree_sitter_c_sharp::LANGUAGE.into(),
            Self::Kotlin => tree_sitter_kotlin_codanna::LANGUAGE.into(),
            Self::Php => tree_sitter_php::LANGUAGE_PHP.into(),
            Self::PhpOnly => tree_sitter_php::LANGUAGE_PHP_ONLY.into(),
            Self::Haskell => tree_sitter_haskell::LANGUAGE.into(),
            Self::Ocaml => tree_sitter_ocaml::LANGUAGE_OCAML.into(),
            Self::OcamlInterface => tree_sitter_ocaml::LANGUAGE_OCAML_INTERFACE.into(),
            Self::Org
            | Self::Diff
            | Self::Sql
            | Self::Xml
            | Self::Groovy
            | Self::Cabal
            | Self::Dune
            | Self::Opam
            | Self::Scss
            | Self::Terraform
            | Self::Graphql
            | Self::Perl
            | Self::Latex
            | Self::Ocamllex
            | Self::Menhir
            | Self::Vue
            | Self::Blade
            | Self::Literate
            | Self::ObjectiveC
            | Self::Csv(_) => return None,
        })
    }

    /// What its parser reads after a buffer's text: a line break for Make, whose grammar takes a
    /// recipe's last line only with one, as such a line being typed at the end has none. It is
    /// there whatever the text ends with, so that edits still map. Nodes may end past the text.
    pub(crate) fn tail(self) -> &'static str {
        if self == Self::Make { "\n" } else { "" }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use oso_core::buffer::Mode;

    use super::Language;

    #[test]
    fn every_grammar_fits_the_runtime() {
        for language in Language::ALL {
            let mut parser = tree_sitter::Parser::new();
            assert!(
                language
                    .grammar()
                    .is_some_and(|grammar| parser.set_language(&grammar).is_ok()),
                "{}",
                language.name()
            );
        }
    }

    #[test]
    fn build_files_have_their_grammars() {
        assert_eq!(Language::of(Mode::Dockerfile), Some(Language::Dockerfile));
        assert_eq!(Language::of(Mode::Makefile), Some(Language::Make));
        assert_eq!(Language::of(Mode::Just), Some(Language::Just));
    }

    #[test]
    fn java_kotlin_php_and_haskell_have_their_grammars() {
        assert_eq!(Language::of(Mode::Haskell), Some(Language::Haskell));
        assert_eq!(Language::of(Mode::Php), Some(Language::Php));
        assert_eq!(Language::of(Mode::Java), Some(Language::Java));
        assert_eq!(Language::of(Mode::CSharp), Some(Language::CSharp));
        assert_eq!(Language::of(Mode::Kotlin), Some(Language::Kotlin));
    }

    #[test]
    fn an_ocaml_interface_is_told_by_its_name() {
        let named = |mode, name: &str| Language::for_file(mode, Some(Path::new(name)));
        for name in ["/p/tide.mli", "/p/TIDE.MLI"] {
            assert_eq!(Mode::for_path(Path::new(name)), Mode::Ocaml);
            assert_eq!(named(Mode::Ocaml, name), Some(Language::OcamlInterface));
            assert_eq!(named(Mode::Fundamental, name), None);
        }
        for name in ["/p/tide.ml", "/p/mli", "/p/.ocamlinit"] {
            assert_eq!(named(Mode::Ocaml, name), Some(Language::Ocaml));
        }
        assert_eq!(Language::of(Mode::Ocaml), Some(Language::Ocaml));
        assert_eq!(Language::for_file(Mode::Ocaml, None), Some(Language::Ocaml));
        assert_eq!(named(Mode::Rust, "/p/a.mli"), Some(Language::Rust));
    }

    #[test]
    fn vue_and_blade_are_read_by_their_parts() {
        for (mode, language) in [
            (Mode::Ocamllex, Language::Ocamllex),
            (Mode::Menhir, Language::Menhir),
            (Mode::Vue, Language::Vue),
            (Mode::Blade, Language::Blade),
            (Mode::LiterateHaskell, Language::Literate),
        ] {
            assert_eq!(Language::of(mode), Some(language));
            assert!(language.grammar().is_none());
        }
    }

    #[test]
    fn only_language_modes_have_a_grammar() {
        assert_eq!(Language::of(Mode::Rust), Some(Language::Rust));
        assert_eq!(Language::of(Mode::Markdown), Some(Language::Markdown));
        assert_eq!(Language::of(Mode::Toml), Some(Language::Toml));
        assert_eq!(Language::of(Mode::Go), Some(Language::Go));
        assert_eq!(Language::of(Mode::JavaScript), Some(Language::JavaScript));
        assert_eq!(Language::of(Mode::TypeScript), Some(Language::TypeScript));
        assert_eq!(Language::of(Mode::Tsx), Some(Language::Tsx));
        assert_eq!(Language::of(Mode::Html), Some(Language::Html));
        assert_eq!(Language::of(Mode::Css), Some(Language::Css));
        assert_eq!(Language::of(Mode::Json), Some(Language::Json));
        assert_eq!(Language::of(Mode::Yaml), Some(Language::Yaml));
        assert_eq!(Language::of(Mode::C), Some(Language::C));
        assert_eq!(Language::of(Mode::Cpp), Some(Language::Cpp));
        assert_eq!(Language::of(Mode::Ruby), Some(Language::Ruby));
        assert_eq!(Language::of(Mode::Bash), Some(Language::Bash));
        assert_eq!(Language::of(Mode::EmacsLisp), Some(Language::Elisp));
        assert_eq!(Language::of(Mode::Lua), Some(Language::Lua));
        assert_eq!(Language::of(Mode::Org), Some(Language::Org));
        assert_eq!(Language::of(Mode::Swift), Some(Language::Swift));
        assert_eq!(Language::of(Mode::Dart), Some(Language::Dart));
        assert_eq!(Language::of(Mode::Python), Some(Language::Python));
        for mode in [Mode::Fundamental, Mode::CopyList, Mode::CopyView] {
            assert_eq!(Language::of(mode), None, "{mode:?}");
        }
    }
}
