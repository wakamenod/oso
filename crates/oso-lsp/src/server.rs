//! A language server's life (ADR 0138, step 3): [`Server::start`] gives it a session thread,
//! which checks the gate, spawns the program in a process group of its own, and runs
//! `initialize` to `exit`, starting it again after a crash and stopping for the session after
//! three. The UI thread only asks, through [`Server`]'s methods, and takes what the session
//! thread reported ([`Server::take_report`]); it never reads, writes, parses or waits on a
//! server.
//!
//! Must not depend on: the tip crate, the configuration or the editor; the caller says what
//! to start ([`Start`]), whether it may ([`Gate`]), and how to wake the UI.
//!
//! Step 6 reads its diagnostics reports: the session thread drops those for a file outside the
//! project or whose name may hold secrets, keeps each document's last within the bounds, and
//! hands the UI a set for each open document, placed against the text the report names and
//! mapped forward, and each other file's report as it is kept, shared ([`Diagnosed`], 6b).
//!
//! Step 8 asks it about documents ([`Server::ask`]) and hands back its answers ([`Answer`]);
//! step 13's code actions among them ([`CodeActions`]).

mod actions;
mod asks;
mod diagnosed;
mod documents;
mod edits;
mod outbox;
mod pipes;
mod policy;
mod session;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use oso_core::buffer::Mode;
use oso_core::diagnostic::Diagnostics;
use oso_core::rope::Rope;
use oso_core::syntax::Splice;
use oso_platform::process::{Child, Executable, Signal};
use serde_json::Value;

pub use actions::{ActionResolved, ApplyEdit, CodeAction, CodeActions};
pub use asks::{
    Answer, Answered, Ask, AskContext, AskFailure, AskKind, Class, Completion, Completions,
    Location, Prepared, Resolved, Target,
};
pub use edits::{OpenEdit, ServerEdit, UnsentEdit};

use crate::framing::{Frame, FrameError};
use crate::position::Encoding;
use crate::protocol::{ClassText, Published, Severity};
use outbox::Outbox;
use session::Session;

/// A file changed on disk, for [`Server::files_changed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: PathBuf,
    pub kind: FileChangeKind,
}

/// What became of a file on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileChangeKind {
    Created,
    Changed,
    Deleted,
}

/// What reaches a session thread: the UI's asks, and its run's pipe threads' news, which
/// name the run so that an earlier run's are told apart.
enum Event {
    Restart(Box<(Start, Gate)>),
    ShutDown,
    Quit,
    Open(Box<Document>),
    Change(Box<Change>),
    Close(u64),
    Save(u64),
    FilesChanged(Vec<FileChange>),
    Ask(Ask),
    /// An ask about a class of a library, by its number, and its text (ADR 0356).
    AskClass(Box<(Ask, u64, Rope)>),
    /// A rename, with its new name (step 14).
    Rename(Ask, Box<str>),
    /// Stop waiting for the ask of this kind about this document (step 14).
    Cancel(u64, AskKind),
    /// Import the project again, as [`Start::imports_by`] says (ADR 0356).
    ImportAgain,
    /// The UI's answer to the server's `workspace/applyEdit` of this token (13b).
    AnswerApplyEdit(u64, Result<(), String>),
    Frame(u64, Frame),
    ReadEnd(u64, Option<FrameError>),
    WriteFailed(u64, io::ErrorKind),
}

