//! The editor's commands (ADR 0034). Each is a plain function over the
//! host-owned state in `Ctx`, registered with a docstring, an argument spec
//! and a reach (ADR 0085). Each feature has a module here with its own table
//! of commands, and [`TABLES`] lists them. Default key bindings are in
//! `bindings`.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

mod agent;
pub(crate) mod agent_sessions;
mod aids;
mod area;
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub(crate) mod browser;
mod buffers;
pub(crate) mod calendar;
mod case;
mod comment;
mod complete;
mod csv;
mod cursors;
pub(crate) mod debug;
mod defun;
#[cfg(feature = "dev")]
mod dev_tools;
#[cfg(target_os = "macos")]
pub(crate) mod device;
#[cfg(target_os = "macos")]
pub(crate) mod device_ask;
pub(crate) mod device_keys;
mod dictation;
mod diff;
pub(crate) mod dired;
mod edit;
pub use edit::MAX_CROSSINGS;
pub use modes::FONT_LOCK;
// Only the images host, on Unix, lists the labels and builds outlines.
pub use csv::{SEPARATORS_LIST, separator_rows};
pub use debug::{STOPS_LIST, stop_rows};
#[cfg(any(unix, windows))]
pub use pdf_occur::{PDF_OCCUR_ANSWER, PDF_OCCUR_HISTORY};
#[cfg(any(unix, windows))]
pub(crate) use pdf_outline::{fold_long as fold_long_outline, open_to as open_outline_to};
pub use pdf_search::PDF_SEARCH_KEYS;
#[cfg(any(unix, windows))]
pub use pdf_search::{PDF_SEARCH_ANSWER, PDF_SEARCH_HISTORY};
#[cfg(any(unix, windows))]
pub use pdfs::PDF_LABELS;
pub use projects::PROJECTS_LIST;
pub use save::{ENCODINGS_LIST, encoding_rows};
pub use sql::{DIALECTS_LIST, dialect_rows};
pub use view::TRUNCATE_LINES;
pub use windows::COMMANDS as WINDOW_COMMANDS;
pub(crate) mod buffer_float;
pub(crate) mod enghi;
pub(crate) mod files;
pub(crate) mod flutter;
pub(crate) mod fonts;
mod format;
pub(crate) mod help;
mod hints;
mod images;
mod implementation;
pub(crate) mod indent;
mod inline_images;
mod isearch;
mod java;
pub(crate) mod jejeje;
mod jump;
mod kill;
mod kotlin;
mod lines;
mod lsp;
mod macros;
mod mark;
mod markdown;
mod menus;
mod messages;
mod minibuffer;
mod modes;
mod motion;
pub(crate) mod needs_trust;
mod ocaml;
pub(crate) mod org;
mod pdf_occur;
mod pdf_outline;
mod pdf_search;
mod pdfs;
mod point;
mod popup;
mod prefix;
pub mod previews;
mod projects;
mod recovery;
mod registers;
mod rename;
pub(crate) mod replace;
pub(crate) mod restart;
mod results;
pub(crate) mod review;
pub(crate) mod runs;
mod save;
mod save_some;
mod scroll;
pub(crate) mod session;
mod sexp;
pub(crate) mod shell_command;
pub mod side_question;
mod smerge;
mod snippet;
mod sql;
pub(crate) mod swift;
pub(crate) mod terminal;
mod text_motion;
mod text_size;
mod theme;
mod transpose;
mod usage;
pub(crate) mod vcs;
mod view;
pub(crate) mod waited;
mod whitespace;
mod windows;
pub(crate) mod worktrees;

#[cfg(test)]
pub(crate) use messages::kept_messages;
pub(crate) use minibuffer::answer_hint;
use oso_core::command::{Command, CommandError, Ctx, Registry};
use oso_core::motion::{TOO_MUCH, WalkBudget};

/// The most text one command inserts across all cursors, so that a count cannot
/// run the process out of memory, which aborts it with no emergency save
/// (ADR 0051). It takes about 40 ms to insert, which is no freeze.
pub(super) const MAX_INSERT: usize = 16 * 1024 * 1024;

/// Whether a minor mode is on after a command given `args`, as Emacs's minor modes read their
/// argument: none toggles from `was`, a positive one turns it on and zero or a negative one off.
pub(super) fn minor_mode_on(args: oso_core::command::Args, was: bool) -> bool {
    match args.raw() {
        None => !was,
        Some(_) => args.count() > 0,
    }
}

/// What a minor mode's command says: that `mode` is now on or off.
pub(super) fn minor_mode_said(mode: &str, on: bool) -> String {
    let state = if on { "enabled" } else { "disabled" };
    format!("{mode} mode {state}")
}

