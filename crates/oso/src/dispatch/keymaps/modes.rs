//! The major modes' own keymaps, each above the global one in a buffer of its mode, and which
//! of them a buffer's mode reads: Markdown's, Org's and `*Tangle*`'s, the emergency copies', the
//! worktree and session lists', a review's, a directory listing's, `*lsp-rename*`'s, git's, a web
//! page's and its text's, a terminal's, a terminal's copy's and a session's, a native
//! session's (ADR 0064, ADR 0120, ADR 0121, ADR 0122, ADR 0127, ADR 0132, ADR 0134, ADR 0138,
//! ADR 0145, ADR 0165, ADR 0203, ADR 0206, ADR 0228), and image-mode's (ADR 0231).
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.
//!
//! A new mode's keymap goes here: a field, its line in [`Modes::new`], in [`Modes::all`] and in
//! [`Modes::keys`].

use oso_core::buffer::{Buffer, Mode};
use oso_core::command::Registry;
use oso_core::keymap::Keymap;

use crate::bindings;

/// Every major mode's keymap.
pub(super) struct Modes {
    /// The keys of the list of emergency copies, and of a buffer showing one (ADR 0064).
    copy: [Keymap; 2],
    /// Markdown's own keys, above the global ones in a Markdown buffer, and a code block's edit
    /// buffer's, in place of its mode's (ADR 0286).
    markdown: [Keymap; 2],
    /// image-mode's own keys, above the global ones in an image-mode buffer, and a picture's
    /// file's shown as text by `C-c C-c`, above its mode's (ADR 0231).
    image: [Keymap; 2],
    /// pdf-view-mode's own keys, above the global ones in a PDF's buffer (ADR 0231, step 5b-2),
    /// and those of a PDF's outline (step 5d) and of its occur list (step 6c).
    pdf: [Keymap; 3],
    /// CSV mode's own keys, above the global ones in a CSV buffer (ADR 0384).
    csv: [Keymap; 3],
    /// OCaml's own key, above the global ones in an OCaml buffer (ADR 0378).
    ocaml: Keymap,
    /// Org's own keys, above the global ones in an Org buffer, and `*Tangle*`'s (ADR 0228).
    org: [Keymap; 2],
    /// A `*Brief*` buffer's own keys, and a `*Worktrees*` buffer's, above the global ones
    /// (ADR 0121).
    worktrees: [Keymap; 2],
    /// `*Spaces*`'s own keys, above the global ones in it (ADR 0121).
    sessions: Keymap,
    /// `*pulls: SPACE*`'s own keys, above the global ones in it (ADR 0243).
    space_pulls: Keymap,
    /// The keys of the float `claude` opens over the sessions where it starts, over completion's
    /// (ADR 0333). The prompt's is no mode's: [`Modes::picking`] gives it to the prompt's layer.
    session_pick: Keymap,
    /// `*finish: SPACE*`'s own keys, above the global ones in it (ADR 0275).
    space_finish: Keymap,
    /// `*delete: spaces*`'s own keys, above the global ones in it (ADR 0275).
    space_delete: Keymap,
    /// `*Session Hosts*`' own keys, above the global ones in it (ADR 0312, step 6b).
    session_hosts: Keymap,
    /// `*report: NAME*` (ADR 0352).
    report: Keymap,
    /// A review buffer's own keys, above the global ones (ADR 0122).
    review: Keymap,
    /// A directory listing's own keys, above the global ones (ADR 0134), and those while its
    /// names are being edited.
    dired: [Keymap; 2],
    /// `*lsp-rename*`'s own keys, above the global ones (ADR 0138, step 14).
    rename_preview: Keymap,
    /// A git status's own keys, above the global ones (ADR 0127).
    git: Keymap,
    /// A commit's message's own keys, above the global ones (ADR 0127, step 1b).
    git_commit: Keymap,
    /// The log of git's runs' own keys, above the global ones.
    git_log: Keymap,
    /// `*jejeje*`'s own keys, above the float's (ADR 0191).
    jejeje: Keymap,
    /// A shell command's output buffer's own keys, above the global ones (ADR 0261).
    shell_output: Keymap,
    /// A run's buffer's own keys, above the global ones (ADR 0361).
    run: Keymap,
    /// A Flutter run's log's own keys, above the global ones (ADR 0343).
    flutter_log: Keymap,
    /// A debugged program's output's own keys, above the global ones (ADR 0371).
    debug_output: Keymap,
    /// The keys of the window of a debugged program's calls, above the global ones (ADR 0371).
    debug: Keymap,
    /// A device's own keys, above the global ones (ADR 0357).
    device: Keymap,
    /// The list of a file's previews' own keys, above the global ones (ADR 0360).
    previews: Keymap,
    /// `*usage*`'s own keys, above the float's (ADR 0208).
    usage: Keymap,
    /// `*btw: NAME*`'s own keys, above the float's (ADR 0239).
    side_question: Keymap,
    /// `session-search`'s prompt's, then `*conversation: NAME*`'s (ADR 0145). The prompt's is
    /// no mode's: [`Modes::searching`] gives it to the prompt's layer.
    conversations: [Keymap; 2],
    /// A project's search's prompt's, then its list of results' (ADR 0368). The prompt's is no
    /// mode's, as above: [`Modes::searching_files`].
    results: [Keymap; 3],
    /// The list of what discards kept's own keys (ADR 0127, step 1c).
    git_discarded: Keymap,
    /// A graph's own keys, above the global ones (ADR 0127, step 4).
    git_graph: Keymap,
    /// An annotation's own keys, above the global ones (ADR 0209).
    git_blame: Keymap,
    git_pr: Keymap,
    git_issue: Keymap,
    git_pr_message: Keymap,
    review_message: Keymap,
    review_files: Keymap,
    review_commits: Keymap,
    /// A web page buffer's own keys, above the global ones (ADR 0206, B3a).
    page: Keymap,
    /// A web page's text's own keys, above the global ones (ADR 0206, B4c).
    page_text: Keymap,
    /// The list of the open web pages' own keys, above the float's (ADR 0206).
    page_list: Keymap,
    /// A terminal's own keys, above the global ones in a terminal's buffer (ADR 0120).
    terminal: Keymap,
    /// A terminal's copy's keys, above the global ones in copy mode's buffer (ADR 0203).
    terminal_copy: Keymap,
    /// A terminal's own keys and session mode's, in a terminal's buffer that hosts a session
    /// (ADR 0132).
    session: Keymap,
    /// A native session's buffer's own keys and session mode's (ADR 0165).
    native: Keymap,
    /// A native session's composer's keys, its request's line's (ADR 0182),
    /// its questions' float's (ADR 0310), and its plan's edit's (part 3d).
    composer: Keymap,
    request: Keymap,
    questions: Keymap,
    plan: Keymap,
    /// enghi's task list's keys, in its float (ADR 0191, E3).
    enghi: Keymap,
    /// `*Help*`'s and `*Lossage*`'s keys, as help-mode's (ADR 0247).
    help: Keymap,
    /// A read-only diff's keys, and those of one `C-x C-q` let take typing (ADR 0334).
    diff: [Keymap; 2],
}