/// What to start, and what to tell it.
#[derive(Debug, Clone)]
pub struct Start {
    /// The entry's name, which names the server in `*LSP*` and the echo area.
    pub name: String,
    /// A number of its own among the servers, for its threads' names (`oso-lsp-1`).
    pub number: usize,
    /// The project's root: where it runs, its only workspace folder, and what is left out of
    /// its `PATH`.
    pub root: PathBuf,
    /// The names of variables it takes from oso's environment, beyond the process module's
    /// allowlist.
    pub inherit: Vec<String>,
    /// The section of the settings its `workspace/configuration` asks for (`rust-analyzer`).
    pub section: Option<String>,
    /// Its settings, sent as `initializationOptions` and in answer to
    /// `workspace/configuration`.
    pub options: Option<Value>,
    /// The first of these wraps them as `{"settings": {<section>: …}}`, as jdtls reads them
    /// (ADR 0356).
    pub settings_by_section: bool,
    /// The URI of the file whose visit starts it, named beside those wrapped settings
    /// (`triggerFiles`): in a project with no build file jdtls takes the folder of the sources from
    /// that file's package.
    pub trigger_file: Option<String>,
    /// How it names the classes of libraries and gives their text: a definition in one is then
    /// answered with it ([`Answered::Class`]). jdtls is told so in those wrapped settings (ADR 0356).
    pub shows_classes: Option<ClassText>,
    /// It is told that oso takes snippets, and the stops of those it sends are kept (ADR 0379).
    pub snippets: bool,
    /// It is told the root alone, with no list of folders: terraform-ls warns the person of the list at each start, as
    /// oso does not say that it follows folders (ADR 0387).
    pub root_alone: bool,
    /// It finds no program by its name ([`oso_platform::process::spawn_finding_no_programs`]), which Windows cannot give.
    pub finds_no_programs: bool,
    /// How it imports the project's build when asked ([`Server::import_again`]).
    pub imports_by: Option<Import>,
    /// The language that only some of the servers it may be read.
    pub needs: Option<Needs>,
    /// The codes of diagnostics left out of its reports of files in a mode (ADR 0372).
    pub leaves_out: Vec<(Mode, Vec<String>)>,
}

/// A language whose documents go only to the server of this name, from a version on (ADR 0367): the
/// program a [`Gate`] finds may be another server, or an older one. Any other gets none of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Needs {
    /// The language, as [`Document::language_id`] names it.
    pub language: &'static str,
    /// The name the server gives itself.
    pub server: &'static str,
    /// The first major and minor version that reads it.
    pub from: (u32, u32),
    /// What the person is told where the server is another, once a run.
    pub says: &'static str,
    /// It formats the language: TypeScript's answers a component with no edits, however it is
    /// written, which would read as "already formatted".
    pub formats: bool,
}

/// How a server imports its project's build when oso asks. oso holds each as a constant and takes
/// none from a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Import {
    /// By its command of this name, with no arguments, if it declared it: jdtls (ADR 0356).
    Command(&'static str),
    /// By kotlin-lsp's own request (ADR 0359). At all other times its import is off, which it
    /// would else do at each start and after each change of a build file.
    Reload,
}

/// Marks that a project's build is imported by itself, which happens once. It runs on the session
/// thread, just before the server is asked; `Err` says why it cannot be marked, for a person, and
/// then nothing is imported.
pub struct FirstImport(pub Box<dyn FnOnce() -> Result<(), String> + Send>);

impl std::fmt::Debug for FirstImport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FirstImport")
    }
}

/// Whether the server may start now, and the program to start, run on its session thread
/// before each start: `Err` says why not. The tip crate checks the project's
/// trust and root here, and finds the program, which can differ from one start to the next.
pub type Gate = Box<dyn Fn() -> Result<Found, Refused> + Send>;

/// Why a [`Gate`] starts nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The reason, for a person: it is said, and written to `*LSP*`.
    Because(String),
    /// Nothing is said here: what there is to say, the gate's owner says (ADR 0390).
    Quietly,
}

impl From<String> for Refused {
    fn from(why: String) -> Self {
        Self::Because(why)
    }
}

impl From<&str> for Refused {
    fn from(why: &str) -> Self {
        Self::Because(why.to_owned())
    }
}

/// The program a [`Gate`] found, with its arguments, and lines for `*LSP*` on what it passed
/// over, such as a program inside the project that did not pass its checks.
#[derive(Debug)]
pub struct Found {
    pub executable: Executable,
    pub args: Vec<OsString>,
    /// The locked file of what this run alone may use, such as the directory of its data (ADR
    /// 0356). It stays open here until the run's process has ended, and on Unix the server gets
    /// it too, as its descriptor 3: one that outlives oso keeps the lock.
    pub lock: Option<File>,
    /// Variables this run gets with these values, over those of [`Start::inherit`], such as the
    /// environment whose packages it reads (ADR 0347). Their values are not logged.
    pub set: Vec<(String, OsString)>,
    pub notes: Vec<String>,
    /// The settings of this run, in place of [`Start::options`] when given: those the gate
    /// completed with what it found, such as the paths of the programs the server runs itself
    /// (ADR 0192).
    pub options: Option<Value>,
    /// Lines for `*LSP*` that also reach the person, as a server's message does but never held
    /// back by its interval, such as that a program the server runs itself is not installed.
    pub said: Vec<String>,
    /// The project was never imported: a server that imports by [`Import::Reload`] does so once it
    /// is ready.
    pub first_import: Option<FirstImport>,
    /// Why this run cannot read the language of [`Start::needs`] whatever its server is, for a
    /// person, such as that a program it runs for it is not installed.
    pub lacks: Option<String>,
}

