//! The languages whose trees hold text other grammars parse.
//!
//! Must not depend on: `document`; it only names them.

use crate::language::Language;

/// A language whose tree holds text other grammars parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Host {
    /// Inline text and fenced code (ADR 0111).
    Markdown,
    /// `<script>` and `<style>` elements (ADR 0157).
    Html,
    /// The shell commands of `RUN`, `CMD` and `ENTRYPOINT` (ADR 0349).
    Dockerfile,
    /// Recipes and `$(shell …)` (ADR 0349).
    Make,
    /// Recipes and backticks (ADR 0349).
    Just,
    /// Heredocs named for a language (ADR 0366).
    Php,
    /// Template strings in GraphQL (ADR 0388), here and in the two below.
    JavaScript,
    TypeScript,
    Tsx,
    /// What follows an `#else` or an `#elif` (ADR 0390).
    CSharp,
}

impl Host {
    /// Every host, once each.
    pub(super) const ALL: [Self; 10] = [
        Self::Markdown,
        Self::Html,
        Self::Dockerfile,
        Self::Make,
        Self::Just,
        Self::Php,
        Self::JavaScript,
        Self::TypeScript,
        Self::Tsx,
        Self::CSharp,
    ];

    /// Whether such text is rare in it, so that it is looked for only where words say so (`document::template`,
    /// `document::branches`).
    pub(crate) fn is_rare(self) -> bool {
        matches!(
            self,
            Self::JavaScript | Self::TypeScript | Self::Tsx | Self::CSharp
        )
    }

    /// The host `language` is, if its tree holds text other grammars parse.
    pub(crate) fn of(language: Language) -> Option<Self> {
        match language {
            Language::Markdown => Some(Self::Markdown),
            Language::Html => Some(Self::Html),
            Language::Dockerfile => Some(Self::Dockerfile),
            Language::Make => Some(Self::Make),
            Language::Just => Some(Self::Just),
            Language::Php => Some(Self::Php),
            Language::JavaScript => Some(Self::JavaScript),
            Language::TypeScript => Some(Self::TypeScript),
            Language::Tsx => Some(Self::Tsx),
            Language::CSharp => Some(Self::CSharp),
            Language::Rust
            | Language::MarkdownInline
            | Language::Toml
            | Language::Go
            | Language::Css
            | Language::Json
            | Language::Yaml
            | Language::C
            | Language::Cpp
            | Language::Ruby
            | Language::Bash
            | Language::Elisp
            | Language::Lua
            | Language::Dart
            | Language::Swift
            | Language::Python
            | Language::Java
            | Language::Kotlin
            | Language::PhpOnly
            | Language::Haskell
            | Language::Ocaml
            | Language::OcamlInterface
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
