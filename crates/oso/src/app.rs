//! The application: the window, the event loop handler and the glue between them and the editor
//! (ADR 0004). It turns the window's events into key presses, wheel scrolling and frames, starts
//! file loads and saves and takes in what they report. This file holds the state and what the
//! concerns share; each concern has a module, and `shell` alone knows the window system (ADR 0070).
//!
//! Must not depend on: wgpu or OS bindings. Editor logic belongs in oso-core
//! and commands, not here.

use std::time::Instant;

use oso_core::command::Effects;
use oso_core::editor::{Editor, Status};
use oso_core::window::WindowId;

mod agent;
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
mod browser;
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
mod browser_update;
mod cards;
mod clipboard;
mod completion_history;
mod completions;
mod configuration;
mod conflicts;
#[cfg(feature = "dev")]
mod control;
mod copies;
mod debug;
#[cfg(target_os = "macos")]
mod device;
mod dictation;
mod diff_visits;
mod dired;
mod done_word;
mod draw;
mod enghi;
mod events;
#[cfg(target_os = "macos")]
mod fence;
mod files;
mod flash;
mod flutter;
mod fonts;
mod freer;
mod greps;
mod handover;
mod held_starts;
mod idle_quit;
mod images;
mod ime;
mod indent_reads;
mod inline_images;
mod input;
mod input_history;
mod jejeje;
mod jumps;
mod key_list;
mod loads;
mod log_gate;
mod migemo;
mod motion;
mod notice;
#[cfg(target_os = "macos")]
mod one_line;
mod opener;
mod org;
mod other_window;
mod previews;
#[cfg(unix)]
mod process_dir;
mod project_lists;
mod projects;
mod recent_files;
mod reloads;
mod restart;
mod results;
mod reviews;
mod runs;
mod saves;
mod searches;
mod servers;
mod sessions;
mod shell_command;
mod shown_theme;
mod slices;
mod stamped;
mod starts;
mod syntax;
mod tables;
mod terminals;
mod theme_file;
mod translucency;
mod trims;
mod user_event;
mod utc_offset;
mod vcs;
mod walks;
mod wraps;
mod xcode;
// The window system under one name: oso's own on macOS, winit elsewhere (ADR 0070, stage 3).
#[cfg(target_os = "macos")]
mod native;
#[cfg(not(target_os = "macos"))]
mod shell;
#[cfg(target_os = "macos")]
use native as shell;

#[cfg(feature = "dev")]
use crate::dev;
use crate::dispatch::Dispatcher;
use crate::emergency::{Emergency, Offer};
use crate::saver::Leaving;
use draw::View;
use loads::Load;
pub use log_gate::LogGate;
use oso_platform::window::Held;
use shell::Loop;
pub use shell::{Waker, run};
pub use theme_file::ThemeRead;
pub use user_event::UserEvent;

