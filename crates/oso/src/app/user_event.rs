//! What other threads send the event loop: one variant for each thread's report, which the
//! loop's handler (`events`) sends to the concern it belongs to.
//!
//! Must not depend on: how any event is handled; this only names them.

use oso_core::buffer::BufferId;

#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
use super::browser;
use super::{
    clipboard, conflicts, debug, dictation, diff_visits, enghi, flutter, images, jejeje, migemo,
    org, previews, reviews, runs, servers, sessions, shell_command, syntax, tables, terminals, vcs,
    xcode,
};
#[cfg(feature = "dev")]
use crate::dev;
use crate::emergency::CopiesEvent;
use crate::saver::SaveReport;
use crate::sessions::{state::ChangesFound, worker::SessionKey};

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
    /// What the startup check of the emergency copies has to say: why none could be written
    /// (ADR 0062), or that the last run crashed or hung (ADR 0279).
    EmergencyNotice(String),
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
    /// The completion history's thread read or wrote it (ADR 0295).
    CompletionHistory(super::completion_history::CompletionHistoryEvent),
    /// The input history's thread read or wrote it (ADR 0395).
    InputHistory(super::input_history::InputHistoryEvent),
    /// Whether something is at the place a prompt's answer of this number names (ADR 0395).
    InputPlace(u64, bool),
    /// An address written in a native session's reply was opened, or a path written there
    /// looked for (ADR 0198).
    TranscriptVisit(sessions::VisitDone),
    /// Whether anybody may be at the computer to hear the sound that is due (ADR 0358).
    SomebodyThere(bool),
    /// The sound ended, or did not play; `tried` as the person tried it (ADR 0358).
    SoundEnded { tried: bool, played: bool },
    /// The system's opener started on an address a person asked for, or did not
    /// (`opener::address`): what to say, and whether agents may read it.
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
    AddressOpened { said: String, withheld: bool },
    /// Dictation's learning log was read, or not, by how often it had been emptied (step 4).
    DictationLog(Option<String>, u64),
    /// A look for the file a diff's hunk changes ended (ADR 0334).
    DiffVisit(diff_visits::Done),
    /// A scan for a buffer's conflicts ended (ADR 0335).
    ConflictScan(conflicts::Done),
    /// The columns of a CSV buffer were measured (ADR 0384).
    TableMeasured(tables::Measured),
    /// The rows of a table's list, or why there are none (ADR 0384, step 7).
    TableListed(tables::Answer),
    /// jejeje's thread looked for `je` or carried out a command's request (ADR 0191).
    Jejeje(jejeje::Done),
    /// Flutter's threads did something (ADR 0343).
    Flutter(flutter::Done),
    /// What the debugger's threads did (ADR 0371).
    Debugger(debug::Done),
    /// The devices' thread did something (ADR 0357).
    #[cfg(target_os = "macos")]
    Device(super::device::Done),
    /// A preview's picture was saved, or not (ADR 0360).
    Preview(previews::Done),
    /// An Xcode project was looked for, or bound, or not (ADR 0346).
    Xcode(xcode::Done),
    /// A shell command's thread has output, a second gone, or its end (ADR 0261).
    Shell(shell_command::ShellEvent),
    /// A place that a run's output names was looked for (ADR 0361).
    RunPlace(runs::Looked),
    /// Where a run's output tells of a test that failed.
    RunLine(runs::LineFound),
    /// The rows of the list of a run's errors were found (ADR 0361).
    RunListed(runs::RunListed),
    /// What a project's files offer to run was read (ADR 0361).
    RunRows(runs::RowsRead),
    /// The command for the tests asked for was looked for (ADR 0361).
    RunTests(Box<runs::TestFound>),
    /// enghi's thread carried out a command's request (ADR 0191).
    Enghi(enghi::Done),
    /// The tangle's thread planned or wrote, or the Org files that tangle unasked were read
    /// (ADR 0228).
    Tangle(org::work::Done),
    /// The Org outline's thread read a large buffer's outline for a visibility command
    /// (ADR 0228, step 10).
    OrgOutline(Box<org::outline::Read>),
    /// The probe asked for the plan's usage answered (ADR 0208).
    UsageProbed(sessions::Probed),
    /// The local time zone's offset from UTC, in seconds east, was read and changed, or none
    /// could be (ADR 0193).
    UtcOffset(Option<i32>),
    /// The listing of this number found these installed monospaced families, for `set-font`'s
    /// prompt (ADR 0338).
    FontsListed(u64, Vec<String>),
    /// A whitespace scan ended (ADR 0113).
    Trim(oso_core::editor::TrimReport),
    /// A file's indentation was read from its text (ADR 0392).
    IndentRead(oso_core::editor::IndentRead),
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
    /// `W`'s look at a listed file ended: the file page's address, or why none opens
    /// (ADR 0206, "A listed file in a page: `W`").
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    FilePageChecked(super::dired::Checked),
    /// `E`'s thread judged or opened a listing's rows: what the echo area says, or the question
    /// to ask first (ADR 0319).
    OpenedExternally(Box<super::dired::OpenDone>),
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
    /// A list of search results' page came (ADR 0368).
    ResultsFound(Box<crate::grep::ResultsFound>),
    /// A step of the apply of that number, of a list's changes, came (ADR 0368).
    Applying(u64, Box<super::results::ApplyStep>),
    /// A search of conversations found rows, or ended, or the preview's text came (ADR 0145).
    Conversations(crate::sessions::history::Report),
    /// The lines around a search's row were read for its preview, or could not be (ADR 0114).
    Previewed(crate::grep::Previewed),
    /// The rows of `M-g d`'s list were built (ADR 0138, step 6b).
    DiagnosticsListed(oso_core::editor::DiagnosticRows),
    /// The rows of a list of a server's places were built (ADR 0138, step 8b).
    XrefsListed(u64, oso_core::editor::XrefRows),
    /// What each place `M-.` was answered with is, by the look's number (ADR 0365).
    Looked(u64, Option<Vec<servers::Found>>),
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
    /// A picture of the window the agent channel took has ended, with its row for `*Agent*`
    /// (ADR 0259).
    AgentPicture(String),
    /// An outline for an agent ended (ADR 0350), with how, for `*Agent*`: never its path.
    AgentOutline(&'static str),
    /// Something from a connection of the sessions' socket (ADR 0165, step 2): a bridge's claim,
    /// or its end (ADR 0195).
    SessionSocket(crate::channel::Request),
    /// The sessions' socket started, or could not, off the UI thread.
    SessionSocketStarted(std::io::Result<crate::channel::Channel>),
    /// The socket of the workers' hooks started, or could not (ADR 0352).
    RanSocketStarted(std::io::Result<crate::channel::Channel>),
    /// What was kept of these workers' reports was read (ADR 0352).
    ReportsRead(
        Vec<(
            crate::sessions::identity::SessionId,
            Option<crate::sessions::reports::Filed>,
        )>,
    ),
    /// The sessions worker found something (ADR 0121).
    Sessions(crate::sessions::worker::Out),
    /// The image thread kept the clipboard's image for this session, or could not (ADR 0142).
    ImageKept(
        SessionKey,
        Box<Result<crate::sessions::images::Kept, String>>,
    ),
    /// The image thread kept these pictures of this native session's transcript, by name, now
    /// or before (ADR 0231, step 8), and could not keep those after them.
    PicturesKept(SessionKey, Vec<String>, Vec<String>),
    /// The sent files' reader found what this native session's `SendUserFile` call, by its id,
    /// sent (ADR 0318).
    SentFiles(
        SessionKey,
        String,
        Box<crate::sessions::driver::event::images::Images>,
    ),
    /// The viewer has answers to take (ADR 0231).
    #[cfg_attr(
        not(any(unix, windows)),
        expect(dead_code, reason = "no view helper starts here")
    )]
    Viewed,
    /// A picture's request never reached the view helper (ADR 0231).
    #[cfg_attr(
        not(any(unix, windows)),
        expect(dead_code, reason = "no view helper starts here")
    )]
    NotViewed(u64, images::NotAsked),
    /// The picture image-mode's `n` or `p` visits was found, or why none (ADR 0231).
    PictureFound(Box<images::PictureFound>),
    /// What opening a PDF in the system's viewer came to, as the echo area says it (ADR 0249).
    #[cfg_attr(
        target_os = "macos",
        expect(dead_code, reason = "no PDF opens elsewhere here")
    )]
    PdfOpened(String),
    /// A hosted session's start thread found something (ADR 0121).
    SessionStart(crate::sessions::start::Report),
    /// The list `session-adopt` completes over was made (ADR 0121).
    Adoptable(Box<crate::sessions::adopt::Found>),
    /// The names Claude Code gave the sessions the float `claude` opens offers were read
    /// (ADR 0333).
    SessionTitles(Box<crate::sessions::titles::Found>),
    /// The look for a session that asks to move into a space ended, by its token (ADR 0151).
    MoveLooked(u64, Box<Result<crate::sessions::moving::Asker, String>>),
    /// The registry look of an agent's archive ended, by its token (ADR 0179).
    ArchiveLooked(u64, Box<crate::sessions::registry_look::Found>),
    /// The registry look of an agent's space close ended, by its token, one entry a session
    /// looked at, in order (ADR 0219).
    SpaceCloseLooked(u64, Vec<crate::sessions::registry_look::Found>),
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
    /// An annotation's thread reported (ADR 0209).
    Blame(vcs::BlameEvent),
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
    /// A native session carried running over `oso-restart` was taken over, its stream here with the
    /// requests that were open, or why not (ADR 0281).
    NativeAdopted(SessionKey, Box<crate::sessions::stream::Adopted>),
    /// A native session's earlier turns were read by a second opencode, or why not: the reading's number
    /// (ADR 0341, step 7.4).
    #[cfg(unix)]
    EarlierRead(
        SessionKey,
        u64,
        Box<crate::sessions::start::opencode::earlier::Answer>,
    ),
    /// The hosts of the native sessions stopped were looked for, and those found attached
    /// (ADR 0312, step 4b); after a restart, if it says so (step 5).
    #[cfg(unix)]
    HostsFound(
        Box<crate::sessions::stream::host::found::Hosts>,
        Vec<crate::app::sessions::NameAsked>,
        bool,
    ),
    /// The opencodes that a look for hosts told to end, once they have gone or were waited for long enough
    /// (ADR 0341, step 7.4).
    #[cfg(unix)]
    HostsEnded(Vec<crate::sessions::stream::host::found::Unfinished>),
    /// The host the person's `a` asked for, by its ID, attached or not (ADR 0312, step 7a).
    #[cfg(unix)]
    HostAttached(
        u32,
        Box<crate::sessions::stream::host::found::Hosts>,
        Vec<crate::app::sessions::NameAsked>,
    ),
    /// The hosts answered a `session-resume`, or did not in time (ADR 0341).
    #[cfg(unix)]
    HostAsked(
        Box<crate::app::sessions::HostAsked>,
        Vec<crate::app::sessions::NameAsked>,
    ),
    /// `session-hosts`' look, by its token, ended (ADR 0312, step 6b).
    #[cfg(unix)]
    HostsListed(u64, Box<sessions::HostsListed>),
    /// A stopped native session's earlier turns were read, once it was shown (ADR 0165, 5c).
    StoppedPast(SessionKey, Box<crate::sessions::native::past::Past>),
    /// A terminal's copy is built, for copy mode (ADR 0203).
    TerminalCopy(Box<terminals::copy::Built>),
    /// The look for a `file:` link's file ended (ADR 0120, "OSC 52 writes and links").
    TerminalLink(terminals::links::Looked),
    /// A program in a terminal asks oso to open files (ADR 0394).
    Edit(terminals::edit::Asks),
    /// The socket for that started, or did not.
    EditSocketStarted(std::io::Result<crate::channel::Channel>),
    /// A terminal's start thread found the shell and started it, or could not.
    TerminalStarted(Box<crate::terminal::hosted::Started>),
    /// A thread of a restart of terminals found something (ADR 0120, step 11).
    Carry(terminals::carry::CarryEvent),
    /// A thread of `oso-restart` asks (ADR 0133).
    Restart(crate::carry::Asked),
    /// The file this instance's binary came from has changed (ADR 0133, step 4).
    #[cfg_attr(not(unix), allow(dead_code, reason = "oso-restart runs on Unix only"))]
    BinaryChanged(crate::carry::notice::Found),
    /// The look an agent's restart asked for ended, by its token (ADR 0230).
    RestartLooked(u64, Box<super::restart::Looked>),
    /// The browser's updater, loading or CEF told something (ADR 0206).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    Browser(browser::Told),
}