impl Modes {
    /// The default keymaps of the major modes over the commands in `registry`.
    pub(super) fn new(registry: &Registry) -> Self {
        let (list, copy) = bindings::recovery_keymaps(registry);
        let [image, image_text, pdf, pdf_outline, pdf_occur] = bindings::image_keymaps(registry);
        let (image, pdf) = ([image, image_text], [pdf, pdf_outline, pdf_occur]);
        // `*pulls: SPACE*`'s table is its commands' own, as a pull request's is (ADR 0243).
        let pulls = crate::commands::agent_sessions::PULL_KEYS;
        let space_pulls = Keymap::from_table(registry, pulls).unwrap_or_default();
        let session_pick = bindings::agent_sessions::session_pick_keymap(registry);
        let finish = crate::commands::agent_sessions::FINISH_KEYS;
        let space_finish = Keymap::from_table(registry, finish).unwrap_or_default();
        let delete = crate::commands::agent_sessions::DELETE_KEYS;
        let space_delete = Keymap::from_table(registry, delete).unwrap_or_default();
        let hosts = crate::commands::agent_sessions::HOST_KEYS;
        let session_hosts = Keymap::from_table(registry, hosts).unwrap_or_default();
        let report = crate::commands::agent_sessions::REPORT_KEYS;
        let report = Keymap::from_table(registry, report).unwrap_or_default();
        Self {
            copy: [list, copy],
            markdown: bindings::markdown_keymaps(registry),
            image,
            pdf,
            // Empty for a registry without its command.
            csv: bindings::csv::TABLES
                .map(|table| Keymap::from_table(registry, table).unwrap_or_default()),
            ocaml: Keymap::from_table(registry, bindings::ocaml::KEYS).unwrap_or_default(),
            org: [
                bindings::org_keymap(registry),
                bindings::tangle_keymap(registry),
            ],
            worktrees: bindings::worktree_keymaps(registry),
            sessions: bindings::sessions_keymap(registry),
            space_pulls,
            session_pick,
            space_finish,
            space_delete,
            session_hosts,
            report,
            review: bindings::review_keymap(registry),
            dired: bindings::dired_keymaps(registry),
            rename_preview: bindings::rename_preview_keymap(registry),
            git: bindings::git_status_keymap(registry),
            git_commit: bindings::git_commit_keymap(registry),
            git_log: bindings::git_log_keymap(registry),
            // `t` runs the test again (ADR 0191). Empty for a registry without its command.
            jejeje: Keymap::from_table(registry, bindings::jejeje::KEYS).unwrap_or_default(),
            run: Keymap::from_table(registry, bindings::runs::RUN).unwrap_or_default(),
            flutter_log: Keymap::from_table(registry, bindings::flutter::LOG).unwrap_or_default(),
            debug_output: Keymap::from_table(registry, bindings::debug::OUTPUT).unwrap_or_default(),
            debug: Keymap::from_table(registry, bindings::debug::CALLS).unwrap_or_default(),
            // Empty for a registry without its commands: they are there on macOS only.
            device: Keymap::from_table(registry, bindings::device::KEYS).unwrap_or_default(),
            previews: Keymap::from_table(registry, bindings::previews::KEYS).unwrap_or_default(),
            shell_output: Keymap::from_table(registry, bindings::shell_command::OUTPUT)
                .unwrap_or_default(),
            usage: bindings::usage_keymap(registry),
            side_question: bindings::side_question_keymap(registry),
            conversations: bindings::conversation_keymaps(registry),
            results: bindings::results_keymaps(registry),
            git_discarded: bindings::git_discarded_keymap(registry),
            git_graph: bindings::git_graph_keymap(registry),
            git_blame: bindings::git_blame_keymap(registry),
            git_pr: bindings::git_pr_keymap(registry),
            git_issue: bindings::git_issue_keymap(registry),
            git_pr_message: bindings::git_pr_message_keymap(registry),
            review_message: bindings::review_message_keymap(registry),
            review_files: bindings::review_files_keymap(registry),
            review_commits: bindings::review_commits_keymap(registry),
            page: bindings::page_keymap(registry),
            page_text: bindings::page_text_keymap(registry),
            page_list: bindings::page_list_keymap(registry),
            terminal: bindings::terminal_keymap(registry),
            terminal_copy: bindings::terminal_copy_keymap(registry),
            session: bindings::session_keymap(registry),
            native: bindings::native_session_keymap(registry),
            composer: bindings::composer_keymap(registry, false),
            request: bindings::request_keymap(registry),
            questions: bindings::questions_keymap(registry),
            plan: bindings::plan_keymap(registry),
            enghi: bindings::enghi_keymap(registry),
            help: bindings::help::help_keymap(registry),
            diff: bindings::diff_keymaps(registry),
        }
    }