/// Wakes the UI thread, which then calls [`Server::take_report`].
pub type Wake = Box<dyn Fn() + Send>;

/// A document to open with the server (ADR 0138, Document sync).
#[derive(Debug, Clone)]
pub struct Document {
    /// The caller's id for it, which the other asks and the report name.
    pub id: u64,
    /// Its `file:` URI.
    pub uri: String,
    /// Its language, as the protocol names it (`rust`).
    pub language_id: String,
    /// The mode the person sees it in, by which codes are left out of its reports.
    pub mode: Mode,
    pub text: Rope,
    /// The caller's revision of `text`, which a set of diagnostics mapped to it names.
    pub revision: u64,
}

/// A batch of edits to an open document: the text as last given, the text now, and the
/// splices from one to the other, if the caller has them; without them the whole text goes.
#[derive(Debug, Clone)]
pub struct Change {
    pub id: u64,
    pub before: Rope,
    pub after: Rope,
    pub splices: Option<Vec<Splice>>,
    /// The caller's revision of `after`, which a set of diagnostics mapped to it names.
    pub revision: u64,
}

/// A document's diagnostics, as a report gave them (step 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Diagnosed {
    /// Those of open document `id`, mapped to the text of the caller's revision `revision`:
    /// the caller maps them through its edits since, and swaps them in.
    Open {
        id: u64,
        revision: u64,
        diagnostics: Diagnostics,
    },
    /// Those of the file at `path`, which no document open with the server holds, as the server
    /// reported them, its positions counted in `encoding` (step 6b). The report is the one the
    /// session keeps, shared; one with no diagnostics forgets the file's, as does one the
    /// session's bounds let go.
    File {
        path: PathBuf,
        report: Arc<Published>,
        encoding: Encoding,
    },
    /// The run ended: every file's diagnostics from it go, as the next run reports again.
    Forgotten,
}

/// Why a document is kept from the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    /// It holds a carriage return that ends no line, which oso and the server would count
    /// differently.
    LoneCarriageReturn,
    /// It is larger than `limits::DOCUMENT_BYTES_MAX`.
    TooLarge,
    /// This run's server does not read its language ([`Start::needs`]).
    Language,
}

/// Where a server is in its life, for the modeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Being started, until `initialize` is answered.
    Starting,
    /// Running, with no work reported.
    Ready,
    /// Running, reporting work, done to this percentage if it says.
    Working(Option<u8>),
    /// Waiting to start again after a crash.
    Waiting,
    /// Stopped for the session after three crashes. `lsp-restart` tries again
    /// ([`Server::restart`]).
    Stopped,
    /// Never started: the gate said no, as for a program not installed, or the spawn failed.
    /// The report said why once; [`Server::restart`] tries again (`lsp-start` and
    /// `lsp-restart`).
    NotStarted,
    /// Shut down: the session thread has ended.
    Ended,
}

/// A message for the person, for the echo area and `*Messages*`, without the server's name,
/// which the caller puts first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub severity: Severity,
    pub text: String,
}

/// What the session thread reported since the last [`Server::take_report`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub state: State,
    /// Lines for `*LSP*`, oldest first: method names, ids, sizes, timings and the standard
    /// error, never a document's text.
    pub log: Vec<String>,
    /// Messages for the person.
    pub shown: Vec<Shown>,
    /// Documents kept from the server since the last report, and why, or opened with it again
    /// (`None`), in order.
    pub documents: Vec<(u64, Option<Closed>)>,
    /// Diagnostics reported since the last report, the latest of each document.
    pub diagnostics: Vec<Diagnosed>,
    /// Answers to [`Server::ask`], the latest of each document and kind (step 8).
    pub answers: Vec<Answer>,
    /// What the server said of its completions in its run's `initialize`, until the UI took
    /// it: nothing of it for a server that does not complete (step 9b).
    pub completing: Option<crate::protocol::Completing>,
    /// The server's `workspace/applyEdit`s while one of its commands waited, which wait for
    /// [`Server::answer_apply_edit`] (step 13b).
    pub apply_edits: Vec<ApplyEdit>,
    /// The server said that a build file changed, and offers to import the project again (ADR
    /// 0356), or oso saw one change for a server that says nothing (ADR 0359): once a run, and once
    /// more after each [`Server::import_again`].
    pub build_changed: bool,
    /// The server said that its inlay hints are old (ADR 0369), once or more: those shown are to
    /// be asked for again.
    pub hints_changed: bool,
}

