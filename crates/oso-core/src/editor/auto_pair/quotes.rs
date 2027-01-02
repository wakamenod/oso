//! Which quotes each mode pairs (ADR 0218), in a Vue component each part (ADR 0367), and in PHP
//! the HTML around it (ADR 0366).
//!
//! Must not depend on: `command` or `keymap`; it reads nothing.

use crate::buffer::Mode;
use crate::sexp::Table;

/// The quotes a mode pairs; every mode that pairs anything pairs `()`, `[]` and `{}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Quotes {
    double: bool,
    single: bool,
    backtick: bool,
}

impl Quotes {
    const NONE: Self = Self {
        double: false,
        single: false,
        backtick: false,
    };

    /// Those a cursor pairs where the text reads by `table`: in a Vue component a template and a
    /// style have no backticks (ADR 0367), nor has the HTML around PHP (ADR 0366)
    /// or in a Blade template (ADR 0372), nor the prose of a literate file (ADR 0375).
    pub(super) fn in_part(self, mode: Mode, table: Table) -> Self {
        let quoted = match mode {
            Mode::Vue => table == Table::Script,
            Mode::Php | Mode::Blade => table == Table::Php,
            Mode::LiterateHaskell => table == Table::Haskell,
            _ => true,
        };
        Self {
            backtick: self.backtick && quoted,
            ..self
        }
    }

    pub(super) fn pairs(self, quote: char) -> bool {
        match quote {
            '"' => self.double,
            '\'' => self.single,
            '`' => self.backtick,
            _ => false,
        }
    }
}

/// What a buffer in `mode` pairs, or `None` if it pairs nothing: a terminal, a list oso
/// writes, and every other buffer whose text is not the person's to type. `'` pairs only in
/// languages whose strings or characters it delimits, never in Rust or Swift (lifetimes,
/// characters) or in prose, where it is an apostrophe; `` ` `` only where it quotes code: in
/// those languages, and in Markdown and the messages read as Markdown (a commit's, a pull
/// request's, a review's, a composer's and a brief). The
/// quotes that make strings for expressions are `sexp`'s lexer's own table, which answers
/// another question: a new language goes in both.
#[expect(
    clippy::too_many_lines,
    reason = "an arm for each mode, with no wildcard, so that a new mode says"
)]
pub(super) fn quotes(mode: Mode) -> Option<Quotes> {
    let code = Quotes {
        double: true,
        single: true,
        backtick: false,
    };
    let backticks = Quotes {
        backtick: true,
        ..code
    };
    let prose = Quotes {
        double: true,
        ..Quotes::NONE
    };
    let markdown = Quotes {
        backtick: true,
        ..prose
    };
    match mode {
        Mode::Rust | Mode::Swift | Mode::Json => Some(prose),
        Mode::Toml | Mode::Css | Mode::Scss | Mode::Html | Mode::Xml | Mode::Yaml => Some(code),
        Mode::C | Mode::Cpp | Mode::Lua | Mode::Dart | Mode::Java | Mode::CSharp => Some(code),
        Mode::Kotlin | Mode::Groovy | Mode::ObjectiveC | Mode::Python | Mode::Sql => Some(code),
        Mode::Perl => Some(code),
        Mode::Go
        | Mode::JavaScript
        | Mode::TypeScript
        | Mode::Tsx
        | Mode::Ruby
        | Mode::Bash
        | Mode::Makefile
        | Mode::Dockerfile
        | Mode::Just => Some(backticks),
        // Backticks in its scripts alone (ADR 0367): `Quotes::in_part`.
        Mode::Vue => Some(backticks),
        // They run a command in PHP (ADR 0366), a template's too (ADR 0372), and are text around it.
        Mode::Php | Mode::Blade => Some(backticks),
        // A plan is Markdown (ADR 0165, part 3d).
        Mode::Markdown | Mode::Plan => Some(markdown),
        // Messages that GitHub or Claude read as Markdown (ADR 0218, amended 2026-12-03).
        Mode::Brief
        | Mode::Composer
        | Mode::GitCommit
        | Mode::GitPrMessage
        | Mode::ReviewMessage => Some(markdown),
        // Org's markers, `=` and `~` among them, pair with nothing (ADR 0228).
        Mode::Fundamental | Mode::Answer | Mode::Org | Mode::Diff | Mode::Csv | Mode::Cabal => {
            Some(prose)
        }
        // Lisp's `'` and `` ` `` quote what follows them, and close nothing (ADR 0228).
        // `"` alone quotes in HCL (ADR 0387) and GraphQL (ADR 0388).
        Mode::Terraform | Mode::Graphql => Some(prose),
        Mode::EmacsLisp | Mode::Dune | Mode::Opam => Some(prose),
        // A name may end in `'`, a type variable's promotion starts with one, and `` `div` `` is an
        // operator (ADR 0375).
        Mode::Haskell | Mode::LiterateHaskell => Some(markdown),
        // A name may end in `'` and a type variable starts with one; `` ` `` starts a variant (ADR
        // 0378).
        Mode::Ocaml | Mode::Ocamllex | Mode::Menhir => Some(prose),
        // A value may stand in either (ADR 0385).
        Mode::Dotenv => Some(code),
        // TeX quotes with `` and '', and `"` is no quote there.
        Mode::Latex => Some(Quotes::NONE),
        Mode::CopyList
        | Mode::CopyView
        | Mode::Sessions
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
        | Mode::GitLog
        | Mode::ShellOutput
        | Mode::Run
        | Mode::Tests
        | Mode::FlutterLog
        | Mode::DebugOutput
        | Mode::Debug
        | Mode::Device
        | Mode::Previews
        | Mode::GitDiscarded
        | Mode::Conversation
        | Mode::RenamePreview
        | Mode::SessionMove
        | Mode::NativeSession
        | Mode::Request
        | Mode::Questions
        | Mode::Todo
        | Mode::Enghi
        | Mode::Jejeje
        | Mode::Usage
        | Mode::SideQuestion
        | Mode::PageList
        | Mode::Tangle
        | Mode::Image(_)
        | Mode::Pdf => None,
    }
}
