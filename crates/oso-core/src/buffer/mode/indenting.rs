//! How a mode's lines are indented (ADR 0115, ADR 0164): the indentation it takes when nothing
//! gives one, and the rules its lines are indented by.
//!
//! Must not depend on: `window`, `editor` or `command`.

use super::Mode;
use crate::indent::{self, Answer, Budget, Line, Settings, Style};
use crate::rope::Rope;

impl Mode {
    /// The indentation a buffer in this mode takes when neither the configuration nor
    /// EditorConfig gives one (ADR 0115, ADR 0164): two spaces in HTML, XML, Vue, CSS, JSON, YAML,
    /// JavaScript and TypeScript, as Prettier writes them, in Ruby and Bash (ADR 0192), in
    /// C and C++, as Emacs's Stroustrup style at two (ADR 0215), in Emacs Lisp and Lua (ADR
    /// 0228), and in Dart, as `dart format` writes it (ADR 0343); a tab a level in Go, as gofmt
    /// does; four spaces elsewhere. Tabs are eight columns wide.
    #[expect(
        clippy::too_many_lines,
        reason = "an arm for each mode, with no wildcard, so that a new mode says"
    )]
    pub fn default_indent(self) -> Settings {
        let given = match self {
            Self::Html
            | Self::Xml
            | Self::Vue
            | Self::Css
            | Self::Scss
            | Self::Terraform
            | Self::Graphql
            | Self::Json
            | Self::Yaml
            | Self::JavaScript
            | Self::TypeScript
            | Self::Tsx => Settings::new(2, Style::Spaces, 8),
            // Ruby's and the shell's usual style (ADR 0192).
            Self::Ruby | Self::Bash => Settings::new(2, Style::Spaces, 8),
            // Lisp's usual style, and the most common Lua one (ADR 0228).
            Self::EmacsLisp | Self::Lua => Settings::new(2, Style::Spaces, 8),
            // What `dart format` writes (ADR 0343).
            Self::Dart => Settings::new(2, Style::Spaces, 8),
            // The author's choice (ADR 0375).
            Self::Haskell | Self::LiterateHaskell | Self::Cabal => {
                Settings::new(2, Style::Spaces, 8)
            }
            // What `dune format` writes (ADR 0378).
            Self::Dune => Settings::new(1, Style::Spaces, 8),
            // As opam's own packages have them (ADR 0378).
            Self::Opam => Settings::new(2, Style::Spaces, 8),
            // The author's choice (ADR 0389).
            Self::Latex => Settings::new(2, Style::Spaces, 8),
            // What `ocamlformat` writes (ADR 0378).
            Self::Ocaml | Self::Ocamllex | Self::Menhir => Settings::new(2, Style::Spaces, 8),
            // The author's usual style, Stroustrup at two spaces (ADR 0215).
            Self::C | Self::Cpp => Settings::new(2, Style::Spaces, 8),
            Self::Go => Settings::new(8, Style::Tabs, 8),
            Self::Fundamental
            | Self::Diff
            | Self::CopyList
            | Self::CopyView
            | Self::Sessions
            | Self::Rust
            | Self::Markdown
            | Self::Toml
            | Self::Dotenv
            | Self::Perl
            | Self::Swift
            | Self::Python
            | Self::Java
            | Self::CSharp
            | Self::Kotlin
            | Self::Groovy
            | Self::ObjectiveC
            | Self::Php
            | Self::Blade
            | Self::Makefile
            | Self::Dockerfile
            | Self::Just
            | Self::Sql
            | Self::Csv
            | Self::Org
            | Self::Brief
            | Self::Composer
            | Self::Worktrees
            | Self::SpacePulls
            | Self::SpaceFinish
            | Self::SpaceDelete
            | Self::SessionHosts
            | Self::Report
            | Self::PdfOutline
            | Self::PdfOccur
            | Self::SearchResults
            | Self::Help
            | Self::Review
            | Self::ReviewFiles
            | Self::ReviewCommits
            | Self::ReviewMessage
            | Self::Terminal
            | Self::TerminalCopy
            | Self::Page
            | Self::PageText
            | Self::Directory
            | Self::GitStatus
            | Self::GitGraph
            | Self::GitBlame
            | Self::GitPr
            | Self::GitPrList
            | Self::GitPrMessage
            | Self::GitIssueList
            | Self::GitIssue
            | Self::GitCommit
            | Self::GitLog
            | Self::ShellOutput
            | Self::Run
            | Self::Tests
            | Self::FlutterLog
            | Self::DebugOutput
            | Self::Debug
            | Self::Device
            | Self::Previews
            | Self::Jejeje
            | Self::Usage
            | Self::SideQuestion
            | Self::PageList
            | Self::Tangle
            | Self::Image(_)
            | Self::Pdf
            | Self::GitDiscarded
            | Self::Conversation
            | Self::RenamePreview
            | Self::SessionMove
            | Self::NativeSession
            | Self::Request
            | Self::Questions
            | Self::Answer
            | Self::Todo
            | Self::Enghi
            | Self::Plan => None,
        };
        given.unwrap_or_default()
    }

    /// Whether its indentation is made of spaces whatever the setting says: YAML's, as a tab
    /// cannot indent YAML (ADR 0164), and dune's files', as `dune format` writes no other (ADR 0378).
    pub(crate) fn spaces_only(self) -> bool {
        matches!(self, Self::Yaml | Self::Dune)
    }

    /// The rules its lines are indented by (ADR 0115), or none for the emergency copies' and
    /// the worktrees' buffers and the sessions' list, whose text is not the person's to indent,
    /// and for a terminal, which has none. A brief and a commit's message are prose.
    #[expect(
        clippy::type_complexity,
        reason = "the rules' own signature, which naming would make a public item of its own"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "an arm for each mode, with no wildcard, so that a new mode says"
    )]
    pub fn indent_rules(self) -> Option<fn(&Rope, Settings, &[Line], &mut Budget) -> Vec<Answer>> {
        match self {
            Self::Rust => Some(indent::rust),
            Self::Toml => Some(indent::toml),
            // A plan is Markdown (ADR 0165, part 3d).
            Self::Markdown | Self::Plan => Some(indent::markdown),
            // ADR 0164.
            Self::Css => Some(indent::css),
            // ADR 0386, ADR 0387, ADR 0388.
            Self::Scss => Some(indent::scss),
            Self::Terraform => Some(indent::terraform),
            Self::Graphql => Some(indent::graphql),
            Self::Perl => Some(indent::perl),
            Self::Latex => Some(indent::latex),
            Self::Json => Some(indent::json),
            Self::Html => Some(indent::html),
            // ADR 0366.
            Self::Php => Some(indent::php),
            // ADR 0367.
            Self::Vue => Some(indent::vue),
            // ADR 0362.
            Self::Xml => Some(indent::xml),
            Self::JavaScript | Self::Tsx => Some(indent::javascript),
            Self::TypeScript => Some(indent::typescript),
            Self::Go => Some(indent::go),
            Self::Yaml => Some(indent::yaml),
            // ADR 0228, Org's `TAB` indentation.
            Self::Org => Some(indent::org),
            // ADR 0215.
            Self::Ruby => Some(indent::ruby),
            Self::C => Some(indent::c),
            Self::Cpp => Some(indent::cpp),
            Self::Bash => Some(indent::bash),
            // ADR 0343.
            Self::Dart => Some(indent::dart),
            // ADR 0346.
            Self::Swift => Some(indent::swift),
            // ADR 0356.
            Self::Java => Some(indent::java),
            Self::CSharp => Some(indent::csharp),
            // ADR 0359.
            Self::Kotlin => Some(indent::kotlin),
            // ADR 0363.
            Self::Groovy => Some(indent::groovy),
            // ADR 0364.
            Self::ObjectiveC => Some(indent::objc),
            // ADR 0347.
            Self::Python => Some(indent::python),
            Self::Haskell => Some(indent::haskell),
            Self::Ocaml => Some(indent::ocaml),
            Self::Dune => Some(indent::dune),
            Self::Opam => Some(indent::opam),
            Self::LiterateHaskell => Some(indent::literate),
            Self::Sql => Some(indent::sql),
            // ADR 0349.
            Self::Blade => Some(indent::blade),
            Self::Dockerfile => Some(indent::dockerfile),
            Self::Just => Some(indent::just),
            // Emacs Lisp, Lua, `.cabal`, `.mll` and `.mly` files have no rules of their own yet: lines keep the one
            // before's, as Makefiles' do but for a recipe's TAB (ADR 0349), which the editor's commands keep and put back.
            Self::Fundamental
            | Self::Csv
            | Self::Diff
            | Self::Brief
            | Self::Composer
            | Self::GitCommit
            | Self::GitPrMessage
            | Self::ReviewMessage
            | Self::Dotenv
            | Self::Makefile
            | Self::EmacsLisp
            | Self::Lua
            | Self::Cabal
            | Self::Ocamllex
            | Self::Menhir => Some(indent::fundamental),
            Self::CopyList
            | Self::CopyView
            | Self::Worktrees
            | Self::SpacePulls
            | Self::SpaceFinish
            | Self::SpaceDelete
            | Self::SessionHosts
            | Self::Report
            | Self::PdfOutline
            | Self::PdfOccur
            | Self::SearchResults
            | Self::Help
            | Self::Review
            | Self::ReviewFiles
            | Self::ReviewCommits
            | Self::Terminal
            | Self::TerminalCopy
            | Self::Page
            | Self::PageText
            | Self::Directory
            | Self::GitStatus
            | Self::GitGraph
            | Self::GitBlame
            | Self::GitPr
            | Self::GitPrList
            | Self::GitIssueList
            | Self::GitIssue
            | Self::GitLog
            | Self::ShellOutput
            | Self::Run
            | Self::Tests
            | Self::FlutterLog
            | Self::DebugOutput
            | Self::Debug
            | Self::Device
            | Self::Previews
            | Self::Jejeje
            | Self::Usage
            | Self::SideQuestion
            | Self::PageList
            | Self::Tangle
            | Self::Image(_)
            | Self::Pdf
            | Self::Conversation
            | Self::RenamePreview
            | Self::SessionMove
            | Self::NativeSession
            | Self::Request
            | Self::Questions
            | Self::Answer
            | Self::Todo
            | Self::Enghi
            | Self::GitDiscarded
            | Self::Sessions => None,
        }
    }
}
