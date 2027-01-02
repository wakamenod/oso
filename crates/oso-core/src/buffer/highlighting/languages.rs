//! Which modes' buffers can be highlighted at some length.
//!
//! Must not depend on: `editor`, `window` or `command`.

use super::super::Mode;

/// Whether a buffer in `mode` may have highlights: a language with a grammar, or one that the
/// host highlights itself.
#[expect(
    clippy::too_many_lines,
    reason = "an arm for each mode, with no wildcard, so that a new mode says"
)]
pub(super) fn has_highlights(mode: Mode) -> bool {
    // The host highlights a commit's message, with no parser (ADR 0127). Org's is an engine with
    // no grammar (ADR 0228), SQL's (ADR 0348), XML's (ADR 0362), Groovy's (ADR 0363) and Objective-C's (ADR 0364); LaTeX
    // (ADR 0138) has none yet.
    match mode {
        Mode::Rust
        | Mode::Markdown
        | Mode::Toml
        | Mode::Go
        | Mode::TypeScript
        | Mode::Tsx
        | Mode::JavaScript
        | Mode::Html
        | Mode::Css
        | Mode::Json
        | Mode::Yaml
        | Mode::C
        | Mode::Cpp
        | Mode::Ruby
        | Mode::Bash
        | Mode::EmacsLisp
        | Mode::Lua
        | Mode::Dart
        | Mode::Swift
        | Mode::Python
        | Mode::Dockerfile
        | Mode::Makefile
        | Mode::Just
        | Mode::Java
        | Mode::CSharp
        | Mode::Kotlin
        | Mode::GitCommit
        | Mode::Plan
        | Mode::Org
        | Mode::Diff
        | Mode::Sql
        | Mode::Csv
        | Mode::Xml
        | Mode::Groovy
        | Mode::Php
        | Mode::Blade
        | Mode::Vue
        | Mode::ObjectiveC
        | Mode::Haskell
        | Mode::Ocaml
        | Mode::LiterateHaskell
        | Mode::Cabal
        | Mode::Dune
        | Mode::Opam
        | Mode::Scss
        | Mode::Terraform
        | Mode::Graphql
        | Mode::Perl
        | Mode::Latex
        | Mode::Ocamllex
        | Mode::Menhir => true,
        // A `.env` file's colours are made as it is drawn, and never kept (ADR 0385).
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
        | Mode::GitPrMessage
        | Mode::GitIssueList
        | Mode::GitIssue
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
        | Mode::Sessions => false,
    }
}
