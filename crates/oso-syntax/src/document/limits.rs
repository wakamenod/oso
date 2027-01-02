//! The largest text a document parses, by its language.
//!
//! Must not depend on: a document, a rope, buffers, windows or faces.

use oso_core::syntax::{MAX_BYTES, MAX_CSV_BYTES, MAX_MARKDOWN_BYTES};

use super::inline;
use crate::language::Language;

/// The largest text a document in `language` parses: [`MAX_BYTES`]; for Markdown, whose highlighting costs far more,
/// [`MAX_MARKDOWN_BYTES`] (ADR 0111, as amended 2026-12-18); and for a document of Markdown's inline grammar the
/// inline cap, as that grammar overflows a stack on deeply nested inline links.
pub(super) fn most_bytes(language: Language) -> usize {
    match language {
        Language::MarkdownInline => inline::MAX_INLINE_BYTES,
        Language::Markdown => MAX_MARKDOWN_BYTES,
        Language::Rust
        | Language::Toml
        | Language::Go
        | Language::JavaScript
        | Language::TypeScript
        | Language::Tsx
        | Language::Html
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
        | Language::Dockerfile
        | Language::Make
        | Language::Just
        | Language::Java
        | Language::CSharp
        | Language::Kotlin
        | Language::Php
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
        | Language::ObjectiveC => MAX_BYTES,
        Language::Csv(_) => MAX_CSV_BYTES,
    }
}