/// Top-level application state.
///
/// - `view`: the window and what draws into it.
/// - `editor`: the editor state that commands operate on.
/// - `dispatcher`: keymaps and commands, which turn keys into changes.
/// - `modifiers`: the modifier keys held, as the window system last reported them.
/// - `loads`: files loading in the background.
/// - `disk`: what is known of open files on disk.
/// - `dev`: the control socket, in dev builds where it started.
pub struct App {
    view: Option<View>,
    editor: Editor,
    dispatcher: Dispatcher,
    modifiers: Held,
    /// Wakes the event loop from other threads.
    waker: Waker,
    loads: Vec<Load>,
    /// What is known of open files on disk, and the thread that looks at them.
    disk: reloads::Disk,
    /// The user configuration file's thread, and what has been said of the file (ADR 0108).
    configuration: configuration::Configuration,
    /// Drops what the UI thread is done with and would take long to drop: a reloaded file's
    /// text, a replaced user keymap.
    freer: freer::Freer,
    /// An exit waiting for running saves, once this instance has agreed to go.
    leaving: Leaving,
    /// Since when no terminal is busy, while an exit waits for that (ADR 0133).
    idle_quit: idle_quit::IdleClock,
    /// What the panic hook and the end of the event loop write (ADR 0062).
    emergency: Emergency,
    /// The emergency copies on offer (ADR 0064).
    offer: Offer,
    /// The key held down, whose repeats are dropped until the next press once it answered or oso
    /// moved point.
    held_key: input::HeldKey,
    /// A file has loaded, so copies may belong to it. Asked for here, as a load's end can
    /// come on the frame path, and looked into before the event loop waits.
    scan_for_copies: bool,
    /// When the process started, until the first frame is presented.
    started: Option<Instant>,
    /// Wheel and trackpad scrolling not yet worth a whole row or column.
    wheel: input::Wheeling,
    /// Wheel and trackpad scrolling held while `!` or an undo goes on, in rows and columns, a
    /// sum for each window, which scrolls after the keys held with it (ADR 0119).
    held_wheel: Vec<(WindowId, isize, isize)>,
    /// When work over turns last drew a frame (ADR 0119).
    pace: slices::Pace,
    /// What each tiled window's modeline and the echo area said when a frame was last drawn
    /// or asked for, and room to compare it with what they would say now (ADR 0112).
    statuses: Vec<(WindowId, Status)>,
    next_statuses: Vec<(WindowId, Status)>,
    /// What oso has told the OS about the input method (ADR 0069).
    ime: ime::ImeState,
    /// The OS clipboard's threads, or none if they could not start (ADR 0074).
    clipboard: Option<oso_platform::clipboard::Clipboard>,
    /// A secret copy on the clipboard whose clear has not answered (ADR 0283).
    secret_copy: clipboard::SecretCopy,
    /// The dictation under way, and text waiting for a composition to end (ADR 0175).
    dictations: dictation::Dictations,
    /// jejeje: whether `je` was found, and its thread (ADR 0191).
    jejeje: jejeje::Jejeje,
    /// Flutter: what is kept for each package (ADR 0343).
    flutter: flutter::Flutter,
    /// The programs under the debugger (ADR 0371).
    debugger: debug::Debugger,
    /// The devices shown, and those oso turned on (ADR 0357).
    #[cfg(target_os = "macos")]
    devices: device::Devices,
    /// The window of a file's previews (ADR 0360).
    previews: previews::Previews,
    /// The Xcode project being bound for Swift's server (ADR 0346).
    xcode: xcode::Xcode,
    /// `diff-goto-source`'s looks for a hunk's file (ADR 0334).
    diff_visits: diff_visits::DiffVisits,
    /// The conflict scans under way (ADR 0335).
    conflict_scans: conflicts::ConflictScans,
    /// The shell commands `M-!` and `M-&` run (ADR 0261).
    shells: shell_command::Shells,
    /// The runs of `compile` (ADR 0361): a question's, and the looks for places.
    runs: runs::Runs,
    /// enghi's thread (ADR 0191).
    enghi: enghi::Enghi,
    /// Org's tangle: its thread, its question and the files that tangle unasked (ADR 0228).
    tangle: org::Tangle,
    /// The Org outline's thread, once a command asked it for a large buffer's outline.
    org_outlines: Option<std::sync::mpsc::Sender<oso_core::editor::OrgOutlineRequest>>,
    /// isearch's worker (ADR 0082).
    searcher: searches::Searcher,
    /// The thread that reads migemo's dictionary, and what became of it (ADR 0116).
    migemo_reader: migemo::MigemoReader,
    /// Soft wrap's worker (ADR 0100).
    wrapper: wraps::Wrapper,
    /// Syntax highlighting's worker (ADR 0111).
    syntax: syntax::Syntax,
    /// The completion worker, for a list past 5000 candidates (ADR 0096).
    completer: completions::Completer,
    /// The theme remembered from before, being read until the window opens, what writes the
    /// theme shown last, and which one it was given, with the configuration's default theme
    /// then (ADR 0089, ADR 0108).
    theme_read: Option<ThemeRead>,
    theme_writer: theme_file::Writer,
    /// The recent files' stamps, the person's visits loading, and their threads (ADR 0148).
    recent: recent_files::RecentFiles,
    /// The items the person chose from the completion popup, and their thread (ADR 0295).
    chosen: completion_history::Chosen,
    /// The prompts' histories that are kept (ADR 0395).
    answers: input_history::Answers,
    /// The renderer's themes, each a name and what it is, the default first: made once, as
    /// making them resolves every theme's colours.
    themes: Vec<(&'static str, &'static str)>,
    remembered_theme: shown_theme::ShownTheme,
    /// The font families the frame's text is drawn in, with the one `set-font` chose, and the
    /// listing of those it offers (ADR 0338).
    fonts: fonts::Fonts,
    /// The threads that list directories for a prompt that reads a path (ADR 0087), and for
    /// the directory editor (ADR 0134).
    lister: crate::lister::Lister,
    table_lister: tables::Lister,
    /// The directory editor's listings (ADR 0134).
    dired: dired::Listings,
    /// The thread that finds each file's project (ADR 0114).
    projects: crate::project::Detector,
    /// The home directory, after which no EditorConfig is read (ADR 0115).
    home: crate::loader::Home,
    /// The thread that reads EditorConfig after `C-x C-w` (ADR 0115).
    editorconfigs: crate::loader::EditorConfigReader,
    /// The thread that walks a project's files for `project-find-file` (ADR 0114).
    walker: crate::walk::Walker,
    /// When the rows a walk sent are added if it sends nothing more.
    quiet_walk: walks::Quiet,
    /// The thread that looks for projects for `project-switch-project` (ADR 0197).
    scanner: crate::project::scan::Scanner,
    /// The rows the scan of the newest list of projects has found, kept for the next list.
    project_rows: project_lists::LastScan,
    /// The threads that search a project's files for `project-search` (ADR 0114).
    /// And the thread that searches a buffer's lines for `consult-line` (ADR 0154).
    grep: crate::grep::Grep,
    /// Applying a list's changes to its files (ADR 0368).
    applying: results::Applying,
    /// The thread that reads a search's row's file for its preview (ADR 0114).
    previewer: crate::grep::Previewer,
    /// The thread that holds and searches past conversations for `session-search` (ADR 0145).
    conversations: crate::sessions::history::History,
    /// The thread that reads and writes the record of trusted projects, if there is one.
    trust_file: Option<crate::config::TrustFile>,
    /// The sessions worker, which judges hosted sessions' screens (ADR 0121).
    sessions: Option<crate::sessions::worker::Worker>,
    /// The sessions oso hosts and remembers, and the internal `*Session explain*` buffer
    /// (ADR 0121).
    hosting: sessions::Hosting,
    /// What step 3 of ADR 0121 keeps of hosted sessions: the screen feed, their states, the
    /// `*Spaces*` list, spaces and attention.
    watch: sessions::Watch,
    /// The open reviews' threads and the review menu's counts (ADR 0122).
    reviews: reviews::Reviews,
    /// The git status buffers and their threads (ADR 0127).
    gits: vcs::GitStatuses,
    /// What keeps the log to warnings and errors around a buffer that may hold secrets
    /// (ADR 0078).
    log_gate: LogGate,
    /// The agent channel, once the person turns it on (ADR 0085).
    agent: agent::Agent,
    /// What opening and saving files start, and what waits for the person (ADR 0118).
    starting: starts::Starting,
    /// The cursor flash fading after a large jump (ADR 0097).
    flash: flash::Flash,
    /// How long a done word shows under toasts (ADR 0301, as amended).
    done_word: done_word::LineClock,
    /// How long a notice shows (ADR 0301, as amended).
    notice: done_word::LineClock,
    /// The terminals, by their buffers, and what they share (ADR 0120).
    terminals: terminals::Host,
    /// The language servers running (ADR 0138).
    servers: servers::Servers,
    /// The description at point whose Markdown is being parsed (ADR 0138).
    described: servers::hover::Described,
    /// When a jump reading its string shows its labels (ADR 0116).
    jump_timer: jumps::JumpTimer,
    key_list_timer: key_list::KeyListTimer,
    #[cfg(feature = "dev")]
    dev: Option<dev::DevState>,
    /// Key latency, startup and load times, for benchmarks (ADR 0025).
    #[cfg(feature = "dev")]
    timings: dev::Timings,
    /// Whether the window system brought any input, for flows, whose input is the dev socket's.
    /// Neither what nor how much, as a password may have been typed here by mistake.
    #[cfg(feature = "dev")]
    window_input: bool,
    /// Questions a control socket request opened, which keys from the window do not answer.
    #[cfg(feature = "dev")]
    remote_questions: Vec<oso_core::minibuffer::PromptId>,
    /// What a restart keeps, under `oso dev` or `oso-restart`: positions still to restore, the
    /// latest export, and what an import has brought so far.
    handover: handover::Handover,
    /// `oso-restart`: what it starts, and the restart under way (ADR 0133).
    restart: restart::Restart,
    /// The windows' views of pictures, and the thread that opens their files (ADR 0231).
    images: images::Images,
    /// The inline images of Org and Markdown buffers (ADR 0246, PR 8).
    inline_images: inline_images::InlineImages,
    /// The browser: its updater, if its thread started (ADR 0206, step B7), and CEF (B1d).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    browser: browser::Browser,
}