/// Every feature's commands. A new feature adds a module and one line here, in
/// alphabetical order and never joined with another, so that features added at
/// the same time rarely touch the same line. This is only the order they
/// register in: a list shown to the user decides its own order.
#[rustfmt::skip]
const TABLES: &[&[Command]] = &[
    aids::COMMANDS,
    agent::COMMANDS,
    area::COMMANDS,
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browser::COMMANDS,
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browser::page::COMMANDS,
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browser::find::COMMANDS,
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browser::zoom::COMMANDS,
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browser::page_list::COMMANDS,
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browser::answers::COMMANDS,
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browser::bookmarks::COMMANDS,
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browser::calendar::COMMANDS,
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browser::downloads::COMMANDS,
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browser::theme_font::COMMANDS,
    calendar::COMMANDS,
    case::COMMANDS,
    comment::COMMANDS,
    complete::COMMANDS,
    cursors::COMMANDS,
    debug::COMMANDS,
    defun::COMMANDS,
    #[cfg(feature = "dev")]
    dev_tools::COMMANDS,
    #[cfg(target_os = "macos")]
    device::COMMANDS,
    #[cfg(target_os = "macos")]
    device_ask::COMMANDS,
    dictation::COMMANDS,
    diff::COMMANDS,
    dired::COMMANDS,
    dired::MARK_COMMANDS,
    dired::NAME_COMMANDS,
    dired::OPERATION_COMMANDS,
    edit::COMMANDS,
    buffer_float::COMMANDS,
    files::COMMANDS,
    fonts::COMMANDS,
    help::COMMANDS,
    hints::COMMANDS,
    images::COMMANDS,
    inline_images::COMMANDS,
    pdfs::COMMANDS,
    previews::COMMANDS,
    pdf_outline::COMMANDS,
    pdf_search::COMMANDS,
    pdf_occur::COMMANDS,
    enghi::COMMANDS,
    indent::COMMANDS,
    isearch::COMMANDS,
    jejeje::COMMANDS,
    flutter::COMMANDS,
    java::COMMANDS,
    jump::COMMANDS,
    kill::COMMANDS,
    kotlin::COMMANDS,
    lines::COMMANDS,
    lsp::COMMANDS,
    swift::COMMANDS,
    popup::COMMANDS,
    snippet::COMMANDS,
    macros::COMMANDS,
    mark::COMMANDS,
    markdown::code_block::COMMANDS,
    markdown::heading::COMMANDS,
    markdown::table::COMMANDS,
    menus::COMMANDS,
    buffers::COMMANDS,
    messages::COMMANDS,
    minibuffer::COMMANDS,
    modes::COMMANDS,
    modes::project_files::COMMANDS,
    motion::COMMANDS,
    ocaml::COMMANDS,
    org::COMMANDS,
    org::fold::COMMANDS,
    org::heading::COMMANDS,
    org::indent_mode::COMMANDS,
    org::conceal::COMMANDS,
    org::modern_mode::COMMANDS,
    point::COMMANDS,
    prefix::COMMANDS,
    projects::COMMANDS,
    recovery::COMMANDS,
    registers::COMMANDS,
    format::COMMANDS,
    implementation::COMMANDS,
    rename::COMMANDS,
    replace::COMMANDS,
    restart::COMMANDS,
    results::COMMANDS,
    review::COMMANDS,
    review::COMMENT_COMMANDS,
    review::CONTEXT_COMMANDS,
    review::DECISION_COMMANDS,
    review::VISIT_COMMANDS,
    review::FILES_COMMANDS,
    review::COMMITS_COMMANDS,
    review::SAVED_COMMANDS,
    review::SEND_COMMANDS,
    review::START_COMMANDS,
    runs::COMMANDS,
    save::COMMANDS,
    save_some::COMMANDS,
    scroll::COMMANDS,
    session::COMMANDS,
    shell_command::COMMANDS,
    sql::COMMANDS,
    csv::COMMANDS,
    agent_sessions::COMMANDS,
    agent_sessions::LIST_COMMANDS,
    agent_sessions::MODE_COMMANDS,
    agent_sessions::NATIVE_COMMANDS,
    agent_sessions::PULL_COMMANDS,
    agent_sessions::PICK_COMMANDS,
    agent_sessions::FINISH_COMMANDS,
    agent_sessions::DELETE_COMMANDS,
    agent_sessions::HOST_COMMANDS,
    agent_sessions::COMPOSER_COMMANDS,
    agent_sessions::PLAN_COMMANDS,
    agent_sessions::REPORT_COMMANDS,
    agent_sessions::REQUEST_COMMANDS,
    agent_sessions::SEARCH_COMMANDS,
    agent_sessions::SEND_COMMANDS,
    agent_sessions::SOUND_COMMANDS,
    agent_sessions::SPACE_COMMANDS,
    agent_sessions::WAKE_COMMANDS,
    sexp::COMMANDS,
    smerge::COMMANDS,
    terminal::COMMANDS,
    terminal::COPY_COMMANDS,
    terminal::FLOAT_COMMANDS,
    terminal::LINK_COMMANDS,
    text_motion::COMMANDS,
    text_size::COMMANDS,
    theme::COMMANDS,
    transpose::COMMANDS,
    side_question::COMMANDS,
    usage::COMMANDS,
    vcs::COMMANDS,
    vcs::commit::COMMANDS,
    vcs::discard::COMMANDS,
    vcs::remote::COMMANDS,
    vcs::sequence::COMMANDS,
    vcs::stash::COMMANDS,
    vcs::branch::COMMANDS,
    vcs::tag::COMMANDS,
    vcs::graph::COMMANDS,
    vcs::graph::filters::COMMANDS,
    vcs::blame::COMMANDS,
    vcs::pr::COMMANDS,
    vcs::pr::create::COMMANDS,
    vcs::pr::issue::COMMANDS,
    view::COMMANDS,
    waited::COMMANDS,
    whitespace::COMMANDS,
    windows::COMMANDS,
    worktrees::COMMANDS,
];

/// Refuses a command that would change which buffer a window shows, while a prompt is
/// selected: its window always shows its own (ADR 0072).
fn not_in_prompt(ctx: &Ctx<'_>) -> Result<(), CommandError> {
    match ctx.editor.prompt() {
        Some(_) => Err(CommandError::new("Not in the minibuffer")),
        None => Ok(()),
    }
}

/// What a command that asks a language server says in a buffer that may hold secrets.
const NO_SERVER: &str = "No server for a buffer that may hold secrets";

/// Refuses a command in `buffer` if its text is withheld: with `secret` if it may hold secrets,
/// and saying that the file is still loading if it is not judged yet.
fn refuse_withheld(
    buffer: &oso_core::buffer::Buffer,
    secret: &'static str,
) -> Result<(), CommandError> {
    match buffer.why_withheld() {
        Some(why) => Err(CommandError::new(why.says(secret))),
        None => Ok(()),
    }
}

/// Why a revision read in a prompt that a secret was yanked into is refused.
const SECRET_REVISION: &str = "A revision holding what may be secret is not given to git";

/// Whether the prompt over `list` shows the simulators, which come in their own order (ADR 0357).
pub(crate) fn lists_devices(list: &str) -> bool {
    #[cfg(target_os = "macos")]
    let lists = device::listed_in_given_order(list);
    #[cfg(not(target_os = "macos"))]
    let lists = {
        let _ = list;
        false
    };
    lists
}

/// Refuses a command whose answer, read in a prompt, a secret was yanked into, saying `why`: a
/// name, a title or a message it gives git, `gh`, a language server or a session's record would
/// lose the mark there, and a text that a secret was put in stays marked.
fn refuse_secret_answer(ctx: &Ctx<'_>, why: &'static str) -> Result<(), CommandError> {
    if ctx.answer_secret() {
        return Err(CommandError::new(why));
    }
    Ok(())
}

/// The text the prompt of the command `name` opens holding, if it opens holding any: a review's
/// filter (ADR 0122, step 6b), a listing's `ls` switches (ADR 0134), or a graph's filter (ADR
/// 0127, step 4c).
pub(crate) fn prompt_text(editor: &oso_core::editor::Editor, name: &str) -> Option<String> {
    review::prompt_text(editor, name)
        .or_else(|| dired::prompt_text(editor, name))
        .or_else(|| vcs::graph::filters::prompt_text(editor, name))
}

/// The default the prompt of the command `name` offers, shown dim while nothing is typed and
/// taken by an empty `RET` (ADR 0315): the number `C-u` on a floating terminal's key gives an
/// empty name (ADR 0297), the percentage an image is shown at (ADR 0231), and the command that
/// `compile` ran last (ADR 0361), and a buffer's indentation (ADR 0392).
pub(crate) fn prompt_default(editor: &oso_core::editor::Editor, name: &str) -> Option<String> {
    terminal::float::prompt_default(editor, name)
        .or_else(|| images::prompt_default(name))
        .or_else(|| runs::prompt_default(editor, name))
        .or_else(|| indent::prompt_default(editor, name))
}

/// The rows that the prompt of the command `name`, which reads any text, lists, if any: the commands
/// that `compile` ran before (ADR 0361), and the usual indentations (ADR 0392).
pub(crate) fn prompt_rows(
    editor: &oso_core::editor::Editor,
    name: &str,
) -> Option<std::sync::Arc<[oso_core::complete::Candidate]>> {
    runs::prompt_rows(editor, name).or_else(|| indent::prompt_rows(editor, name))
}

/// The prompt of the command `name` opened, with a prefix argument if `prefix`: `compile`'s asks the
/// host for the commands that the project's files offer (ADR 0361), and `debug`'s for its programs, and
/// the one for a breakpoint's condition has the one that is there (ADR 0371).
pub(crate) fn prompt_opened(
    editor: &mut oso_core::editor::Editor,
    name: Option<&str>,
    prompt: oso_core::minibuffer::PromptId,
    prefix: bool,
) {
    if name == Some(runs::COMPILE) {
        editor.note_early_prompt(prompt, prefix, runs::COMPILE);
        if !prefix {
            runs::prompt_opened(editor, prompt);
        }
    }
    let of_debugger = [debug::DEBUG, debug::IN_TERMINAL];
    if let Some(command) = of_debugger.into_iter().find(|of| name == Some(*of)) {
        editor.note_early_prompt(prompt, prefix, command);
        debug::prompt_opened(editor, prompt);
    }
    if name == Some(debug::CONDITION) {
        debug::condition_prompt_opened(editor, prompt);
    }
}