/// How long a session waits, for an answer, a stop and a start after a crash: `limits.rs`'s
/// waits, by [`Default`]. Tests pass shorter ones, so that what they check of each wait takes
/// less time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waits {
    /// A definition, references, a code action, a resolve of one, a command and a prepare
    /// of a rename: `limits::DEFINITION_WAIT`.
    pub definition: Duration,
    /// A completion, a resolve of one and a description: `limits::COMPLETION_WAIT`.
    pub completion: Duration,
    /// A rename: `limits::RENAME_WAIT`.
    pub rename: Duration,
    /// Formatting: `limits::FORMAT_WAIT`.
    pub format: Duration,
    /// `shutdown`'s answer: `limits::SHUTDOWN_WAIT`.
    pub shutdown: Duration,
    /// The end after `exit`, and then after `SIGTERM`: `limits::EXIT_WAIT`.
    pub exit: Duration,
    /// Before each start after a crash: `limits::RESTART_DELAYS`.
    pub restart_delays: [Duration; 3],
}

impl Default for Waits {
    fn default() -> Self {
        use crate::limits::{
            COMPLETION_WAIT, DEFINITION_WAIT, EXIT_WAIT, FORMAT_WAIT, RENAME_WAIT, RESTART_DELAYS,
            SHUTDOWN_WAIT,
        };
        Self {
            definition: DEFINITION_WAIT,
            completion: COMPLETION_WAIT,
            rename: RENAME_WAIT,
            format: FORMAT_WAIT,
            shutdown: SHUTDOWN_WAIT,
            exit: EXIT_WAIT,
            restart_delays: RESTART_DELAYS,
        }
    }
}

impl Waits {
    /// How long an answer of `kind` is waited for (ADR 0138's table).
    pub(crate) fn ask(&self, kind: AskKind) -> Duration {
        match kind {
            AskKind::Definition
            | AskKind::References
            | AskKind::Implementation
            | AskKind::CodeAction
            | AskKind::ResolveAction
            | AskKind::ExecuteCommand
            | AskKind::PrepareRename
            | AskKind::Hints => self.definition,
            AskKind::Completion | AskKind::Resolve | AskKind::Hover => self.completion,
            AskKind::Rename => self.rename,
            AskKind::Format => self.format,
        }
    }
}

/// `wait` for a line of `*LSP*`: in seconds when it is whole ones, as all of [`Waits`]'s
/// defaults are, else in milliseconds.
pub(crate) fn shown_wait(wait: Duration) -> String {
    if wait.subsec_nanos() == 0 {
        format!("{} s", wait.as_secs())
    } else {
        format!("{} ms", wait.as_millis())
    }
}

/// A server's session thread, and what the UI shares with it.
#[derive(Debug)]
pub struct Server {
    events: Sender<Event>,
    outbox: Arc<Outbox>,
    /// The running process, shared so that a quit can end it at once.
    child: Arc<Mutex<Option<Child>>>,
}

impl Server {
    /// Starts the session thread, which starts the server and waits on it as `waits` says,
    /// [`Waits::default`] but in tests. Never waits on the server.
    ///
    /// # Errors
    ///
    /// When the thread cannot be started.
    pub fn start(start: Start, gate: Gate, wake: Wake, waits: Waits) -> io::Result<Server> {
        let (events, receiver) = mpsc::channel();
        let outbox = Arc::new(Outbox::default());
        let child = Arc::new(Mutex::new(None));
        let name = format!("oso-lsp-{}", start.number);
        let session = Session::new(
            start,
            gate,
            outbox::Reporter::new(Arc::clone(&outbox), wake),
            receiver,
            events.clone(),
            Arc::clone(&child),
            waits,
        );
        thread::Builder::new()
            .name(name)
            .spawn(move || session.run())?;
        Ok(Server {
            events,
            outbox,
            child,
        })
    }