/// The home directory as the environment names it, if absolute (`oso_platform::privacy::home`).
/// It is what `~` stands for, and never a project (ADR 0114).
fn home() -> Option<std::path::PathBuf> {
    oso_platform::privacy::home()
}

impl App {
    /// An app with no window yet, showing `*scratch*`, with the clipboard of `source`.
    /// Loading threads and the clipboard report through `waker`, and `log_gate` is the
    /// installed logger's. It writes the theme chosen in `theme_directory`, and draws in the
    /// one `theme_read` brings, if it has by the time the window opens (ADR 0089).
    #[expect(
        clippy::too_many_lines,
        reason = "one line for each part of the app's state, which it starts"
    )]
    pub fn new(
        waker: Waker,
        started: Instant,
        emergency: Emergency,
        source: oso_platform::clipboard::Source,
        log_gate: LogGate,
        theme_directory: Option<std::path::PathBuf>,
        theme_read: ThemeRead,
    ) -> Self {
        let mut dispatcher = Dispatcher::new();
        dispatcher.set_publisher(emergency.publisher());
        let clipboard = clipboard::start(source, waker.clone());
        // What day it is, for a date prompt (ADR 0193).
        utc_offset::start(&waker);
        let disk = reloads::Disk::start(waker.clone());
        let (lister, projects) = (files::lister(&waker), projects::detector(&waker));
        let (home_dir, editorconfigs) = projects::editorconfig_reader(&waker);
        let walker = walks::walker(&waker);
        let scanner = project_lists::scanner(&waker);
        let (grep, previewer) = (greps::grep(&waker), greps::previewer(&waker));
        let sessions = sessions::worker(&waker, theme_directory.as_deref());
        // The browser's updater (ADR 0206), never from a test's app, which must not reach the
        // network.
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        let browser_updates = (!cfg!(test))
            .then(|| browser_update::start(&waker))
            .flatten();
        // Not from a test's app, which has no state directory of its own.
        if !cfg!(test) {
            previews::sweep_after_start();
        }
        let mut editor = starting_editor();
        let themes = configuration::theme_names();
        let configuration = configuration::Configuration::new(&themes);
        let remembered_theme = shown_theme::ShownTheme::first(configuration.default_theme());
        editor.set_themes(themes.clone(), 0);
        editor.set_listed(
            crate::commands::DIALECTS_LIST,
            crate::commands::dialect_rows(),
        );
        editor.set_listed(
            crate::commands::SEPARATORS_LIST,
            crate::commands::separator_rows(),
        );
        editor.set_listed(
            crate::commands::ENCODINGS_LIST,
            crate::commands::encoding_rows(),
        );
        editor.set_listed(
            crate::commands::STOPS_LIST,
            crate::commands::stop_rows(&editor),
        );
        Self {
            view: None,
            editor,
            dispatcher,
            modifiers: Held::NONE,
            // Before the waker moves in.
            conversations: sessions::conversations(&waker),
            tangle: org::Tangle::new(&waker),
            org_outlines: None,
            recent: recent_files::RecentFiles::start(theme_directory.clone()),
            chosen: completion_history::Chosen::default(),
            answers: input_history::Answers::default(),
            waker,
            loads: Vec::new(),
            disk,
            configuration,
            freer: freer::Freer::start(),
            leaving: Leaving::with_cell(emergency.agreement_cell()),
            idle_quit: idle_quit::IdleClock::default(),
            offer: emergency.offer(),
            emergency,
            held_key: input::HeldKey::default(),
            scan_for_copies: false,
            started: Some(started),
            home: home_dir,
            editorconfigs,
            wheel: input::Wheeling::default(),
            held_wheel: Vec::new(),
            pace: slices::Pace::default(),
            statuses: Vec::new(),
            next_statuses: Vec::new(),
            ime: ime::ImeState::default(),
            clipboard,
            secret_copy: clipboard::SecretCopy::default(),
            dictations: dictation::Dictations::default(),
            jejeje: jejeje::Jejeje::default(),
            flutter: flutter::Flutter::default(),
            debugger: debug::Debugger::start(theme_directory.clone()),
            #[cfg(target_os = "macos")]
            devices: device::Devices::default(),
            previews: previews::Previews::default(),
            xcode: xcode::Xcode::default(),
            diff_visits: diff_visits::DiffVisits::default(),
            conflict_scans: conflicts::ConflictScans::default(),
            shells: shell_command::Shells::default(),
            runs: runs::Runs::default(),
            enghi: enghi::Enghi::default(),
            searcher: searches::Searcher::default(),
            migemo_reader: migemo::MigemoReader::default(),
            wrapper: wraps::Wrapper::default(),
            syntax: syntax::Syntax::default(),
            completer: completions::Completer::default(),
            theme_read: Some(theme_read),
            hosting: sessions::Hosting::new(theme_directory.clone()),
            watch: sessions::Watch::default(),
            theme_writer: theme_file::Writer::start(theme_directory.clone()),
            themes,
            remembered_theme,
            fonts: fonts::Fonts::named(),
            lister,
            table_lister: tables::Lister::default(),
            dired: dired::Listings::default(),
            projects,
            walker,
            quiet_walk: walks::Quiet::default(),
            scanner,
            project_rows: project_lists::LastScan::default(),
            grep,
            applying: results::Applying::default(),
            previewer,
            trust_file: None,
            sessions,
            reviews: reviews::Reviews::default(),
            gits: vcs::GitStatuses::default(),
            log_gate,
            agent: agent::Agent::default(),
            starting: starts::Starting::new(),
            flash: flash::Flash::default(),
            done_word: done_word::LineClock::new(done_word::SHOWN),
            notice: done_word::LineClock::new(notice::SHOWN),
            terminals: terminals::Host::new(),
            servers: servers::Servers::default(),
            described: servers::hover::Described::default(),
            jump_timer: jumps::JumpTimer::default(),
            key_list_timer: key_list::KeyListTimer::default(),
            #[cfg(feature = "dev")]
            dev: None,
            #[cfg(feature = "dev")]
            timings: dev::Timings::new(started),
            #[cfg(feature = "dev")]
            window_input: false,
            #[cfg(feature = "dev")]
            remote_questions: Vec::new(),
            handover: handover::Handover::default(),
            restart: restart::Restart::default(),
            images: images::Images::new(theme_directory),
            inline_images: inline_images::InlineImages::default(),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            browser: browser::Browser::new(browser_updates),
        }
    }

    /// Answers control socket requests through `dev`.
    #[cfg(feature = "dev")]
    pub fn set_dev(&mut self, dev: Option<dev::DevState>) {
        self.dev = dev;
    }

    /// Does what commands asked for.
    fn apply(&mut self, event_loop: &Loop<'_>, effects: Effects) {
        let effects = effects.union(self.sync_clipboard());
        // A command that reads a branch waits for them as a yank does (ADR 0121).
        let effects = effects.union(self.sync_branch_wait());
        let input = self.flash_after_input();
        self.time_jump(input);
        self.time_key_list(input);
        self.forget_killed();
        if let Some(freed) = self.editor.take_crossing_freed() {
            self.freer.free(freed);
        }
        self.serve_files();
        self.serve_listings();
        self.stop_operation_if_asked();
        self.forget_listings();
        self.start_walks();
        self.start_project_scans();
        self.start_project_search();
        self.start_saves();
        self.start_released();
        self.settle_opens();
        self.start_trims();
        self.start_indent_reads();
        self.start_searches();
        self.start_reverts();
        self.sync_reviews();
        self.sync_git(true, false);
        self.answer_about_copies();
        self.remember_theme();
        if effects.redraw {
            self.request_redraw();
        }
        if effects.exit {
            self.leave(event_loop, false);
        }
    }

    fn request_redraw(&self) {
        if let Some(view) = &self.view {
            view.window.request_redraw();
        }
    }

    /// Starts handling an event: the log keeps to warnings and errors if a buffer that may hold
    /// secrets is shown, until the next event (ADR 0078).
    fn begin_logging(&self) {
        self.log_gate.begin(self.editor.shows_secret());
    }

    /// Keeps the log to warnings and errors until the next event if a buffer that may hold
    /// secrets is shown now.
    fn note_logging(&self) {
        self.log_gate.note(self.editor.shows_secret());
    }
}

/// An editor showing `*scratch*`, which knows the home directory and where oso started. Each
/// is read once: `~` stands for the home, and a path typed in a buffer with no file starts
/// in the start directory.
fn starting_editor() -> Editor {
    let mut editor = Editor::default();
    // jejeje is hidden until a look finds `je`, and enghi until `[enghi] url` is read
    // (ADR 0191), and Flutter until a package is visited (ADR 0343).
    let hidden = (crate::commands::jejeje::HIDDEN.iter())
        .chain(&crate::commands::enghi::HIDDEN)
        .chain(&crate::commands::flutter::HIDDEN)
        .copied();
    editor.set_hidden_commands(hidden.collect());
    editor.set_home(home());
    crate::commands::agent_sessions::list_wake_rules(&mut editor);
    if let Ok(directory) = std::env::current_dir() {
        editor.set_start_directory(directory);
    }
    editor
}