/// The host found the project of a file: a prompt of `compile` or of `debug` that opened from it before gets what
/// it would have opened with now: where it runs, its rows, its last command, and what the project's files offer
/// (ADR 0361). What was typed or moved to stays.
pub(crate) fn projects_found(editor: &mut oso_core::editor::Editor) {
    for early in editor.take_early_prompts() {
        let name = early.command;
        if let Some(label) = prompt_label(editor, name, early.prefix) {
            editor.set_prompt_label(early.prompt, &label);
        }
        if let Some(rows) = prompt_rows(editor, name) {
            editor.list_under_text(early.prompt, rows, true);
        }
        if let Some(text) = prompt_default(editor, name) {
            editor.offer_prompt_default(early.prompt, text);
        }
        prompt_opened(editor, Some(name), early.prompt, early.prefix);
    }
}

/// The label of the prompt the command `name` opens, with a prefix argument if `prefix`, where it
/// says more than the command's own: `M-!`'s, `M-&`'s and `compile`'s name the directory the
/// command runs in (ADR 0261, ADR 0361).
pub(crate) fn prompt_label(
    editor: &oso_core::editor::Editor,
    name: &str,
    prefix: bool,
) -> Option<String> {
    shell_command::prompt_label(editor, name)
        .or_else(|| runs::prompt_label(editor, name, prefix))
        .or_else(|| debug::prompt_label(editor, name, prefix))
        .or_else(|| agent_sessions::pull_prompt_label(editor, name))
}

/// `place` as the person reads it in a question or a message: under `home` as `~`, and only its
/// last `cells` characters, after `…`, when it is longer, as its end tells it from others.
pub(crate) fn shown_place(
    place: &std::path::Path,
    home: Option<&std::path::Path>,
    cells: usize,
) -> String {
    let shown = match home.and_then(|home| place.strip_prefix(home).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => place.display().to_string(),
    };
    let chars: Vec<char> = shown.chars().collect();
    if chars.len() <= cells {
        return shown;
    }
    let tail: String = chars[chars.len() - cells..].iter().collect();
    format!("…{tail}")
}

/// The signal for a command whose budget ran out, after it did what it could.
fn budget_left(budget: WalkBudget) -> Result<(), CommandError> {
    if budget.is_spent() {
        return Err(CommandError::new(TOO_MUCH));
    }
    Ok(())
}

/// A registry with every command in [`TABLES`].
///
/// # Panics
///
/// If a command is registered twice or lacks a docstring. The tests build
/// this registry, so such a mistake cannot ship.
pub fn registry() -> Registry {
    let mut registry = Registry::new();
    for table in TABLES {
        if let Err(e) = registry.register_all(table) {
            panic!("{e}");
        }
    }
    registry
}

#[cfg(test)]
mod secret_answers_tests;

#[cfg(test)]
mod tests {
    /// Refusals take their words from `Buffer::why_withheld`: none calls a file secret that is
    /// only not judged yet. A command new in the registry is held to it too.
    #[test]
    fn no_command_calls_a_file_still_loading_a_secret() {
        let registry = registry();
        let mut said_so = Vec::new();
        for path in ["/w/a.md", "/w/a.rs", "/w/a.org"] {
            for (id, command) in registry.iter() {
                let mut editor = Editor::with_buffer(Buffer::visiting(path.into()));
                let mut ctx = Ctx::new(&mut editor);
                let said = match registry.execute(id, &mut ctx, Args::NONE) {
                    Err(ExecuteError::Failed { error, .. }) => error.message().to_owned(),
                    _ => String::new(),
                };
                let mut status = oso_core::editor::Status::default();
                editor.status_into(editor.tiled().0.id(), &mut status);
                let words = format!("{said} {}", status.echo);
                assert!(!words.contains("secret"), "{}: {words}", command.name);
                if said == "The file is still loading" && !said_so.contains(&command.name) {
                    said_so.push(command.name);
                }
            }
        }
        for name in [
            "completion-at-point",
            "describe-key",
            "jejeje-prepare",
            "jejeje-submit",
            "jejeje-test",
            "lsp-code-actions",
            "lsp-describe-at-point",
            "lsp-find-definition",
            "lsp-find-implementation",
            "lsp-find-references",
            "lsp-format-buffer",
            "lsp-next-diagnostic",
            "lsp-previous-diagnostic",
            "lsp-rename",
            "markdown-toggle-inline-images",
            "org-toggle-inline-images",
        ] {
            assert!(said_so.contains(&name), "{name}: {said_so:?}");
        }
    }

    use super::{TABLES, registry};
    use oso_core::buffer::Buffer;
    use oso_core::command::{ArgSpec, Args, Ctx, Effects, ExecuteError, Reach};
    use oso_core::editor::Editor;
    use oso_core::window::ViewSize;