    /// Every major mode's keymap. Each field is named here, so that a keymap added to the
    /// struct cannot be left out of what `M-x` judges commands by.
    #[expect(
        clippy::too_many_lines,
        reason = "one line for each keymap, so that none is left out"
    )]
    pub(super) fn all(&self) -> [&Keymap; 70] {
        let Self {
            copy: [list, copy],
            markdown: [markdown, code_block],
            image: [image, image_text],
            pdf: [pdf, pdf_outline, pdf_occur],
            csv: [csv, csv_field, csv_list],
            ocaml,
            org: [org, tangle],
            worktrees: [brief, worktrees],
            sessions,
            space_pulls,
            session_pick,
            space_finish,
            space_delete,
            session_hosts,
            report,
            review,
            dired: [dired, wdired],
            rename_preview,
            git,
            git_commit,
            git_log,
            jejeje,
            shell_output,
            run,
            flutter_log,
            debug_output,
            debug,
            device,
            previews,
            usage,
            side_question,
            conversations: [searching, conversation],
            results: [searching_files, results, results_editing],
            git_discarded,
            git_graph,
            git_blame,
            git_pr,
            git_issue,
            git_pr_message,
            review_message,
            review_files,
            review_commits,
            page,
            page_text,
            page_list,
            terminal,
            terminal_copy,
            session,
            native,
            composer,
            request,
            questions,
            plan,
            enghi,
            help,
            diff: [diff, diff_typing],
        } = self;
        [
            list,
            copy,
            markdown,
            code_block,
            image,
            image_text,
            pdf,
            pdf_outline,
            pdf_occur,
            csv,
            csv_field,
            csv_list,
            ocaml,
            org,
            tangle,
            brief,
            worktrees,
            sessions,
            space_pulls,
            session_pick,
            space_finish,
            space_delete,
            session_hosts,
            report,
            review,
            dired,
            wdired,
            rename_preview,
            git,
            git_commit,
            git_log,
            jejeje,
            shell_output,
            run,
            flutter_log,
            debug_output,
            debug,
            device,
            previews,
            usage,
            side_question,
            searching,
            conversation,
            searching_files,
            results,
            results_editing,
            git_discarded,
            git_graph,
            git_blame,
            git_pr,
            git_issue,
            git_pr_message,
            review_message,
            review_files,
            review_commits,
            page,
            page_text,
            page_list,
            terminal,
            terminal_copy,
            session,
            native,
            composer,
            request,
            questions,
            plan,
            enghi,
            help,
            diff,
            diff_typing,
        ]
    }

    /// The keys of the buffer of a table's field, in place of its mode's (ADR 0384).
    pub(super) fn field(&self) -> &Keymap {
        &self.csv[1]
    }

    /// A code block's edit buffer's keys, in place of its mode's (ADR 0286).
    pub(super) fn code_block(&self) -> &Keymap {
        &self.markdown[1]
    }

    /// The keys of `buffer`'s major mode, above the global ones, if it has its own.
    #[expect(
        clippy::too_many_lines,
        reason = "an arm for each mode, with no wildcard, so that a new mode says"
    )]
    pub(super) fn keys<'a>(&'a self, buffer: &Buffer) -> Option<&'a Keymap> {
        // A picture's file shown as text keeps `C-c C-c`, as Emacs's `image-minor-mode` does.
        if buffer.picture_as_text().is_some() {
            return Some(&self.image[1]);
        }
        match buffer.mode() {
            Mode::Fundamental
            | Mode::Rust
            | Mode::Toml
            | Mode::Go
            | Mode::TypeScript
            | Mode::Tsx
            | Mode::JavaScript
            | Mode::Html
            | Mode::Xml
            | Mode::Vue
            | Mode::Php
            | Mode::Blade
            | Mode::Css
            | Mode::Json
            | Mode::Yaml
            | Mode::Latex
            | Mode::Swift
            | Mode::C
            | Mode::Cpp
            | Mode::Ruby
            | Mode::Bash
            | Mode::Dart
            | Mode::Python
            | Mode::Java
            | Mode::CSharp
            | Mode::Kotlin
            | Mode::Groovy
            | Mode::ObjectiveC
            | Mode::Haskell
            | Mode::LiterateHaskell
            | Mode::Cabal
            | Mode::Dune
            | Mode::Opam
            | Mode::Dotenv
            | Mode::Scss
            | Mode::Terraform
            | Mode::Graphql
            | Mode::Perl
            | Mode::Ocamllex
            | Mode::Menhir
            | Mode::Makefile
            | Mode::Dockerfile
            | Mode::Just
            | Mode::Sql
            | Mode::EmacsLisp
            | Mode::Lua
            | Mode::SessionMove
            | Mode::Answer
            | Mode::Todo => None,
            Mode::Pdf => Some(&self.pdf[0]),
            Mode::PdfOutline => Some(&self.pdf[1]),
            Mode::PdfOccur => Some(&self.pdf[2]),
            // A list whose lines are edited takes letters as typing (ADR 0368).
            Mode::SearchResults => Some(&self.results[1 + usize::from(buffer.has_fields())]),
            Mode::Help => Some(&self.help),
            // A diff that takes typing takes letters as typing (ADR 0334).
            Mode::Diff => Some(&self.diff[usize::from(buffer.diff_takes_typing())]),
            Mode::Image(_) => Some(&self.image[0]),
            Mode::NativeSession => Some(&self.native),
            Mode::Composer => Some(&self.composer),
            Mode::Request => Some(&self.request),
            Mode::Questions => Some(&self.questions),
            Mode::Plan => Some(&self.plan),
            Mode::Enghi => Some(&self.enghi),
            Mode::Review => Some(&self.review),
            // A listing whose names are edited takes letters as typing (ADR 0134).
            Mode::Directory => Some(&self.dired[usize::from(buffer.has_fields())]),
            Mode::RenamePreview => Some(&self.rename_preview),
            Mode::GitStatus => Some(&self.git),
            Mode::GitCommit => Some(&self.git_commit),
            Mode::GitLog => Some(&self.git_log),
            Mode::ShellOutput => Some(&self.shell_output),
            Mode::Run | Mode::Tests => Some(&self.run),
            Mode::FlutterLog => Some(&self.flutter_log),
            Mode::DebugOutput => Some(&self.debug_output),
            Mode::Debug => Some(&self.debug),
            Mode::Device => Some(&self.device),
            Mode::Previews => Some(&self.previews),
            Mode::Jejeje => Some(&self.jejeje),
            Mode::Usage => Some(&self.usage),
            Mode::SideQuestion => Some(&self.side_question),
            Mode::Conversation => Some(&self.conversations[1]),
            Mode::GitDiscarded => Some(&self.git_discarded),
            Mode::GitGraph => Some(&self.git_graph),
            Mode::GitBlame => Some(&self.git_blame),
            Mode::GitPr | Mode::GitPrList => Some(&self.git_pr),
            Mode::GitIssue | Mode::GitIssueList => Some(&self.git_issue),
            Mode::GitPrMessage => Some(&self.git_pr_message),
            Mode::ReviewMessage => Some(&self.review_message),
            Mode::ReviewFiles => Some(&self.review_files),
            Mode::ReviewCommits => Some(&self.review_commits),
            Mode::Markdown => Some(&self.markdown[0]),
            // A list of a table's rows takes letters as commands (ADR 0384).
            Mode::Csv => Some(&self.csv[2 * usize::from(buffer.is_table_list())]),
            Mode::Ocaml => Some(&self.ocaml),
            Mode::Org => Some(&self.org[0]),
            Mode::Tangle => Some(&self.org[1]),
            Mode::Brief => Some(&self.worktrees[0]),
            Mode::Worktrees => Some(&self.worktrees[1]),
            Mode::Sessions => Some(&self.sessions),
            Mode::SpacePulls => Some(&self.space_pulls),
            Mode::SpaceFinish => Some(&self.space_finish),
            Mode::SpaceDelete => Some(&self.space_delete),
            Mode::SessionHosts => Some(&self.session_hosts),
            Mode::Report => Some(&self.report),
            Mode::CopyList => Some(&self.copy[0]),
            Mode::CopyView => Some(&self.copy[1]),
            Mode::Page => Some(&self.page),
            Mode::PageText => Some(&self.page_text),
            Mode::PageList => Some(&self.page_list),
            Mode::Terminal => Some(self.terminal_keys(buffer)),
            Mode::TerminalCopy => Some(&self.terminal_copy),
        }
    }

    /// A web page buffer's own keys (ADR 0206, B3a).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn page(&self) -> &Keymap {
        &self.page
    }

    /// A hosted session's terminal's keys, which `session-help` reads (ADR 0132).
    pub(super) fn session(&self) -> &Keymap {
        &self.session
    }

    /// The keys of the float `claude` opens, over completion's (ADR 0333).
    pub(super) fn picking(&self) -> &Keymap {
        &self.session_pick
    }

    /// `session-search`'s prompt's keys, over completion's (ADR 0145).
    pub(super) fn searching(&self) -> &Keymap {
        &self.conversations[0]
    }

    /// The keys of a prompt that searches a project's files or a buffer's lines, over completion's
    /// (ADR 0368).
    pub(super) fn searching_files(&self) -> &Keymap {
        &self.results[0]
    }

    /// A native session's composer's keys, whatever buffer is current (ADR 0170).
    pub(super) fn composer(&self) -> &Keymap {
        &self.composer
    }

    /// Makes `RET` in a native session's composer send, or break a line (ADR 0340).
    pub(super) fn set_ret_sends(&mut self, registry: &Registry, on: bool) {
        self.composer = bindings::composer_keymap(registry, on);
    }

    /// A native session's transcript's keys, whatever buffer is current (ADR 0308).
    pub(super) fn transcript(&self) -> &Keymap {
        &self.native
    }

    /// The keymap of a terminal's buffer: session mode's over the terminal's in one that hosts
    /// a session (ADR 0132), else the terminal's.
    pub(super) fn terminal_keys(&self, buffer: &Buffer) -> &Keymap {
        if buffer.hosts_session() {
            &self.session
        } else {
            &self.terminal
        }
    }
}
