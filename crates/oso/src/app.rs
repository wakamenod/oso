//! The application: the window, the event loop handler and the glue between them and the editor
//! (ADR 0004). It turns the window's events into key presses, wheel scrolling and frames, starts
//! file loads and saves and takes in what they report. This file holds the state and what the
//! concerns share; each concern has a module, and `shell` alone knows the window system (ADR 0070).
//!
//! Must not depend on: wgpu or OS bindings. Editor logic belongs in oso-core
//! and commands, not here.

use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::command::Effects;
use oso_core::editor::{Editor, Status};
use oso_core::window::WindowId;

mod agent;
mod clipboard;
mod completions;
mod configuration;
#[cfg(feature = "dev")]
mod control;
mod copies;
mod dictation;
mod dired;
mod draw;
mod enghi;
mod events;
mod files;
mod flash;
mod freer;
mod greps;
mod handover;
mod held_starts;
mod idle_quit;
mod ime;
mod input;
mod jejeje;
mod jumps;
mod loads;
mod log_gate;
mod migemo;
mod opener;
mod project_lists;
mod projects;
mod recent_files;
mod reloads;
mod restart;
mod reviews;
mod saves;
mod searches;
mod servers;
mod sessions;
mod shown_theme;
mod slices;
mod starts;
mod syntax;
mod terminals;
mod theme_file;
mod trims;
mod utc_offset;
mod vcs;
mod walks;
mod wraps;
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
use crate::emergency::{CopiesEvent, Emergency, Offer};
use crate::saver::{Leaving, SaveReport};
use crate::sessions::{state::ChangesFound, worker::SessionKey};
use draw::View;
use loads::Load;
pub use log_gate::LogGate;
use oso_platform::window::Held;
use shell::Loop;
pub use shell::{Waker, run};
pub use theme_file::ThemeRead;