    pub(super) fn editor(text: &str) -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text("test", text));
        editor.set_view_size(ViewSize::new(10, 40));
        editor
    }

    pub(super) fn run(
        editor: &mut Editor,
        name: &str,
        args: Args,
    ) -> (Result<(), String>, Effects) {
        let registry = registry();
        let id = registry.lookup(name).unwrap();
        let mut ctx = Ctx::new(editor);
        let result = registry.execute(id, &mut ctx, args).map_err(|e| match e {
            ExecuteError::Failed { error, .. } => error.message().to_owned(),
            other => panic!("{other}"),
        });
        (result, ctx.effects())
    }

    pub(super) fn cursor(editor: &Editor) -> usize {
        editor.window().selections.primary().cursor
    }

    #[cfg(not(feature = "dev"))]
    #[test]
    fn a_build_without_the_dev_tools_has_no_dev_commands() {
        assert_eq!(registry().lookup("dev-panic"), None);
    }

    #[test]
    fn every_command_registers() {
        let commands: usize = TABLES.iter().map(|table| table.len()).sum();
        assert_eq!(registry().iter().len(), commands);
    }

    /// query-replace's commands, which read keys at each match (ADR 0113).
    const QUERY_REPLACE: [&str; 11] = [
        "query-replace",
        "query-replace-regexp",
        "replace-all",
        "replace-back",
        "replace-end",
        "replace-help",
        "replace-skip",
        "replace-this",
        "replace-this-and-end",
        "replace-this-and-stay",
        "replace-undo",
    ];

    /// The commands, beside query-replace's, that need a person at the keyboard (ADR 0085).
    const PERSON: &[&str] = &[
        // A shell command runs whatever the person typed (ADR 0261).
        "async-shell-command",
        "async-shell-command-new-buffer",
        "shell-command",
        "shell-command-interrupt",
        // And so does a run, whose output agents never read, nor go by (ADR 0361).
        "compilation-next-error",
        "compilation-previous-error",
        "compile",
        "compile-goto-error",
        "compile-pick-file",
        "compile-answer-unsaved",
        "next-error-or-diagnostic",
        "run-list-errors",
        "run-go-to-listed",
        "previous-error-or-diagnostic",
        "compile-stop-running",
        "first-error",
        "kill-compilation",
        // The person alone ends a program's wait for a file (ADR 0394).
        "waited-file-done",
        "waited-file-give-up",
        "next-error",
        "previous-error",
        "recompile",
        "run-on-save-mode",
        "run-send",
        "run-send-to",
        "run-show",
        "run-test-all",
        "run-test-at-point",
        "run-test-file",
        "run-toggle-output",
        // Where a debugger stops is the person's, and no agent learns of it (ADR 0371).
        "debug",
        "debug-answer-built",
        "debug-build-first",
        "debug-continue",
        "debug-end-running",
        "debug-finish",
        "debug-next",
        "debug-pause",
        "debug-quit",
        "debug-show-output",
        "debug-step",
        "debug-test-at-point",
        "debug-in-terminal",
        "debug-toggle-breakpoint",
        "debug-set-condition",
        "debug-list-breakpoints",
        "debug-delete-breakpoint",
        "debug-stop-at",
        "debug-show-window",
        "debug-visit",
        "debug-up",
        "debug-down",
        "debug-toggle-output",
        "debug-toggle-threads",
        "debug-toggle-line-values",
        "debug-look",
        "debug-work-out",
        "debug-ask-again",
        "debug-forget-value",
        // Who may drive the editor.
        "agent-channel-allow",
        "agent-channel-start",
        "agent-starts-ask",
        "agent-starts-allow",
        "agent-restarts-ask",
        "agent-restarts-allow",
        "agent-question-details",
        "agent-channel-stop",
        // What an agent asks is the person's to answer (ADR 0315).
        "request-go",
        // What the person typed, and keys read from the keyboard (ADR 0150).
        "describe-key",
        "view-lossage",
        // Answering a prompt, choosing what it answers, and running a command by name
        // (ADR 0076).
        "answer-key",
        "answer-no",
        "answer-third",
        "answer-yes",
        "input-history-clear",
        "execute-extended-command",
        "exit-minibuffer",
        "exit-minibuffer-input",
        "first-completion",
        "insert-completion",
        "last-completion",
        "next-completion",
        "preview-completion",
        "previous-completion",
        "scroll-completions-down",
        "scroll-completions-up",
        // A date prompt's calendar, which writes into the person's answer (ADR 0193).
        "calendar-backward-day",
        "calendar-backward-month",
        "calendar-backward-week",
        "calendar-forward-day",
        "calendar-forward-month",
        "calendar-forward-week",
        "next-history-element",
        "previous-history-element",
        "project-find-file",
        "project-search",
        // They list the text of a project's files, and open those files (ADR 0368).
        "search-list-results",
        "search-results-abort",
        "search-results-again",
        "search-results-apply",
        "search-results-apply-confirm",
        "search-results-edit",
        "search-results-exit",
        "search-results-give-back",
        "search-results-give-back-all",
        "search-results-next-file",
        "search-results-previous-file",
        "search-results-show",
        "search-results-take-back",
        "search-results-visit",
        "project-switch-project",
        // Moving every terminal and session to another binary (ADR 0133).
        "oso-restart",
        // The person's microphone, and curl, which dictation starts, and what it learned of
        // their words, which is theirs to drop (ADR 0175).
        "dictation-cancel",
        "dictation-forget-learned",
        "dictation-learning-log",
        "dictation-toggle",
        // Flutter's tool, which a run and a choice of a device start, the app it runs, and what
        // the person keeps for its packages (ADR 0343).
        "flutter-forget",
        "flutter-use-arguments",
        "flutter-hot-reload",
        "flutter-hot-restart",
        "flutter-next-place",
        "flutter-previous-place",
        "flutter-pub-get",
        "flutter-quit",
        "flutter-run",
        "flutter-select-device",
        "flutter-show-log",
        "flutter-toggle-reload-on-save",
        "flutter-use-device",
        "flutter-visit-place",
        // `simctl`, which turns a simulator on and off and shows what is on it, a picture of it
        // written where the person says, its home and lock buttons, its turn, the person's keys
        // and kills, and lending it to an agent (ADR 0357), also one that asks (ADR 0382).
        #[cfg(target_os = "macos")]
        "device-ask-another",
        #[cfg(target_os = "macos")]
        "device-ask-answer",
        #[cfg(target_os = "macos")]
        "device-back",
        #[cfg(target_os = "macos")]
        "device-choose",
        #[cfg(target_os = "macos")]
        "device-exit-leave-on",
        #[cfg(target_os = "macos")]
        "device-exit-shut-down",
        #[cfg(target_os = "macos")]
        "device-fold",
        #[cfg(target_os = "macos")]
        "device-hand-over",
        #[cfg(target_os = "macos")]
        "device-hints",
        #[cfg(target_os = "macos")]
        "device-home",
        #[cfg(target_os = "macos")]
        "device-lend",
        #[cfg(target_os = "macos")]
        "device-lend-confirm",
        #[cfg(target_os = "macos")]
        "device-lend-end",
        #[cfg(target_os = "macos")]
        "device-lend-to",
        #[cfg(target_os = "macos")]
        "device-lock",
        #[cfg(target_os = "macos")]
        "device-open",
        #[cfg(target_os = "macos")]
        "device-paste",
        #[cfg(target_os = "macos")]
        "device-recents",
        #[cfg(target_os = "macos")]
        "device-refresh",
        #[cfg(target_os = "macos")]
        "device-rotate",
        #[cfg(target_os = "macos")]
        "device-save-picture",
        #[cfg(target_os = "macos")]
        "device-send-next-key",
        #[cfg(target_os = "macos")]
        "device-shutdown",
        #[cfg(target_os = "macos")]
        "device-shutdown-confirm",
        #[cfg(target_os = "macos")]
        "device-take-back",
        // A file's previews, whose drawing will build and run the project's code (ADR 0360).
        "preview-next",
        "preview-open",
        "preview-previous",
        "preview-visit",
        "preview-refresh",
        "preview-save-picture",
        "preview-whole-screen",
        "preview-dark",
        "preview-iphone",
        "preview-text-size",
        "preview-landscape",
        "preview-model",
        "preview-use-model",
        "preview-draw-project",
        "preview-use-scheme",
        #[cfg(target_os = "macos")]
        "preview-make-simulator",
        #[cfg(target_os = "macos")]
        "preview-delete-simulator",
        #[cfg(target_os = "macos")]
        "preview-delete-simulator-confirm",
        // `je`, which jejeje runs, and the system's opener (ADR 0191).
        "jejeje-browse-problem",
        "jejeje-info",
        "jejeje-prepare",
        "jejeje-prepare-contest",
        "jejeje-prepare-query",
        "jejeje-submit",
        "jejeje-submit-language",
        "jejeje-template",
        "jejeje-test",
        "jejeje-test-again",
        "jejeje-version",
        // A tangle writes any path an Org file names, and which files tangle unasked is the
        // person's to change (ADR 0228).
        "org-babel-tangle",
        "org-babel-tangle-confirmed",
        "org-tangle-forget",
        "org-tangle-forget-file",
        "org-tangle-visit",
        // A `claude` started to ask for the plan's usage, which asks claude.ai (ADR 0208).
        "claude-usage",
        "usage-refresh",
        "usage-toggle-breakdown",
        // A side question spends the plan on a model call, and is the person's (ADR 0239).
        "side-question",
        "side-question-ask",
        "side-question-cancel",
        "side-question-clear",
        "side-question-copy",
        "side-question-session",
        "side-question-text",
        // curl, through which enghi is called, and the system's opener (ADR 0191).
        "enghi-browse-gtd",
        "enghi-capture",
        "enghi-list-add-next",
        "enghi-list-answer",
        "enghi-list-confirmed",
        "enghi-list-declined",
        "enghi-list-done",
        "enghi-list-down",
        "enghi-list-drop",
        "enghi-list-file",
        "enghi-list-later",
        "enghi-list-next",
        "enghi-list-open-page",
        "enghi-list-open-url",
        "enghi-list-previous",
        "enghi-list-reload",
        "enghi-list-rename",
        "enghi-list-schedule",
        "enghi-list-skip",
        "enghi-list-someday",
        "enghi-list-start",
        "enghi-list-to-next",
        "enghi-list-to-project",
        "enghi-list-up",
        "enghi-list-waiting",
        "enghi-status",
        "enghi-task-list",
        // Inserting a register puts what the person copied, as a yank does, and the list
        // shows text copied from buffers withheld from the agent (ADR 0288).
        "insert-register",
        "list-registers",
        // Emergency copies.
        "emergency-copies-back",
        "emergency-copies-refresh",
        "emergency-copy-compare",
        "emergency-copy-delete",
        "emergency-copy-recover",
        "emergency-copy-view",
        "recover-session",
        "revert-buffer",
        // A review runs git, on a worker, in a trusted project (ADR 0122), and killing one may
        // lose the person's comments, which only they may agree to.
        "review-branch",
        "review-commit",
        "review-kill",
        // The review layout takes the person's whole window tree out, and shows a review,
        // whose looks run git (ADR 0160).
        "review-layout",
        "review-mark-baseline",
        "review-pull-request",
        "review-range",
        // A step through a pull request's commits opens a commit's review, which runs git
        // (ADR 0167).
        "review-checkpoint",
        "review-commits",
        "review-commits-display",
        "review-commits-visit",
        "review-next-commit",
        "review-previous-commit",
        "review-pull-request-whole",
        // A start in a space finds its repositories' projects and opens the review menu for
        // one, or a pull request's review on its head's worktree (ADR 0163, ADR 0322).
        "review-checkout",
        "review-space-pull-request",
        "review-worktree",
        "review-refresh",
        "review-session",
        "review-staged",
        "review-uncommitted",
        "review-unstaged",
        // Decisions stage, revert and save at the person's word, and viewed is their record
        // of what they read: no agent tool decides (ADR 0122, step 5).
        "review-accept",
        "review-ask",
        "review-reject",
        "review-undo",
        "review-viewed",
        // Jumping to the source opens files and makes a buffer of a side (step 3).
        "review-visit",
        "review-visit-checkout",
        "review-visit-side",
        // The person's comments are theirs alone to write (ADR 0122, Q11).
        "review-comment",
        "review-edit-comment",
        "review-keep-draft",
        "review-remove-comment",
        "review-resolve",
        // What goes to an agent session is the person's typing, and its message theirs to
        // change (ADR 0122, step 12).
        "review-message-drop",
        "review-message-send",
        "review-message-take",
        "review-send",
        // Folding the agent's comments hides what it wrote from the person, who alone chooses
        // how much of it to see.
        "review-fold-agents",
        // A saved review opens again by running git, and forgetting one removes the person's
        // comments (ADR 0122, step 6).
        "review-forget",
        "review-resume",
        // What the filter hides is the person's choice of what to read (ADR 0122, step 6b),
        // and so is what they hide by hand (step 6c).
        "review-filter",
        "review-files-hide",
        "review-files-show-all",
        // Picking a mark in a list, which `C-u C-SPC` reaches from the channel (ADR 0088).
        "consult-mark",
        // Picking a line in a list of the buffer's, whose rows are its text (ADR 0154).
        "consult-line",
        // The completion popup is a float for the keyboard (ADR 0138, step 9).
        "completion-at-point",
        // It takes out what the person chose (ADR 0295).
        "completion-history-clear",
        "completion-popup-insert",
        "completion-popup-insert-name",
        "completion-popup-insert-or-next",
        "completion-popup-next",
        "completion-popup-previous",
        "completion-popup-quit",
        // So are the stops of what it put in (ADR 0379).
        "snippet-next",
        "snippet-previous",
        "snippet-quit",
        "new-snippet",
        // A diff's hunk opens its file, at a path the diff names, which may be absolute or go
        // up with `..` (ADR 0334); letting a diff take typing is the person's choice too.
        "diff-goto-source",
        "ocaml-find-alternate-file",
        "diff-toggle-read-only",
        // Opening and writing files by a path the person typed (ADR 0087); the channel has
        // its own `open`. `dired` reads its directory in the same prompt, and the listing's
        // commands that open a file, show a buffer or write the clipboard do so in the host,
        // after the command, where the channel's guards no longer see it (ADR 0134).
        "dired",
        "dired-copy-filename-as-kill",
        "dired-create-directory",
        "dired-display-file",
        "dired-do-copy",
        "dired-do-delete",
        "dired-do-delete-confirmed",
        "dired-do-flagged-delete",
        "dired-toggle-read-only",
        "wdired-exit",
        "wdired-finish-edit",
        "browse-url-of-dired-file",
        // They hand files to the system's apps, which a person asks for (ADR 0319).
        "dired-do-open",
        "dired-do-open-confirmed",
        "wdired-rename-over-confirmed",
        "wdired-rename-over-refused",
        "dired-do-overwrite-confirmed",
        "dired-do-rename",
        "dired-find-file",
        "dired-find-file-other-window",
        "dired-jump",
        "quit-window",
        "recentf-open",
        "find-file",
        "open-large-file",
        "open-menu",
        "write-file",
        "write-file-over",
        // Killing a buffer, which can lose unsaved text (ADR 0088).
        "kill-buffer",
        "kill-buffer-anyway",
        // Trusting a project to run its code, and taking that back (ADR 0114).
        "trust-project",
        "untrust-project",
        // Exiting, and leaving what the person is doing.
        "keyboard-quit",
        "save-buffers-kill-terminal",
        // Its questions, one a file, are the person's to answer.
        "save-some-buffers",
        "quit-when-idle",
        // A hosted session's saved screen, which an agent must not read (ADR 0121).
        "session-explain-file",
        // A hosted session's `claude`, a process the person starts (ADR 0121).
        "claude",
        "session-adopt",
        "session-fork",
        "session-switch-mode",
        // Every project's conversations, which no agent gets (ADR 0145).
        "session-search",
        "session-search-scope",
        "session-search-read",
        "session-search-fork",
        "conversation-go",
        "conversation-fork",
        "conversation-revert",
        // A native session's buffer, withheld from agents, whose keys the host carries out
        // after the command (ADR 0165).
        "native-session-copy-markdown",
        "native-session-cycle-mode",
        // Connects the conversation to the person's account on claude.ai (ADR 0181).
        "native-remote-control",
        "native-remote-control-address",
        "native-remote-control-confirmed",
        "native-session-next-prompt",
        "native-session-next-tool",
        "native-session-previous-prompt",
        "native-session-previous-tool",
        "native-session-result",
        "native-session-toggle",
        // Starts a second opencode for a moment (ADR 0341, step 7.4).
        "native-session-read-earlier",
        "native-session-todo",
        "native-session-toggle-images",
        // Shows the pictures a buffer's links name, which may start the view helper
        // (ADR 0246, PR 8).
        "org-toggle-inline-images",
        "markdown-toggle-inline-images",
        // Drops what the person typed in a field's buffer or a code block's (ADR 0286, ADR 0384).
        "csv-field-abort",
        "markdown-code-block-abort",
        "native-session-visit",
        "native-session-visit-pick",
        // A native session's composer, queue and denial's note: the person's message and
        // answers (ADR 0165, step 2).
        "native-request-note-text",
        // A call's line (ADR 0182).
        "native-request-allow",
        "native-request-deny",
        "native-request-first",
        "native-request-input",
        "native-request-last",
        "native-request-leave",
        "native-request-note",
        "native-request-read-back",
        "native-request-read-on",
        "native-session-request",
        // A call's questions' float (ADR 0310).
        "native-request-answer",
        "native-request-decline",
        "native-request-next-choice",
        "native-request-next-question",
        "native-request-own-text",
        "native-request-pick",
        "native-request-previous-choice",
        "native-request-previous-question",
        "native-request-take",
        // A plan's approvals with a mode, and its edit (part 3d).
        "native-plan-approve-accept-edits",
        "native-plan-approve-auto",
        "native-plan-edit",
        "native-plan-approve",
        "native-plan-cancel",
        "native-plan-confirmed",
        "native-command-output",
        "native-composer-cancel",
        "native-composer-command",
        "native-composer-effort",
        "native-composer-model",
        "native-composer-next",
        "native-composer-past-prompt",
        "native-composer-reference",
        // It takes out what the person sent (ADR 0165).
        "native-prompt-history-clear",
        "native-composer-previous",
        "native-composer-send",
        "native-composer-transcript",
        "native-queued-down",
        "native-queued-drop",
        "native-queued-edit",
        "native-queued-up",
        "native-session-compose",
        "native-session-interrupt",
        "native-session-queue",
        "native-session-take-suggestion",
        // Sending to a session is the person's typing into its terminal (ADR 0120, Q15).
        "session-follow-message",
        "session-mention",
        // It reads the clipboard and may start `sips` (ADR 0142).
        "session-yank-image",
        "session-resume",
        "session-send",
        "session-send-diagnostics",
        "session-fix-error",
        "session-stop",
        "sessions-resume",
        // A stop of a native session's host ends a process (ADR 0312, step 6b), and an attach
        // takes a session over from a host no oso has (step 7a).
        "session-host-stop",
        "session-host-attach",
        // What puts a session's terminal or `*Spaces*` in front of the person's keys, and
        // what changes which sessions ask for them (ADR 0121, step 3).
        "sessions",
        "sessions-select",
        "session-next-done",
        "session-next-waiting",
        // Whether the person is called by a sound (ADR 0358).
        "notify-quiet",
        "notify-try",
        "sessions-archive",
        "sessions-pin",
        "session-archive",
        "session-pin",
        // The float `claude` opens: it starts, shows, resumes and archives sessions (ADR 0333).
        "session-pick",
        "session-pick-mark",
        "session-pick-archive",
        // A session's name, which the person reads the list and its buffers by (ADR 0155).
        "session-rename",
        "session-rename-to",
        // What wakes an orchestrator's turn is the person's to choose (ADR 0302).
        "session-wake",
        "session-wakes-toggle",
        // A worker's report, whose buffer is withheld from agents (ADR 0352).
        "session-report-show",
        "session-report-visit",
        "session-report-refresh",
        "sessions-show",
        // Archives sessions, closing their buffers (ADR 0275).
        "sessions-tidy",
        "space-switch",
        "space-zoom",
        // What is in front of the person's keys, all of it (ADR 0194).
        "spaces-mode",
        // Issue spaces, whose repositories agents reach and whose sessions closing stops (ADR
        // 0136).
        "space-add-repo",
        "space-close",
        "space-confirm",
        "space-instructions",
        "space-new",
        "space-new-repository",
        "space-new-directory",
        "space-directory",
        "space-orchestrator-start",
        "space-orchestrator-replace",
        "space-remove-repo",
        "space-rename",
        "space-rename-to",
        "space-set-issue",
        "space-issue-to",
        "worktree-move-to",
        "session-move-to",
        "space-enter-duplicate",
        "space-use-repo",
        "space-reopen",
        // Whether agents may close a space at all (ADR 0275).
        "space-toggle-permanent",
        // A space's pull requests, which run gh, open a page and write the clipboard (ADR
        // 0243).
        "space-pulls",
        "space-pulls-refresh",
        "space-pulls-all",
        "space-pull-open",
        "space-pull-copy-link",
        "space-pull-view",
        // What a space waits on, added by hand with gh, or forgotten (ADR 0275).
        "space-pull-add",
        "space-pull-remove",
        // A space's finish, which fetches, stops sessions and removes worktrees (ADR 0275).
        "space-finish",
        "space-finish-go",
        "space-finish-refresh",
        "space-finish-mark",
        "sessions-finish",
        // Deleting a closed space, which moves its directory aside (ADR 0275).
        "space-delete",
        "spaces-delete-closed",
        "space-delete-go",
        "sessions-delete",
        "sessions-move",
        "sessions-pull-open",
        "sessions-pull-copy-link",
        // Worktree sessions, which run git, gh and a session (ADR 0121).
        "brief-cancel",
        "brief-send",
        "session-start-shared",
        "session-worktree",
        "worktree-list",
        "worktree-remove",
        "worktree-list-refresh",
        "worktree-list-remove",
        "worktree-remove-confirmed",
        "worktree-remove-stop",
        "worktree-remove-stop-confirmed",
        // A terminal, which runs a program and takes the person's keys (ADR 0120).
        "terminal",
        // Letting an agent read a terminal is the person's to give and to take back
        // (ADR 0120, Q16).
        "terminal-allow-agent-read",
        "terminal-char-mode",
        "terminal-copy-link",
        "terminal-copy-mode",
        "terminal-copy-mode-copy",
        "terminal-copy-mode-exit",
        "terminal-copy-mode-exit-and-send",
        "terminal-copy-mode-search",
        "terminal-copy-mode-set-mark",
        "terminal-deny-agent-read",
        // The floating terminal starts a shell and takes the person's keys (ADR 0202).
        "terminal-float-cycle-position",
        "terminal-float-find",
        "terminal-float-next",
        "terminal-float-previous",
        "terminal-float-toggle",
        "terminal-float-toggle-cd",
        "terminal-float-window-toggle",
        "terminal-next-prompt",
        // A link opens a page or the system's opener, and its target is the program's
        // (ADR 0120, "OSC 52 writes and links, as amended").
        "terminal-open-link",
        "terminal-paste-lines",
        "terminal-previous-prompt",
        "terminal-send-interrupt",
        "terminal-send-next-key",
        "terminal-semi-char-mode",
        "terminal-yank",
        // A git status runs git, which stages and unstages, and visits a file (ADR 0127).
        "git-refresh",
        "git-stage",
        "git-stage-all",
        "git-status",
        "git-toggle",
        "git-unstage",
        "git-unstage-all",
        "git-visit",
        // Committing runs git with the repository's hooks, and the log stops it (step 1b).
        "git-commit",
        "git-commit-amend",
        "git-commit-cancel",
        "git-commit-extend",
        "git-commit-finish",
        "git-commit-next-message",
        "git-commit-previous-message",
        "git-commit-reword",
        "git-discard",
        "git-discarded",
        "git-discarded-refresh",
        "git-draft-commit-message",
        "git-fix-with-agent",
        "git-remove-stale-lock",
        "git-restore-discarded",
        "git-review",
        "git-show-log",
        "git-stop",
        // Fixup and squash at point, and pushes, pulls and fetches, which talk to a remote
        // (step 2).
        "git-commit-fixup",
        "git-commit-squash",
        "git-fetch",
        "git-fetch-all",
        "git-pull",
        // Pulling from the push target and from a branch read in a prompt (ADR 0225).
        "git-pull-elsewhere",
        "git-pull-from",
        "git-pull-push-remote",
        "git-push",
        "git-push-confirmed",
        "git-push-elsewhere",
        "git-push-to",
        "git-push-to-remote",
        "git-push-upstream",
        // Continuing, skipping and aborting what is stopped, with the repository's hooks
        // (step 3a).
        "git-abort",
        "git-abort-confirmed",
        "git-continue",
        "git-skip",
        "git-skip-confirmed",
        // Stashing, applying, popping and dropping, with the repository's hooks (step 3b).
        "git-stash",
        "git-stash-apply",
        "git-stash-drop",
        "git-stash-drop-confirmed",
        "git-stash-message",
        "git-stash-pick",
        "git-stash-pop",
        // The staged changes alone, or keeping them (step 3c).
        "git-stash-keep-index",
        "git-stash-staged",
        // Branches, checked out, made, renamed and deleted with the repository's hooks (step 3b).
        "git-branch-checkout",
        "git-branch-create",
        "git-branch-create-checkout",
        "git-branch-delete",
        "git-branch-delete-confirmed",
        "git-branch-name",
        "git-branch-new-name",
        "git-branch-pick",
        "git-branch-rename",
        "git-branch-start",
        // Merging another branch, or squashing it into the index, with the hooks (step 3c).
        "git-merge",
        "git-merge-confirmed",
        "git-merge-squash",
        // Tags deleted, pushed and deleted from a remote, after a question (step 3c).
        "git-tag-confirmed",
        "git-tag-delete",
        "git-tag-delete-remote",
        "git-tag-pick",
        "git-tag-push",
        "git-tag-remote",
        // A file's annotation, which runs git and gives it a buffer's text (ADR 0209).
        "git-annotate",
        "git-annotate-changeset-diff",
        "git-annotate-diff",
        "git-annotate-file-log",
        "git-annotate-find-revision",
        "git-annotate-log",
        "git-annotate-next-revision",
        "git-annotate-previous-revision",
        "git-annotate-previous-to-line",
        "git-annotate-refresh",
        "git-annotate-revision-at-line",
        "git-annotate-toggle-columns",
        "git-annotate-visit",
        "git-annotate-working",
        // The graph, which runs git, opens reviews and writes the clipboard (step 4).
        "git-graph",
        "git-graph-all",
        "git-graph-branch",
        "git-graph-branch-name",
        "git-graph-checkout",
        "git-graph-cherry-pick",
        "git-graph-confirmed",
        "git-graph-copy-id",
        // Its filters, which read it again (step 4c).
        "git-graph-filter-author",
        "git-graph-filter-clear",
        "git-graph-filter-diff",
        "git-graph-filter-ignore-case",
        "git-graph-filter-invert",
        "git-graph-filter-message",
        "git-graph-filter-no-merges",
        "git-graph-filter-pickaxe",
        "git-graph-filter-since",
        "git-graph-filter-until",
        "git-graph-label",
        "git-graph-mark",
        "git-graph-of",
        "git-graph-other",
        "git-graph-refresh",
        "git-graph-revert",
        "git-graph-review",
        "git-graph-tag",
        "git-graph-tag-message",
        "git-graph-tag-name",
        "git-graph-toggle-all",
        "git-pr-browse",
        "git-pr-checks",
        "git-pr-confirmed",
        "git-pr-copy-link",
        "git-pr-create",
        "git-pr-create-base",
        "git-pr-create-cancel",
        "git-pr-create-finish",
        "git-pr-list",
        "git-pr-merge-commit",
        "git-pr-merge-rebase",
        "git-pr-merge-squash",
        "git-pr-next-message",
        "git-pr-open",
        "git-pr-previous-message",
        "git-pr-refresh",
        "git-pr-review",
        "git-pr-send-check",
        "git-pr-send-failing",
        "git-pr-send-thread",
        "git-pr-send-unresolved",
        "git-pr-view",
        "git-pr-visit",
        "github-issue-copy-link",
        "github-issue-open",
        "github-issue-refresh",
        "github-issue-visit",
        "github-issue-worktree",
        "github-issues",
        // A buffer float's key, which the person types (ADR 0193).
        "buffer-float-close",
        "buffer-float-quit",
        // Whitespace's marks, which show lookalike spaces (ADR 0097).
        "global-whitespace-mode",
        // It writes the clipboard (ADR 0231).
        "image-mode-copy-file-name-as-kill",
        // They open another file, as `C-x C-f` does (ADR 0231, step 4b-2).
        "image-next-file",
        "image-open-in-window",
        "image-previous-file",
        // A PDF's search, which reads a prompt as it is typed (ADR 0231).
        "pdf-isearch-backward",
        "pdf-isearch-done",
        "pdf-isearch-forward",
        "pdf-isearch-occur",
        "pdf-isearch-repeat-backward",
        "pdf-isearch-repeat-forward",
        "pdf-occur",
        "pdf-occur-done",
        // It starts the system's viewer on the PDF's file (ADR 0249).
        "pdf-view-open-externally",
        "imenu",
        // The theme, which is the person's and is remembered on disk (ADR 0089).
        "load-theme",
        // A server's code actions edit buffers by the person's pick (ADR 0138, step 13, Q9).
        "lsp-code-action-apply",
        "lsp-code-action-confirm",
        "lsp-code-actions",
        "lsp-describe-at-point",
        "lsp-describe-close",
        "lsp-describe-scroll-down",
        "lsp-describe-scroll-up",
        "lsp-diagnostics",
        // Answering can make the server run a program (ADR 0192, step 5).
        "lsp-format-buffer",
        "lsp-go-to-xref",
        "lsp-rename",
        "lsp-rename-apply",
        "lsp-rename-cancel",
        "lsp-rename-to",
        // Hints are for the person's eyes, and an agent's text has none (ADR 0369).
        "lsp-inlay-hints-mode",
        "lsp-restart",
        // It runs a program, the project's own code (ADR 0349).
        "lsp-run-recipe",
        "lsp-shutdown",
        "lsp-start",
        // They run the project's build (ADR 0356, ADR 0359).
        "java-reload-project",
        "kotlin-reload-project",
        // They run a program of others that writes a file in the project (ADR 0346).
        "swift-bind-xcode",
        "swift-bind-xcode-again",
        "swift-use-xcode-project",
        "swift-use-xcode-scheme",
        // The size of the frame's text and its font, the person's too (ADR 0324, ADR 0338).
        "set-font",
        // It would have the person's next save move a whole file (ADR 0392).
        "set-indentation",
        "text-scale-decrease",
        "text-scale-increase",
        "text-scale-reset",
        "toggle-theme",
        // The browser area, in front of the person, and its width, remembered on disk
        // (ADR 0234).
        "window-toggle-side-windows",
        "browser-area-wider",
        "browser-area-narrower",
        // The person's yes to the agent's question about saving.
        "save-buffer-the-agent-opened",
        // Keys: the channel passes a count or text instead.
        "digit-argument",
        "negative-argument",
        "self-insert-command",
        "universal-argument",
        // The OS clipboard.
        "yank",
        // Pick a kill from a list, or go through them right after a yank (ADR 0091).
        "consult-yank-pop",
        "yank-pop",
        // isearch, which reads keys (ADR 0082).
        "isearch-backward",
        "isearch-backward-regexp",
        "isearch-delete-char",
        "isearch-exit",
        "isearch-forward",
        "isearch-forward-regexp",
        "isearch-mark-all",
        "isearch-mark-next",
        "isearch-mark-previous",
        "isearch-newline",
        "isearch-printing-char",
        "isearch-query-replace",
        "isearch-query-replace-regexp",
        "isearch-repeat-backward",
        "isearch-repeat-forward",
        "isearch-ring-advance",
        "isearch-ring-retreat",
        "isearch-toggle-case-fold",
        "isearch-toggle-migemo",
        "isearch-toggle-regexp",
        "isearch-yank-pop",
        "isearch-yank-kill",
        "isearch-yank-word-or-char",
        // Jumps, which read keys (ADR 0116).
        "avy-delete-char",
        "avy-goto-char-timer",
        "avy-goto-end-of-line",
        "avy-goto-line",
        "avy-isearch",
        "avy-printing-char",
        "avy-show-labels",
        // Keyboard macros, whose replay types keys (ADR 0113).
        "kmacro-end-and-call-macro",
        "kmacro-end-macro",
        "kmacro-start-macro",
    ];

    /// A page's find, which reads and marks the person's page (ADR 0206, "Find in a page").
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    const BROWSER_FIND: [&str; 5] = [
        "browser-find",
        "browser-find-backward",
        "browser-find-next",
        "browser-find-previous",
        "browser-find-done",
    ];

    /// Which sites agents may open, or show the person unasked, is the person's to change
    /// (ADR 0206).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    const BROWSER_SITES: [&str; 4] = [
        "browser-agent-site-forget",
        "browser-agent-site-forget-host",
        "browser-show-site-forget",
        "browser-show-site-forget-host",
    ];

    /// An extension's own page, which may change what it does (B5), and the reload of the
    /// person's own, which restarts oso (ADR 0311).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    const BROWSER_EXTENSIONS: [&str; 3] = [
        "browser-extension",
        "browser-extension-page",
        "browser-extensions-reload",
    ];

    /// The list of the open pages, which shows the addresses of pages withheld from agents.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    const BROWSER_PAGES: [&str; 9] = [
        "browser-list-pages",
        "browser-pages-go",
        "browser-pages-close",
        "browser-pages-refresh",
        "browser-pages-next",
        "browser-pages-previous",
        "browser-pages-next-screen",
        "browser-pages-previous-screen",
        "browser-pages-narrow",
    ];

    /// The bookmarks are the person's addresses, and the calendar their schedule (ADR 0253).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    const BROWSER_BOOKMARKS: [&str; 6] = [
        "browser-bookmark-page",
        "browser-list-bookmarks",
        "browser-bookmark-delete-confirmed",
        "browser-calendar",
        // The list of downloads names their files (ADR 0313).
        "browser-downloads",
        "browser-download-cancel",
    ];

    /// A page's zoom (ADR 0313, "Zoom").
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    const BROWSER_ZOOM: [&str; 3] = ["browser-zoom-in", "browser-zoom-out", "browser-zoom-reset"];

    /// The commands the agent channel refuses (ADR 0085). A change here is a change to what an
    /// agent may do in a person's editor, so it shows in review.
    #[test]
    fn the_agent_channel_refuses_what_needs_a_person() {
        let mut person: Vec<&str> = registry()
            .iter()
            .filter(|(_, command)| command.reach == Reach::Person)
            .map(|(_, command)| command.name)
            .collect();
        person.sort_unstable();
        let mut expected = PERSON.to_vec();
        expected.extend(QUERY_REPLACE);
        #[cfg(feature = "dev")]
        expected.extend([
            "dev-buffer-float",
            "dev-panic",
            "dev-read-date",
            "dev-read-passphrase",
            "dev-stall",
        ]);
        // They load CEF, start curl, tar and codesign, or restart oso (ADR 0206).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        expected.extend([
            "browser-open",
            "browser-open-address",
            "browser-history-clear",
            "browser-history-clear-confirmed",
            "browser-update-check",
            "dist-update-check",
            "dist-update-install",
            "browser-update-install",
            "browser-update-install-answer",
            "browser-rollback",
            "browser-rollback-confirmed",
            // They read the keychain, start curl and write the fonts folder (ADR 0377).
            "theme-font-install",
            "theme-font-install-confirmed",
            "theme-font-cancel",
            // A page's own, on the person's pages, which agents never get (B3a).
            "browser-reload",
            "browser-back",
            "browser-forward",
            "browser-scroll-down",
            "browser-scroll-up",
            "browser-scroll-half-down",
            "browser-scroll-half-up",
            "browser-scroll-top",
            "browser-scroll-bottom",
            "browser-copy-address",
            "browser-go",
            "browser-go-address",
            "browser-stop",
            "browser-quote-key",
            "browser-link-hints",
            "browser-link-hints-new-page",
            "browser-page-text",
            "browser-page-text-follow",
            "browser-page-answer",
            "browser-page-confirmed",
            "browser-page-password",
            "browser-page-file",
            "browser-hint-key",
            "browser-hint-back",
            "browser-hint-cancel",
            "browser-open-in-brave",
            // The Edit menu's items, in the person's pages only.
            "browser-copy",
            "browser-cut",
            "browser-paste",
            "browser-select-all",
            "browser-undo",
            "browser-redo",
            // Lending a page to an agent, which then acts as the person on it (B6c).
            "browser-lend-page",
            "browser-end-loan",
            "browser-lend-to",
            "browser-lend-page-confirmed",
        ]);
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        expected.extend((BROWSER_FIND.into_iter().chain(BROWSER_EXTENSIONS)).chain(BROWSER_PAGES));
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        expected.extend((BROWSER_SITES.into_iter().chain(BROWSER_BOOKMARKS)).chain(BROWSER_ZOOM));
        expected.sort_unstable();
        assert_eq!(person, expected);
    }

    /// A `Look` command changes no buffer text, with a region and with a count either way
    /// (ADR 0085). What it may do to the kill ring and the clipboard, the channel decides.
    #[test]
    fn look_commands_change_no_text() {
        let registry = registry();
        let looks = registry
            .iter()
            .filter(|(_, command)| command.reach == Reach::Look);
        for (id, command) in looks {
            for args in [Args::NONE, Args::numeric(3), Args::numeric(-3)] {
                let mut editor = editor("one two three\nfour five\n  six\n");
                assert_eq!(run(&mut editor, "set-mark-command", Args::NONE).0, Ok(()));
                assert_eq!(run(&mut editor, "forward-word", Args::numeric(2)).0, Ok(()));
                let before = editor.current().1.content_id();
                let mut ctx = Ctx::new(&mut editor);
                // Failing is fine here: a motion at the end, or a number with no answer.
                let _ = registry.execute(id, &mut ctx, args);
                let buffer = editor.current().1;
                assert_eq!(buffer.content_id(), before, "{} {args:?}", command.name);
                assert!(!buffer.is_modified(), "{} {args:?}", command.name);
            }
        }
    }

    /// What a command's argument or name says it needs settles its reach, whatever the list
    /// above holds (ADR 0085).
    #[test]
    fn passphrases_the_clipboard_and_dev_commands_need_a_person() {
        for (_, command) in registry().iter() {
            let needs_a_person = matches!(
                command.args,
                ArgSpec::Passphrase { .. } | ArgSpec::CountAndClipboard
            ) || command.name.starts_with("dev-");
            if needs_a_person {
                assert_eq!(command.reach, Reach::Person, "{}", command.name);
            }
        }
    }
}
