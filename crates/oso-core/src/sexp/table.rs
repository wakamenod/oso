//! The tables a buffer's text is read with as expressions, one for each language's way (ADR 0190).
//!
//! Must not depend on: `editor`, `window` or `command`; it reads nothing.

use crate::buffer::Mode;

/// How a mode's text reads as expressions: its symbol characters, its brackets, and its
/// strings and comments where the buffer has no highlights.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Table {
    /// Brackets and symbols only.
    Fundamental,
    Rust,
    Go,
    /// JavaScript and TypeScript, JSX and TSX among them.
    Script,
    Css,
    Json,
    /// HTML, and XML (ADR 0362).
    Html,
    Markdown,
    Toml,
    Yaml,
    Latex,
    Swift,
    /// C and C++ (ADR 0192).
    C,
    /// Ruby (ADR 0192).
    Ruby,
    /// Shell scripts, Bash's and zsh's (ADR 0192).
    Shell,
    /// Emacs Lisp (ADR 0228).
    Lisp,
    /// Lua (ADR 0228).
    Lua,
    /// Dart (ADR 0343).
    Dart,
    /// Python (ADR 0347).
    Python,
    /// Java (ADR 0356).
    Java,
    /// C# (ADR 0390).
    CSharp,
    /// Kotlin (ADR 0359).
    Kotlin,
    /// Groovy (ADR 0363).
    Groovy,
    /// Objective-C (ADR 0364).
    ObjectiveC,
    /// Haskell (ADR 0375).
    Haskell,
    /// A literate Haskell file (ADR 0375): Haskell's or [`Table::Fundamental`]'s, which [`super::Syntax::at`] finds.
    Literate,
    /// OCaml (ADR 0378).
    Ocaml,
    /// ocamllex's and menhir's files (ADR 0378, step 7): OCaml's words, but none of its definitions.
    Lexyacc,
    /// `.cabal` files and `cabal.project` (ADR 0375, step 6).
    Cabal,
    /// dune's files (ADR 0378, step 6).
    Dune,
    /// opam's files (ADR 0378, step 6).
    Opam,
    /// `.env` files (ADR 0385).
    Dotenv,
    /// SCSS (ADR 0386).
    Scss,
    /// HCL (ADR 0387).
    Terraform,
    /// GraphQL (ADR 0388).
    Graphql,
    /// Perl (ADR 0391).
    Perl,
    /// Makefiles (ADR 0349).
    Makefile,
    /// Dockerfiles (ADR 0349).
    Dockerfile,
    /// Justfiles (ADR 0349).
    Just,
    /// SQL (ADR 0348).
    Sql,
    /// A Vue component (ADR 0367): the table of the part read, which [`super::Syntax::at`] finds.
    Vue,
    /// PHP (ADR 0366), and the HTML around it, which [`super::Syntax::at`] tells apart.
    Php,
    /// A Blade template (ADR 0372): PHP or [`Table::BladeHtml`], which [`super::Syntax::at`] tells apart.
    Blade,
    /// The HTML of a Blade template, with its directives and echoes as one expression each.
    BladeHtml,
}

impl Table {
    /// The table of a buffer in `mode`.
    #[expect(
        clippy::too_many_lines,
        reason = "an arm for each mode, with no wildcard, so that a new mode says"
    )]
    pub fn of(mode: Mode) -> Self {
        match mode {
            Mode::Rust => Self::Rust,
            Mode::Go => Self::Go,
            Mode::TypeScript | Mode::Tsx | Mode::JavaScript => Self::Script,
            Mode::Css => Self::Css,
            Mode::Json => Self::Json,
            // XML's tags read as HTML's (ADR 0362).
            Mode::Html | Mode::Xml => Self::Html,
            // A plan is Markdown (ADR 0165, part 3d).
            Mode::Markdown | Mode::Plan => Self::Markdown,
            Mode::Toml => Self::Toml,
            Mode::Yaml => Self::Yaml,
            Mode::Latex => Self::Latex,
            Mode::Swift => Self::Swift,
            Mode::C | Mode::Cpp => Self::C,
            Mode::Ruby => Self::Ruby,
            Mode::Bash => Self::Shell,
            Mode::EmacsLisp => Self::Lisp,
            Mode::Lua => Self::Lua,
            Mode::Dart => Self::Dart,
            Mode::Python => Self::Python,
            Mode::Java => Self::Java,
            Mode::CSharp => Self::CSharp,
            Mode::Kotlin => Self::Kotlin,
            Mode::Groovy => Self::Groovy,
            Mode::ObjectiveC => Self::ObjectiveC,
            Mode::Haskell => Self::Haskell,
            Mode::LiterateHaskell => Self::Literate,
            Mode::Ocaml => Self::Ocaml,
            Mode::Ocamllex | Mode::Menhir => Self::Lexyacc,
            Mode::Cabal => Self::Cabal,
            Mode::Dune => Self::Dune,
            Mode::Opam => Self::Opam,
            Mode::Dotenv => Self::Dotenv,
            Mode::Scss => Self::Scss,
            Mode::Terraform => Self::Terraform,
            Mode::Graphql => Self::Graphql,
            Mode::Perl => Self::Perl,
            Mode::Makefile => Self::Makefile,
            Mode::Dockerfile => Self::Dockerfile,
            Mode::Just => Self::Just,
            Mode::Sql => Self::Sql,
            Mode::Vue => Self::Vue,
            Mode::Php => Self::Php,
            Mode::Blade => Self::Blade,
            Mode::Fundamental
            | Mode::Org
            | Mode::Diff
            | Mode::Csv
            | Mode::CopyList
            | Mode::CopyView
            | Mode::Sessions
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
            | Mode::ReviewMessage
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
            | Mode::GitCommit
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
            | Mode::GitDiscarded
            | Mode::Conversation
            | Mode::RenamePreview
            | Mode::SessionMove
            | Mode::NativeSession
            | Mode::Request
            | Mode::Questions
            | Mode::Answer
            | Mode::Todo
            | Mode::Enghi => Self::Fundamental,
        }
    }
}

/// What the tests of a balanced text run over.
#[cfg(test)]
pub(super) const TABLES: [Table; 23] = [
    Table::Fundamental,
    Table::Rust,
    Table::Go,
    Table::Script,
    Table::Css,
    Table::Json,
    Table::Html,
    Table::Markdown,
    Table::Toml,
    Table::Yaml,
    Table::Latex,
    Table::Swift,
    Table::Dart,
    Table::Java,
    Table::CSharp,
    Table::Php,
    Table::Kotlin,
    Table::Python,
    Table::Makefile,
    Table::Dockerfile,
    Table::Just,
    Table::Sql,
    Table::Ocaml,
];