/// Events sent to the event loop from other threads.
#[derive(Debug)]
pub enum UserEvent {
    /// A loading thread has an update for this buffer.
    Load(BufferId),
    /// A saving thread has ended.
    Save(SaveReport),
    /// The watcher saw open files change on disk (ADR 0083).
    Watch,
    /// The configuration's thread has found something new in the file (ADR 0108).
    Configuration,
    /// No emergency copy could be written, for this reason (ADR 0062).
    NoEmergencyCopies(String),
    /// A thread working on the emergency copies on offer has something to say (ADR 0064).
    Copies(CopiesEvent),
    /// The clipboard's threads wrote or read (ADR 0074).
    Clipboard(clipboard::ClipboardEvent),
    /// The dictation of this generation's thread says how it goes (ADR 0175).
    Dictation(u64, crate::dictation::state::Event),
    /// A dictation's fix answered, by its id: the fixes, or why none came (ADR 0175, step 2).
    DictationFix(u64, Result<crate::dictation::fix::Applied, String>),
    /// Dictation's learning was forgotten, or not (ADR 0175, step 3).
    DictationForgot(dictation::Forgot),
    /// The prompt history's thread read or wrote it (ADR 0165, step 2).
    PromptHistory(sessions::PromptHistoryEvent),
    /// An address written in a native session's reply was opened, or a path written there
    /// looked for (ADR 0198).
    TranscriptVisit(sessions::VisitDone),
    /// Dictation's learning log was read, or not, by how often it had been emptied (step 4).
    DictationLog(Option<String>, u64),
    /// jejeje's thread looked for `je` or carried out a command's request (ADR 0191).
    Jejeje(jejeje::Done),
    /// enghi's thread carried out a command's request (ADR 0191).
    Enghi(enghi::Done),
    /// The local time zone's offset from UTC, in seconds east, was read and changed, or none
    /// could be (ADR 0193).
    UtcOffset(Option<i32>),
    /// A whitespace scan ended (ADR 0113).
    Trim(oso_core::editor::TrimReport),
    /// isearch's worker found or counted something (ADR 0082).
    Search(oso_core::editor::SearchReport),
    /// Soft wrap's worker wrapped a window's rows (ADR 0100).
    Wrap(oso_core::display_map::wrap_map::WrapReport),
    /// A wrap job panicked, so its window asks for it again.
    WrapLost,
    /// The syntax worker highlighted a buffer, or stopped (ADR 0111).
    Syntax(oso_syntax::Report<syntax::SyntaxKey>),
    /// The completion worker built a list or matched an input (ADR 0096).
    Completion(oso_core::complete::CompletionReport),
    /// A completion job panicked on the worker.
    CompletionFailed,
    /// The lister answered a prompt that reads a path (ADR 0087).
    Listed,
    /// The file operations' thread told how one goes (ADR 0134).
    FileOps,
    /// The thread that finds projects answered (ADR 0114).
    Projects,
    /// A thread read the EditorConfig of a file `C-x C-w` named (ADR 0115).
    EditorConfig,
    /// The walker found a project's files, or ended (ADR 0114).
    Walked(crate::walk::Walked),
    /// The scan for projects to switch to found roots, or ended (ADR 0197).
    Scanned(crate::project::scan::Scanned),
    /// A project's search found rows, or ended (ADR 0114).
    Grepped(crate::grep::Found),
    /// A search of a buffer's lines found rows, or ended (ADR 0154).
    LinesFound(crate::grep::FoundLines),
    /// A search of conversations found rows, or ended, or the preview's text came (ADR 0145).
    Conversations(crate::sessions::history::Report),
    /// The lines around a search's row were read for its preview, or could not be (ADR 0114).
    Previewed(crate::grep::Previewed),
    /// The rows of `M-g d`'s list were built (ADR 0138, step 6b).
    DiagnosticsListed(oso_core::editor::DiagnosticRows),
    /// The rows of a list of a server's places were built (ADR 0138, step 8b).
    XrefsListed(u64, oso_core::editor::XrefRows),
    /// A rename's preview of this generation, or why not, and its edits back (ADR 0138, step 14).
    RenamePreviewed(u64, Result<String, &'static str>, servers::PlacedEdits),
    /// The record of trusted projects was read, or written and read back (ADR 0114).
    Trust,
    /// A control socket request, in dev builds.
    #[cfg(feature = "dev")]
    Control(dev::UiRequest),
    /// Something from a connection of the agent channel (ADR 0085).
    Agent(crate::channel::Request),
    /// A deadline of the agent channel's came: a file it opens is dropped once it passes.
    AgentDeadline,
    /// The agent channel started, or could not, off the UI thread.
    AgentStarted(std::io::Result<crate::channel::Channel>),
    /// Something from a connection of the sessions' socket (ADR 0165, step 2): a bridge's claim,
    /// or its end (ADR 0195).
    SessionSocket(crate::channel::Request),
    /// The sessions' socket started, or could not, off the UI thread.
    SessionSocketStarted(std::io::Result<crate::channel::Channel>),
    /// The sessions worker found something (ADR 0121).
    Sessions(crate::sessions::worker::Out),
    /// The image thread kept the clipboard's image for this session, or could not (ADR 0142).
    ImageKept(
        SessionKey,
        Box<Result<crate::sessions::images::Kept, String>>,
    ),
    /// A hosted session's start thread found something (ADR 0121).
    SessionStart(crate::sessions::start::Report),
    /// The list `session-adopt` completes over was made (ADR 0121).
    Adoptable(Box<crate::sessions::adopt::Found>),
    /// The look for a session that asks to move into a space ended, by its token (ADR 0151).
    MoveLooked(u64, Box<Result<crate::sessions::moving::Asker, String>>),
    /// The registry look of an agent's archive ended, by its token (ADR 0179).
    ArchiveLooked(u64, Box<crate::sessions::registry_look::Found>),
    /// The wait for a moving session's outside process took a step, by its token (ADR 0151).
    MoveWaited(u64, crate::sessions::moving::Step),
    /// What a look for a session's changes after its turn ended found (ADR 0121 step 3).
    SessionChanges(SessionKey, ChangesFound),
    /// A worktree job found something (ADR 0121 step 4).
    Worktree(Box<crate::sessions::worktree::jobs::Report>),
    /// The thread that reads migemo's dictionary read it, or could not (ADR 0116).
    Migemo(Box<migemo::DictionaryRead>),
    /// A review's threads, or the review menu's counts, reported (ADR 0122).
    Review(reviews::ReviewEvent),
    /// A git status buffer's thread reported (ADR 0127).
    Git(vcs::GitEvent),
    /// A graph buffer's thread reported (ADR 0127, step 4).
    Graph(vcs::GraphEvent),
    /// A repository's `gh` thread reported (ADR 0127, step 5a).
    Pr(vcs::PrEvent),
    /// A language server's thread reported (ADR 0138).
    Servers,
    /// A repository's thread for git's long runs reported (ADR 0127, step 1b).
    GitRun(vcs::RunEvent),
    /// A terminal's thread has a snapshot ready (ADR 0120).
    Terminal(oso_core::buffer::BufferId),
    /// What connecting a session to claude.ai sends was read (ADR 0181).
    RemoteLooked(sessions::RemoteLooked),
    /// A native session's stream read events, or its process ended (ADR 0165).
    NativeSession(SessionKey, crate::sessions::stream::Out),
    /// A stopped native session's earlier turns were read, once it was shown (ADR 0165, 5c).
    StoppedPast(SessionKey, Box<crate::sessions::native::past::Past>),
    /// A terminal's start thread found the shell and started it, or could not.
    TerminalStarted(Box<crate::terminal::hosted::Started>),
    /// A thread of a restart of terminals found something (ADR 0120, step 11).
    Carry(terminals::carry::CarryEvent),
    /// A thread of `oso-restart` asks (ADR 0133).
    Restart(crate::carry::Asked),
    /// The file this instance's binary came from has changed (ADR 0133, step 4).
    #[cfg_attr(not(unix), allow(dead_code, reason = "oso-restart runs on Unix only"))]
    BinaryChanged(crate::carry::notice::Found),
}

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
    /// The dictation under way, and text waiting for a composition to end (ADR 0175).
    dictations: dictation::Dictations,
    /// jejeje: whether `je` was found, and its thread (ADR 0191).
    jejeje: jejeje::Jejeje,
    /// enghi's thread (ADR 0191).
    enghi: enghi::Enghi,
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
    /// The renderer's themes, each a name and what it is, the default first: made once, as
    /// making them resolves every theme's colours.
    themes: Vec<(&'static str, &'static str)>,
    remembered_theme: shown_theme::ShownTheme,
    /// The threads that list directories for a prompt that reads a path (ADR 0087), and for
    /// the directory editor (ADR 0134).
    lister: crate::lister::Lister,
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
    /// The terminals, by their buffers, and what they share (ADR 0120).
    terminals: terminals::Host,
    /// The language servers running (ADR 0138).
    servers: servers::Servers,
    /// When a jump reading its string shows its labels (ADR 0116).
    jump_timer: jumps::JumpTimer,
    #[cfg(feature = "dev")]
    dev: Option<dev::DevState>,
    /// Key latency, startup and load times, for benchmarks (ADR 0025).
    #[cfg(feature = "dev")]
    timings: dev::Timings,
    /// Questions a control socket request opened, which keys from the window do not answer.
    #[cfg(feature = "dev")]
    remote_questions: Vec<oso_core::minibuffer::PromptId>,
    /// What a restart keeps, under `oso dev` or `oso-restart`: positions still to restore, the
    /// latest export, and what an import has brought so far.
    handover: handover::Handover,
    /// `oso-restart`: what it starts, and the restart under way (ADR 0133).
    restart: restart::Restart,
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
        let mut editor = starting_editor();
        let themes = configuration::theme_names();
        let configuration = configuration::Configuration::new(&themes);
        let remembered_theme = shown_theme::ShownTheme::first(configuration.default_theme());
        editor.set_themes(themes.clone(), 0);
        Self {
            view: None,
            editor,
            dispatcher,
            modifiers: Held::NONE,
            // Before the waker moves in.
            conversations: sessions::conversations(&waker),
            recent: recent_files::RecentFiles::start(theme_directory.clone()),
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
            dictations: dictation::Dictations::default(),
            jejeje: jejeje::Jejeje::default(),
            enghi: enghi::Enghi::default(),
            searcher: searches::Searcher::default(),
            migemo_reader: migemo::MigemoReader::default(),
            wrapper: wraps::Wrapper::default(),
            syntax: syntax::Syntax::default(),
            completer: completions::Completer::default(),
            theme_read: Some(theme_read),
            hosting: sessions::Hosting::new(theme_directory.clone()),
            watch: sessions::Watch::default(),
            theme_writer: theme_file::Writer::start(theme_directory),
            themes,
            remembered_theme,
            lister,
            dired: dired::Listings::default(),
            projects,
            walker,
            quiet_walk: walks::Quiet::default(),
            scanner,
            project_rows: project_lists::LastScan::default(),
            grep,
            previewer,
            trust_file: None,
            sessions,
            reviews: reviews::Reviews::default(),
            gits: vcs::GitStatuses::default(),
            log_gate,
            agent: agent::Agent::default(),
            starting: starts::Starting::new(),
            flash: flash::Flash::default(),
            terminals: terminals::Host::new(),
            servers: servers::Servers::default(),
            jump_timer: jumps::JumpTimer::default(),
            #[cfg(feature = "dev")]
            dev: None,
            #[cfg(feature = "dev")]
            timings: dev::Timings::new(started),
            #[cfg(feature = "dev")]
            remote_questions: Vec::new(),
            handover: handover::Handover::default(),
            restart: restart::Restart::default(),
        }
    }

    /// Draws in the theme remembered from before, if its read is done and nothing has been
    /// chosen since, and takes the configuration's default theme then as the one in force, for
    /// the file's to be compared with (ADR 0108). A name this build has no theme of leaves the
    /// default.
    fn take_remembered_theme(&mut self) {
        let Some(remembered) = self.theme_read.take().and_then(ThemeRead::take) else {
            return;
        };
        if self.editor.theme() != self.remembered_theme.index {
            return;
        }
        let name = &remembered.name;
        match self.themes.iter().position(|&(theme, _)| theme == name) {
            Some(index) => {
                self.editor.set_themes(self.themes.clone(), index);
                // A file of one line was written before the configuration set the theme.
                if let Some(default) = remembered.default {
                    self.configuration.set_default_theme(default);
                }
                let default = self.configuration.default_theme().to_owned();
                self.remembered_theme = shown_theme::ShownTheme { index, default };
            }
            None => log::warn!("no theme named {name}, as remembered; drawing the default"),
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
    // (ADR 0191).
    let hidden = (crate::commands::jejeje::HIDDEN.iter())
        .chain(&crate::commands::enghi::HIDDEN)
        .copied();
    editor.set_hidden_commands(hidden.collect());
    editor.set_home(home());
    if let Ok(directory) = std::env::current_dir() {
        editor.set_start_directory(directory);
    }
    editor
}