    /// What was reported since the last call, `None` if nothing.
    pub fn take_report(&self) -> Option<Report> {
        self.outbox.take()
    }

    /// Opens `document` with the server, now or once it is ready, and with each run after.
    /// One that holds a lone carriage return, or is too large, is kept from it, and the report
    /// says so.
    pub fn open(&self, document: Document) {
        let _ = self.events.send(Event::Open(Box::new(document)));
    }

    /// Sends a batch of edits to an open document, worked out on the session thread.
    pub fn change(&self, change: Change) {
        let _ = self.events.send(Event::Change(Box::new(change)));
    }

    /// Closes document `id`.
    pub fn close(&self, id: u64) {
        let _ = self.events.send(Event::Close(id));
    }

    /// Tells the server the person saved document `id`, or opens it again if it was kept from
    /// the server for a reason that no longer holds.
    pub fn save(&self, id: u64) {
        let _ = self.events.send(Event::Save(id));
    }

    /// Tells the server of files changed on disk (ADR 0346), at once or as it is ready: those
    /// inside its root whose name may not hold secrets. With none running nothing is kept.
    pub fn files_changed(&self, changes: Vec<FileChange>) {
        let _ = self.events.send(Event::FilesChanged(changes));
    }

    /// Asks the server about an open document: answered in a later report, at once if the
    /// server does not run, or the document's text there is not the one `ask` names.
    pub fn ask(&self, ask: Ask) {
        let _ = self.events.send(Event::Ask(ask));
    }

    /// Asks about the class `class` of a library, whose text is `text`, as [`Server::ask`] asks
    /// about a document (ADR 0356): a definition, references, implementations or a description.
    /// `ask`'s document and revision only come back with the answer.
    pub fn ask_class(&self, ask: Ask, class: u64, text: Rope) {
        let _ = self
            .events
            .send(Event::AskClass(Box::new((ask, class, text))));
    }

    /// Asks the server to rename what is at `ask`'s place to `name` (step 14), as
    /// [`Server::ask`] asks: `ask`'s kind is [`AskKind::Rename`], and its context none. A
    /// rename sent through [`Server::ask`] fails, having no name.
    pub fn rename(&self, ask: Ask, name: Box<str>) {
        let _ = self.events.send(Event::Rename(ask, name));
    }

    /// Stops waiting for the ask of `kind` about document `document`, if one waits, and tells
    /// the server with `$/cancelRequest` (step 14): the ask gets no answer.
    pub fn cancel(&self, document: u64, kind: AskKind) {
        let _ = self.events.send(Event::Cancel(document, kind));
    }

    /// Asks the server to import the project's build again, as [`Start::imports_by`] says (ADR
    /// 0356). A failure is a message for the person, and an edit it asks for is refused.
    pub fn import_again(&self) {
        let _ = self.events.send(Event::ImportAgain);
    }

    /// Answers the server's `workspace/applyEdit` of `token` (step 13b): `applied: true`, or
    /// `applied: false` with why. One the server no longer waits for is let go.
    pub fn answer_apply_edit(&self, token: u64, outcome: Result<(), String>) {
        let _ = self.events.send(Event::AnswerApplyEdit(token, outcome));
    }

    /// Stops the server as [`Server::shut_down`] does, if it runs, forgets its crashes, and
    /// starts it again with `start` and `gate`: `lsp-restart`.
    pub fn restart(&self, start: Start, gate: Gate) {
        let _ = self.events.send(Event::Restart(Box::new((start, gate))));
    }

    /// Stops the server: `shutdown`, `exit`, then `SIGTERM` and `SIGKILL` to its group, each
    /// after a wait, on the session thread, which then ends: `lsp-shutdown`, or an untrust.
    pub fn shut_down(&self) {
        let _ = self.events.send(Event::ShutDown);
    }

    /// Ends the server as oso quits: `SIGTERM` to its group now, and its standard input
    /// closed, with no wait.
    pub fn quit(&self) {
        if let Some(child) = self
            .child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            let _ = child.signal_group(Signal::Terminate);
        }
        let _ = self.events.send(Event::Quit);
    }
}

impl Drop for Server {
    /// A server no one holds is stopped as [`Server::shut_down`] stops it, on its thread.
    fn drop(&mut self) {
        let _ = self.events.send(Event::ShutDown);
    }
}
