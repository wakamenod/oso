//! The editor state that commands operate on.
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.
//!
//! The host owns one [`Editor`] and lends it to each command through
//! [`Ctx`](crate::command::Ctx). It holds the buffers and the windows that show them, each
//! window with its own selection set (ADR 0007), and the tree the tiled ones are laid out by
//! (ADR 0112, `windows`). New state is added here, so commands keep their signature as it grows.
//!
//! Text changes here ([`Editor::apply_edits`], ADR 0053), because a buffer does not know its
//! windows. An edit is made on clones, every window's cursors are worked out against the result,
//! and only then does anything change, in moves that cannot panic. An undo group spans a
//! command: the dispatcher opens one before it runs a command and closes it after, also when the
//! command panics.
//!
//! Saving and the exit guard are in [`save`]: a command starts a save here, and the
//! host, which owns threads and files, takes the job and reports back. What the
//! modeline and the echo area say is in [`status`], and messages in [`messages`]. The
//! buffers that show emergency copies are in [`copies`], prompts in [`prompts`], kills and
//! yanks in [`kill`], isearch in [`isearch`], jumps in [`jump`], migemo's setting, dictionary
//! and cache in [`migemo`], and files read again after they changed on disk in [`reload`].
//!
//! Internal buffers (ADR 0063) are in the editor but not in [`Editor::buffers`], so
//! whatever goes through a user's work leaves them out without having to know them.

use crate::buffer::{Buffer, BufferId, ContentId};
#[cfg(test)]
use crate::buffer::{EditError, Replacement};
use crate::display_map::Preedit;
use crate::frame::{FrameLayout, Splits};
use crate::minibuffer::{Histories, Outcome, Prompt, PromptLayout};
use crate::project::Project;
#[cfg(test)]
use crate::selection::SelectionSet;
use crate::window::{Window, WindowId};
use follow::Selected;
use std::sync::{Arc, atomic::AtomicU64};
use undo_group::UndoScope;

mod agent;
mod aids;
mod apply;
mod auto_pair;
mod behind;
mod block_band;
mod breakpoints;
mod browser;
mod buffer_float;
mod built;
mod click;
mod code_block;
mod completion;
mod copies;
mod crossing;
mod cursors;
mod date_prompt;
mod definitions;
mod devices;
mod diagnostics;
mod dictation;
mod directories;
mod echo_row;
mod enghi;
mod excerpt;
mod file_preview;
mod files;
mod flutter;
mod folds;
mod follow;
mod git;
mod global_marks;
mod gutter;
mod hidden;
mod hints;
mod images;
mod indent;
mod internal_places;
mod isearch;
mod jejeje;
mod jump;
mod key_time;
mod kill;
mod listings;
mod macros;
mod marked;
mod marks;
mod messages;
mod messages_done;
mod messages_kept;
mod migemo;
mod order;
mod org_conceal;
mod org_indent;
mod org_modern;
mod org_visibility;
mod pairs;
mod past_prompts;
mod peek;
mod preedit;
mod previews;
mod project_list;
mod project_search;
mod projects;
mod prompts;
mod recent_files;
mod registers;
mod reload;
mod replace;
mod results;
mod reviews;
mod runs;
mod save;
mod screen;
mod search_card;
mod servers;
mod sessions;
mod shell_command;
mod shown;
mod sources;
mod sql;
mod starts;
mod status;
mod switch;
mod tab;
mod tangle;
mod terminals;
mod text_size;
mod themes;
mod trim;
mod undo_group;
mod view;
mod visits;
mod walk;
mod walks;
mod windows;
mod wraps;
mod write;
mod yank_pop;

pub use crate::search::{SearchJob, SearchReport, compile_regex};
pub use agent::AgentChannel;
pub use aids::{ViewSample, VisualAids};
pub use browser::{BrowserRequest, PageEdit, PageListAct, PageScroll, PageZoom};
pub use buffer_float::FloatRefused;
pub use built::BuiltFile;
pub use code_block::CodeBlockError;
pub use completion::CompletionStyle;
pub use copies::RecoveryAction;
pub use crossing::Crossing;
pub use cursors::{CursorError, Toward};
pub use devices::{DEVICE_STILL, DeviceRequest};
pub use diagnostics::DiagnosticCells;
pub use dictation::{
    DictationContext, DictationMark, DictationPlaced, DictationRequest, DictationSpan,
    DictationTarget,
};
pub use enghi::{EnghiRequest, TaskListAct};
pub use file_preview::{Excerpt, FilePreviewRead, FilePreviewRequest, PreviewAt};
pub use files::Looked;
pub use flutter::{FlutterRequest, FlutterState};
pub use git::*;
pub use global_marks::GlobalMarks;
pub use gutter::Gutter;
pub use hints::{HintSettings, HintView};
pub use images::*;
pub use indent::{CommentAct, CommentError, IndentError, Shift, TableError};
pub use isearch::{Isearch, MatchCells};
pub use jejeje::JejejeRequest;
pub use jump::{Chose, JumpActionError, JumpCells, LabelCells};
pub use kill::{ClipboardWrite, YankError};
pub use listings::{
    EditedName, Listing, ListingOrder, ListingRequest, ListingShown, NameField, RowKind, RowMark,
    RowState,
};
pub use macros::{MAX_MACRO_EVENTS, MAX_MACRO_TEXT, MacroError, MacroEvent};
pub(crate) use messages::MESSAGES;
pub use messages::row_text;
pub use messages_kept::KeptEcho;
pub use migemo::PageFind;
pub use org_visibility::{
    ORG_OUTLINE_LIMIT, OrgCall, OrgCommand, OrgDone, OrgEdit, OrgOutlineRequest, OrgPrefix,
};
pub use pairs::NoPair;
pub use peek::Peek;
pub use registers::RegisterError;
pub use runs::{
    NamedTest, RunFailure, RunOpen, RunPlace, RunRequest, RunSeverity, RunState, RunText, RunTrace,
    RunUnsaved, RunView, RunWords, TestsAsked,
};
pub use shell_command::{MAX_ASYNC_OUTPUT, PlacesLost, ShellCommandRequest, ShellPlaces};
pub use tangle::TangleRequest;
// A project's search and a search of conversations (ADR 0114, ADR 0145).
pub use previews::{NamedPreview, PreviewRequest};
pub use project_list::ProjectScanRequest;
pub use project_search::*;
pub use projects::{ProjectRequest, TrustRefused};
pub use prompts::Quit;
pub use recent_files::{AskedVisit, FirstVisit, MAX_RECENT_FILES, MAX_RECENT_PATH, RecentChanges};
pub use reload::{Leftover, ReloadOutcome};
pub use replace::{Replace, ReplaceAnswer, ReplaceError};
pub use results::{
    GiveBack, LineHash, LineHasher, ListedFile, ListedMessage, ListedPlaces, ListedText,
    MAX_RESULT_LINE, MAX_RESULTS_TEXT, Neighbours, PlacedFile, PlacesKind, PlacesOfFile,
    ResultLine, ResultOutcome, ResultSource, ResultVisit, ResultsApplied, ResultsApply,
    ResultsChanged, ResultsFile, ResultsHeading, ResultsPage, ResultsRequest, ResultsSearch,
    ResultsTakeBack, ResultsTarget, UnsavedText, WithheldFile,
};
pub use reviews::*;
pub use save::*;
pub use servers::*;
pub use sessions::*;
pub use status::{ServerFace, StateSplit, Status};
pub use switch::{KillRefused, Preview};
pub use terminals::{CopyAt, FloatAsk, TerminalRequest};
pub use text_size::{TEXT_SIZE, TEXT_SIZES};
pub use themes::NoSuchTheme;
#[cfg(test)]
use trim::TRIM_ON_THE_UI_THREAD;
pub use trim::{TrimId, TrimJob, TrimOutcome, TrimReport};
pub use walks::{NotInProject, WalkEnd, WalkRequest};
pub use windows::{
    AreaLayout, AreaPage, AreaShare, BrowserArea, CannotResize, NoLayout, NoWindow, Placed, PopUp,
    SoleWindow,
};
pub use yank_pop::YankPopError;

/// The name of the window an editor starts with; the next takes 1.
const FIRST_WINDOW: WindowId = WindowId::new(0);

/// The name of the buffer shown when no file is open.
pub const SCRATCH: &str = "*scratch*";

/// All editor state that commands read and change.
///
/// Invariant: every window shows a buffer that exists.
pub struct Editor {
    buffers: Vec<(BufferId, Buffer)>,
    windows: Vec<Window>,
    selected: usize,
    /// The tiled windows, as a tree (ADR 0112).
    splits: Splits,
    /// The frame's regions. Every window's size is its text area.
    frame: FrameLayout,
    next_id: u64,
    /// The number the next window takes.
    next_window: u64,
    /// The tiled windows in the order they were selected, the most recent first (ADR 0112).
    recent: Vec<WindowId>,
    /// Every buffer, the most recently used first (ADR 0171).
    buffer_order: order::BufferOrder,
    /// What is left of the command's wrap budget while no window's wrap holds it (ADR 0112).
    wrap_pool: usize,
    /// The tiled windows other than the selected one whose cursors or tops an edit moved in
    /// the command, which follow their cursors when it ends (ADR 0112).
    moved_windows: Vec<WindowId>,
    /// The pairs of tiled windows that scroll together (ADR 0122).
    pairs: Vec<pairs::Pair>,
    layouts: windows::Layouts,
    undo_scope: Option<UndoScope>,
    /// An undo or a redo under way, a slice at a time (ADR 0119).
    crossing: crossing::Crossings,
    /// The previous command allowed the next one to join its undo group.
    join_ready: bool,
    /// The internal buffer that keeps every message.
    messages_buffer: BufferId,
    /// While a command runs, whether it has taken a buffer that may hold secrets off the
    /// screen. This holds whatever then becomes of that buffer.
    command_left_secret: Option<bool>,
    /// A file a write to a new place found, which the next `C-x C-w` asks to write over (ADR 0087).
    write_over_asked: Option<write::WriteOver>,
    /// What the prompt that reads a path keeps beside its candidates (ADR 0087).
    file_list: files::FileList,
    /// What the prompt that lists a project's files keeps beside its candidates (ADR 0114).
    project_files: walks::ProjectFiles,
    project_list: project_list::ProjectList,
    /// What the prompt that searches a project keeps beside its rows (ADR 0114).
    project_search: project_search::ProjectSearch,
    /// Where a visit a search's row asked for goes once it shows (ADR 0114).
    visit_place: Option<visits::VisitPlace>,
    /// What a prompt that completes waits for from the worker (ADR 0096).
    completion_work: completion::CompletionWork,
    /// The visits commands asked for, and a file a load stopped as too large (ADR 0087).
    visits: visits::Visits,
    /// The files the person visited most recently (ADR 0148).
    recent_files: recent_files::RecentList,
    /// The directory oso started in.
    start_directory: std::path::PathBuf,
    /// The marks the last `C-.` listed (ADR 0088).
    place_list: Option<marks::PlaceList>,
    /// The ring's entries a `M-y` list shows (ADR 0091).
    kill_list: Option<yank_pop::KillList>,
    /// What the person sent native sessions, and the list of it (ADR 0165).
    past_prompts: past_prompts::PastPrompts,
    /// The home directory, which `~` stands for, as the host read it at startup.
    home: Option<std::path::PathBuf>,
    /// The buffer a question about killing it with unsaved text was asked of (ADR 0088).
    kill_asked: Option<BufferId>,
    /// What killed buffers held, for the host to free off the UI thread.
    freed: Vec<Buffer>,
    /// The internal buffer that lists the emergency copies, once it has been asked for.
    copies_buffer: Option<BufferId>,
    /// What a person asked of the emergency copies, for the host.
    copy_actions: Vec<RecoveryAction>,
    /// The echo area's line, until the next key.
    echo: messages::EchoArea,
    /// A prefix argument and a prefix key being typed, for the echo area. The dispatcher
    /// holds them, and says so here after each key, so that a frame reads only the editor.
    keys_in_progress: String,
    /// The keys in progress were typed, or stayed, while a buffer that may hold secrets was
    /// shown, so the control socket leaves them out until they end.
    keys_withheld: bool,
    /// The composition was open while such a buffer was shown, so the socket leaves it out too.
    preedit_withheld: bool,
    /// Saves the host has yet to start.
    save_jobs: Vec<SaveJob>,
    /// What the last refused exit put at risk, until it is answered or a save changes that.
    exit_attempt: Option<Vec<(BufferId, ContentId)>>,
    /// The person asked to exit once no terminal is busy (ADR 0133).
    quit_when_idle: bool,
    /// The person asked to restart once no native session is busy (ADR 0165, part 4b).
    restart_when_idle: bool,
    /// What an input method is composing, shown at the selected window's primary
    /// cursor and in no buffer (ADR 0069).
    preedit: Option<Preedit>,
    /// `[ui] messages = "toast"`: isearch's line reads in the search card (ADR 0301, B2).
    toasts: bool,
    /// The open prompts, the outermost first. Their windows come after the tiled ones,
    /// and the innermost's is selected (ADR 0072).
    prompts: Vec<Prompt>,
    /// The agent's questions that wait for the person, off the prompts (ADR 0315).
    waiting: prompts::Waiting,
    /// The float that shows a buffer, open or hidden (ADR 0193). Its window comes after the
    /// tiled ones and before the prompts'.
    buffer_float: Option<buffer_float::BufferFloat>,
    /// The local time zone's offset from UTC, in seconds east, as the host last read it off the
    /// UI thread, for what day it is (ADR 0193); `None` until it is read, or where it is not.
    utc_offset: Option<i32>,
    /// The answers given to prompts, in memory only.
    histories: Histories,
    /// How the last prompt to end ended, until the dispatcher takes it.
    outcome: Option<Outcome>,
    /// Where the innermost prompt's parts go, worked out when it changes.
    prompt_layout: Option<PromptLayout>,
    /// The preview's rows of the buffer it shows, while that buffer wraps (ADR 0100).
    preview_wrap: Option<wraps::PreviewWrap>,
    /// `C-x b`'s stand-in for the window it previews in (ADR 0232).
    behind: behind::Behind,
    /// The number of the next prompt's id.
    next_prompt: u64,
    /// The command running got a passphrase, so what it says stays out of the log.
    passphrase_command: bool,
    /// The buffer a question about saving over its changed file was asked of: `y` saves it.
    save_over_asked: Option<BufferId>,
    /// The run of `C-x s` under way, if any.
    saving_some: Option<save::SavingSome>,
    /// The kill ring, and whether the command before killed (ADR 0074).
    kills: kill::Kills,
    /// The global mark ring (ADR 0190).
    global_marks: GlobalMarks,
    closed_breakpoints: breakpoints::ClosedBreakpoints,
    /// The fenced code blocks open in edit buffers (ADR 0286).
    code_blocks: code_block::CodeBlocks,
    /// Text and places kept under a character (ADR 0288).
    registers: registers::Registers,
    /// What the editor knows of the agent channel (ADR 0085).
    agent: agent::Agent,
    /// Who asks the prompts others opened (ADR 0315).
    sources: sources::Sources,
    /// What commands asked of dictation, and its mark (ADR 0175).
    dictation: dictation::Dictation,
    /// Agent sessions' requests, side window, marks and lists (ADR 0121).
    sessions: sessions::Sessions,
    area: windows::Area,
    /// What commands asked of the host about terminals (ADR 0120).
    terminal_requests: Vec<TerminalRequest>,
    /// What commands asked of the host about language servers, and `*LSP*` (ADR 0138).
    servers: servers::Servers,
    /// The isearch under way in the selected window (ADR 0082).
    isearch: Option<Isearch>,
    /// Migemo's setting, its dictionary, and the last romaji strings' needles (ADR 0116).
    migemo: migemo::Migemo,
    /// The jump under way, and the keys its labels are typed with (ADR 0116).
    jump: Option<crate::jump::Jump>,
    jump_keys: crate::jump::Keys,
    /// Room a jump finds its candidates in, kept from key to key.
    jump_scratch: jump::Scratch,
    /// The generation of the search job that may run, which a worker checks to stop.
    search_live: Arc<AtomicU64>,
    /// A job for a worker, until the host takes it.
    search_job: Option<SearchJob>,
    /// How long a key's search for isearch, for cursors or for query-replace's next match runs
    /// on the UI thread before the worker goes on with it:
    /// [`KEY_TIME`](crate::search::KEY_TIME), but none in oso-core's own tests, so that what one
    /// key finds does not depend on the machine's speed. Tests of the hand-off set it to zero.
    key_time: Option<std::time::Duration>,
    /// The query a window keeps for the keys that add cursors (ADR 0091).
    marking: Option<cursors::Marking>,
    /// Buffers a person asked to read again from their files, for the host (ADR 0083).
    reverts: Vec<(BufferId, ContentId)>,
    /// The projects buffers are in, which `ProjectId` indexes (ADR 0114).
    projects: Vec<Project>,
    /// Files whose project the host should find.
    project_requests: Vec<ProjectRequest>,
    /// Those the host has yet to answer, taken or not: each buffer's newest.
    projects_sought: Vec<ProjectRequest>,
    /// The record of trusted projects, and what of it waits to be written.
    trust: projects::Trust,
    themes: themes::Themes,
    aids: VisualAids,
    /// The size of the frame's text (ADR 0324).
    text_size: text_size::TextSize,
    /// Whether buffers are highlighted (`global-font-lock-mode`, ADR 0111).
    font_lock: bool,
    /// Whether `RET` and typed closers indent (`electric-indent-mode`, ADR 0115).
    electric_indent: bool,
    /// Whether typed brackets and quotes go in pairs (`electric-pair-mode`, ADR 0218).
    electric_pair: bool,
    /// The closers typed openers brought, which a typed closer steps over (ADR 0218).
    brought_closers: auto_pair::BroughtClosers,
    /// What a save reindents, `[save] indent` (ADR 0216).
    indent_on_save: IndentOnSave,
    /// Each mode's indentation, as the configuration gives it (ADR 0115).
    mode_indents: indent::ModeIndents,
    /// The dialects of SQL the configuration gives (ADR 0348).
    sql_dialects: crate::buffer::SqlDialects,
    /// Files whose EditorConfig the host should read, after `C-x C-w` named them (ADR 0115).
    editorconfig_requests: Vec<ProjectRequest>,
    /// The layer of `C-x TAB`, while it is open (ADR 0115).
    rigid: Option<indent::RigidLayer>,
    /// Whitespace cleanup: the setting, and the scans under way (ADR 0113).
    trims: trim::Trims,
    /// query-replace's session, and the last pairs given (ADR 0113).
    replacing: replace::Replacing,
    /// Keyboard macros: the recording, the last one and a replay (ADR 0113).
    macros: macros::Macros,
    reviews: reviews::Reviews,
    listings: listings::Listings,
    git: git::Statuses,
    hidden_commands: Arc<[&'static str]>,
    /// What commands asked of jejeje, enghi and Flutter.
    tools: tool_requests::ToolRequests,
    /// What is asked of the devices and noted of them (ADR 0357).
    devices: devices::Devices,
    /// What is asked of the window of previews, and the file it lists (ADR 0360).
    previews: previews::Previews,
    /// The lists of a search's results (ADR 0368).
    results: results::Results,
    /// Shell commands' requests and the buffers they run in (ADR 0261).
    shells: shell_command::Shells,
    /// The runs of commands and the places they wrote (ADR 0361).
    runs: runs::Runs,
    /// What browser commands asked of the host (ADR 0206), in order.
    browser_requests: Vec<BrowserRequest>,
    /// What `org-babel-tangle` and `org-tangle-forget` asked of the host (ADR 0228), in order.
    tangle_requests: Vec<TangleRequest>,
    /// What image-mode's keys asked of the host, and what it notes of PDFs (ADR 0231).
    views: images::Views,
    /// What Org's visibility commands keep for each buffer, and asked of the host (ADR 0228).
    org_visibilities: org_visibility::OrgVisibilities,
    /// Where inlay hints show (ADR 0369).
    hints: hints::HintChoices,
}

impl Default for Editor {
    /// An editor showing an empty `*scratch*` buffer.
    fn default() -> Self {
        Self::with_buffer(Buffer::new(SCRATCH))
    }
}

impl Editor {
    /// An editor whose one window shows `buffer`.
    #[expect(
        clippy::too_many_lines,
        reason = "one line for each of the editor's fields"
    )]
    pub fn with_buffer(buffer: Buffer) -> Self {
        let mut editor = Self {
            buffers: Vec::new(),
            windows: Vec::new(),
            selected: 0,
            splits: Splits::new(FIRST_WINDOW),
            frame: windows::first_frame(),
            next_id: 0,
            next_window: 1,
            recent: vec![FIRST_WINDOW],
            buffer_order: order::BufferOrder::default(),
            wrap_pool: crate::display_map::wrap_map::COMMAND_BUDGET,
            moved_windows: Vec::new(),
            pairs: Vec::new(),
            layouts: windows::Layouts::default(),
            undo_scope: None,
            crossing: crossing::Crossings::default(),
            join_ready: false,
            messages_buffer: BufferId(0),
            command_left_secret: None,
            home: None,
            place_list: None,
            kill_list: None,
            past_prompts: past_prompts::PastPrompts::default(),
            file_list: files::FileList::default(),
            project_files: walks::ProjectFiles::default(),
            project_list: project_list::ProjectList::default(),
            project_search: project_search::ProjectSearch::default(),
            visit_place: None,
            completion_work: completion::CompletionWork::default(),
            visits: visits::Visits::default(),
            recent_files: recent_files::RecentList::default(),
            start_directory: std::path::PathBuf::from("/"),
            write_over_asked: None,
            kill_asked: None,
            freed: Vec::new(),
            copies_buffer: None,
            copy_actions: Vec::new(),
            echo: messages::EchoArea::default(),
            keys_in_progress: String::new(),
            keys_withheld: false,
            preedit_withheld: false,
            save_jobs: Vec::new(),
            exit_attempt: None,
            quit_when_idle: false,
            restart_when_idle: false,
            preedit: None,
            toasts: false,
            prompts: Vec::new(),
            waiting: prompts::Waiting::default(),
            buffer_float: None,
            utc_offset: None,
            histories: Histories::default(),
            outcome: None,
            prompt_layout: None,
            preview_wrap: None,
            behind: behind::Behind::default(),
            next_prompt: 0,
            passphrase_command: false,
            save_over_asked: None,
            saving_some: None,
            kills: kill::Kills::default(),
            global_marks: GlobalMarks::default(),
            closed_breakpoints: breakpoints::ClosedBreakpoints::default(),
            code_blocks: code_block::CodeBlocks::default(),
            registers: registers::Registers::default(),
            agent: agent::Agent::default(),
            sources: sources::Sources::default(),
            dictation: dictation::Dictation::default(),
            sessions: sessions::Sessions::default(),
            area: windows::Area::default(),
            terminal_requests: Vec::new(),
            servers: servers::Servers::default(),
            isearch: None,
            migemo: migemo::Migemo::default(),
            jump: None,
            jump_keys: crate::jump::Keys::default(),
            jump_scratch: jump::Scratch::default(),
            search_live: Arc::new(AtomicU64::new(0)),
            search_job: None,
            key_time: if cfg!(test) {
                None
            } else {
                Some(crate::search::KEY_TIME)
            },
            marking: None,
            reverts: Vec::new(),
            projects: Vec::new(),
            project_requests: Vec::new(),
            projects_sought: Vec::new(),
            trust: projects::Trust::default(),
            themes: themes::Themes::default(),
            aids: VisualAids::default(),
            text_size: text_size::TextSize::default(),
            font_lock: true,
            electric_indent: true,
            electric_pair: true,
            brought_closers: auto_pair::BroughtClosers::default(),
            indent_on_save: IndentOnSave::Off,
            mode_indents: indent::compiled_mode_indents(),
            sql_dialects: crate::buffer::SqlDialects::default(),
            editorconfig_requests: Vec::new(),
            rigid: None,
            trims: trim::Trims::default(),
            replacing: replace::Replacing::default(),
            macros: macros::Macros::default(),
            reviews: reviews::Reviews::default(),
            listings: listings::Listings::default(),
            git: git::Statuses::default(),
            hidden_commands: Arc::new([]),
            tools: tool_requests::ToolRequests::default(),
            devices: devices::Devices::default(),
            previews: previews::Previews::default(),
            results: results::Results::default(),
            shells: shell_command::Shells::default(),
            runs: runs::Runs::default(),
            browser_requests: Vec::new(),
            tangle_requests: Vec::new(),
            views: images::Views::default(),
            org_visibilities: org_visibility::OrgVisibilities::default(),
            hints: hints::HintChoices::default(),
        };
        let id = editor.add_buffer(buffer);
        editor.windows.push(Window::new(FIRST_WINDOW, id));
        editor.messages_buffer = editor.add_buffer(Buffer::internal(MESSAGES));
        editor
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display_map::TabWidth;
    use crate::frame::{self, FrameSize, PixelGrid, PixelRect};
    use crate::load::Builder;
    use crate::selection::Selection;
    use crate::window::Scroll;
    use crate::window::ViewSize;
    use proptest::prelude::*;
    use std::path::PathBuf;

    fn lines(n: usize) -> String {
        (0..n).map(|i| format!("line {i:03}\n")).collect()
    }

    /// An editor on `n` lines, plus the empty last row after them, with the cursor
    /// on `row`, in a window of `rows` rows.
    fn editor_on_row(n: usize, row: usize, rows: usize) -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", &lines(n)));
        editor.set_view_size(ViewSize::new(rows, 40));
        editor.current_mut().0.selections = SelectionSet::new(row * "line 000\n".len());
        editor.follow_cursor();
        editor
    }

    /// Resizes to `rows` rows. Returns whether the view moved and the top row.
    fn resize(editor: &mut Editor, rows: usize) -> (bool, usize) {
        let moved = editor.set_view_size(ViewSize::new(rows, 40));
        (moved, editor.top_row())
    }

    #[test]
    fn growing_at_the_end_shows_the_text_again() {
        let mut editor = editor_on_row(100, 100, 10);
        assert_eq!(editor.top_row(), 91);
        let cursor = editor.window().selections.primary().cursor;
        assert_eq!(resize(&mut editor, 1), (true, 100), "only the cursor's row");
        assert_eq!(resize(&mut editor, 10), (true, 91), "the screen it had");
        assert_eq!(resize(&mut editor, 25), (true, 76));
        assert_eq!(resize(&mut editor, 200), (true, 0), "the whole buffer");
        assert_eq!(resize(&mut editor, 300), (false, 0), "nothing above it");
        assert_eq!(editor.window().selections.primary().cursor, cursor);
    }

    #[test]
    fn growing_a_row_at_a_time_keeps_the_last_row_at_the_bottom() {
        let mut editor = editor_on_row(100, 100, 1);
        for rows in 2..=10 {
            assert_eq!(resize(&mut editor, rows), (true, 101 - rows));
        }
    }

    #[test]
    fn growing_in_the_middle_moves_nothing_while_text_fills_the_window() {
        let mut editor = editor_on_row(100, 50, 10);
        assert_eq!(resize(&mut editor, 1), (true, 50));
        assert_eq!(resize(&mut editor, 10), (false, 50));
        assert_eq!(
            resize(&mut editor, 51),
            (false, 50),
            "the last row just fits"
        );
        assert_eq!(resize(&mut editor, 52), (true, 49), "one empty row");
    }

    #[test]
    fn growing_near_the_end_fills_only_the_empty_rows() {
        let mut editor = editor_on_row(100, 95, 3);
        assert_eq!(editor.top_row(), 93);
        assert_eq!(resize(&mut editor, 8), (false, 93), "rows 93 to 100");
        assert_eq!(resize(&mut editor, 10), (true, 91));

        let mut editor = editor_on_row(100, 95, 3);
        assert_eq!(resize(&mut editor, 10), (true, 91), "2 of the 7 rows added");
    }

    #[test]
    fn growing_at_the_top_moves_nothing() {
        let mut editor = editor_on_row(100, 0, 10);
        assert_eq!(resize(&mut editor, 1), (false, 0));
        assert_eq!(resize(&mut editor, 200), (false, 0));
    }

    #[test]
    fn a_buffer_shorter_than_the_window_comes_back_from_its_top() {
        let mut editor = editor_on_row(3, 3, 10);
        assert_eq!(editor.top_row(), 0);
        assert_eq!(resize(&mut editor, 1), (true, 3));
        assert_eq!(resize(&mut editor, 2), (true, 2));
        assert_eq!(resize(&mut editor, 10), (true, 0));
    }

    #[test]
    fn a_view_past_the_end_stays_until_the_window_gets_taller() {
        let mut editor = editor_on_row(100, 0, 10);
        let display = editor.current().1.display();
        editor.current_mut().0.set_top(98, &display);
        assert_eq!(resize(&mut editor, 10), (false, 98), "the same size");
        let wider = editor.set_view_size(ViewSize::new(10, 80));
        assert!(!wider, "more columns are not more rows");
        assert_eq!(resize(&mut editor, 3), (false, 98), "shorter");
        assert_eq!(resize(&mut editor, 3), (false, 98));
        assert_eq!(resize(&mut editor, 4), (true, 97), "taller");
    }

    #[test]
    fn a_view_past_the_end_moves_by_the_rows_added() {
        let mut editor = editor_on_row(100, 0, 10);
        let display = editor.current().1.display();
        editor.current_mut().0.set_top(98, &display);
        assert_eq!(resize(&mut editor, 11), (true, 97), "a row for a row");
        assert_eq!(resize(&mut editor, 12), (true, 96));
        assert_eq!(resize(&mut editor, 20), (true, 88));
        assert_eq!(resize(&mut editor, 200), (true, 0), "all that remains");
    }

    #[test]
    fn growing_fills_with_what_a_loading_buffer_has_so_far() {
        let mut builder = Builder::new(None, TabWidth::default());
        builder.push(lines(20).as_bytes());
        let mut editor = Editor::default();
        editor.set_view_size(ViewSize::new(10, 40));
        let file = editor.add_buffer(Buffer::visiting(PathBuf::from("/a/b")));
        editor.show(file);
        assert_eq!(resize(&mut editor, 1), (false, 0), "nothing has loaded");
        assert_eq!(resize(&mut editor, 10), (false, 0));

        let buffer = editor.buffer_mut(file).unwrap();
        buffer.apply_load(builder.snapshot());
        assert!(buffer.loading().is_some());
        editor.current_mut().0.selections = SelectionSet::new(20 * "line 000\n".len());
        assert_eq!(resize(&mut editor, 1), (true, 20));
        assert_eq!(resize(&mut editor, 10), (true, 11));

        builder.push(lines(20).as_bytes());
        builder.finish();
        editor
            .buffer_mut(file)
            .unwrap()
            .apply_load(builder.snapshot());
        assert_eq!(resize(&mut editor, 12), (false, 11), "more text below now");
    }

    #[test]
    fn growing_leaves_other_cursors_where_they_are() {
        let mut editor = editor_on_row(100, 100, 1);
        let row = "line 000\n".len();
        let cursors = vec![Selection::at(0), Selection::at(100 * row)];
        let selections = SelectionSet::from_parts(cursors, 1).unwrap();
        editor.current_mut().0.selections = selections.clone();
        assert_eq!(resize(&mut editor, 10), (true, 91));
        assert_eq!(editor.window().selections, selections);
    }

    proptest! {
        #[test]
        fn prop_a_resize_shows_the_cursor_and_growing_leaves_no_empty_rows(
            n in 0usize..60,
            row in 0usize..61,
            sizes in proptest::collection::vec(1usize..80, 1..12),
        ) {
            let mut editor = editor_on_row(n, row.min(n), 10);
            let mut before = 10;
            for rows in sizes {
                let old = editor.top_row();
                let (moved, top) = resize(&mut editor, rows);
                prop_assert_eq!(moved, top != old);
                prop_assert!(top <= row.min(n) && row.min(n) < top + rows);
                if rows > before {
                    prop_assert!(top == 0 || top + rows <= n + 1, "empty rows below");
                }
                if rows == before {
                    prop_assert_eq!(top, old);
                }
                before = rows;
            }
        }
    }

    #[test]
    fn restoring_positions_follows_the_cursor() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", &lines(100)));
        editor.set_view_size(ViewSize::new(10, 20));
        let saved = Scroll {
            start: 40 * "line 000\n".len(),
            left: 1,
        };
        editor.restore_positions(SelectionSet::new(45 * "line 000\n".len() + 1), saved);
        assert_eq!(editor.window().scroll(), saved, "the cursor is in view");
        editor.restore_positions(SelectionSet::new(0), saved);
        assert_eq!(editor.window().scroll(), Scroll::default(), "back to it");
        assert_eq!(editor.window().selections.primary().cursor, 0);
    }

    #[test]
    fn the_sideways_wheel_goes_as_far_as_the_rows_in_view_need_and_leaves_the_cursors() {
        let long = "x".repeat(50);
        let text = format!("ab\n{long}\n{}\nab\n", "y".repeat(100));
        let mut editor = Editor::with_buffer(Buffer::from_text("t", &text));
        editor.set_view_size(ViewSize::new(2, 20));
        assert!(editor.scroll_view_sideways(editor.tiled().0.id(), 6));
        assert_eq!(editor.window().scroll().left, 6);
        assert!(editor.scroll_view_sideways(editor.tiled().0.id(), 1000));
        assert_eq!(editor.window().scroll().left, 31, "the widest row in view");
        assert!(!editor.scroll_view_sideways(editor.tiled().0.id(), 1));
        assert_eq!(editor.window().selections.primary().cursor, 0);
        assert!(editor.follow_cursor(), "the next command brings it back");
        assert_eq!(editor.window().scroll().left, 0);
    }

    #[test]
    fn a_frame_gives_the_windows_its_text_area() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", &lines(100)));
        assert_eq!(editor.window().size(), ViewSize::default());
        assert_eq!(editor.tiled_regions().text.view_size(), ViewSize::default());

        let frame = FrameSize {
            rows: 12,
            columns: 40,
        };
        editor.set_frame_size(frame);
        assert_eq!(*editor.frame(), frame::single(frame, 0));
        assert_eq!(editor.window().size(), ViewSize::new(10, 40));
    }

    #[test]
    fn a_smaller_frame_scrolls_to_keep_the_cursor_above_the_reserved_rows() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", &lines(100)));
        editor.set_frame_size(FrameSize {
            rows: 12,
            columns: 40,
        });
        editor.current_mut().0.selections = SelectionSet::new(9 * "line 000\n".len());
        assert!(!editor.follow_cursor(), "the last row of the text area");
        assert!(editor.set_frame_size(FrameSize {
            rows: 11,
            columns: 40,
        }));
        assert_eq!(editor.top_row(), 1);
    }

    #[test]
    fn a_frame_too_small_for_a_row_still_has_a_view_to_scroll() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", &lines(100)));
        editor.set_frame_size(FrameSize {
            rows: 0,
            columns: 0,
        });
        assert_eq!(editor.window().size(), ViewSize::new(1, 1));
        assert!(editor.scroll_view(editor.tiled().0.id(), 3));
        let grid = PixelGrid::new(10.0, 20.0);
        assert_eq!(editor.cursor_area(grid), None, "nothing is shown");
    }

    #[test]
    fn the_cursor_area_is_the_cursors_cells_in_pixels() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", "ab\n日本\n"));
        editor.set_view_size(ViewSize::new(10, 20));
        let grid = PixelGrid::new(10.0, 20.0);
        editor.set_pixel_grid(grid);
        let area = |x, y, width| PixelRect {
            x,
            y,
            width,
            height: 20.0,
        };
        assert_eq!(editor.cursor_area(grid), Some(area(8.0, 8.0, 10.0)));
        editor.current_mut().0.selections = SelectionSet::new("ab\n".len());
        assert_eq!(
            editor.cursor_area(grid),
            Some(area(8.0, 28.0, 20.0)),
            "wide"
        );
        editor.current_mut().0.selections = SelectionSet::new("ab\n日".len());
        assert_eq!(editor.cursor_area(grid), Some(area(28.0, 28.0, 20.0)));
    }

    #[test]
    fn the_cursor_area_moves_with_the_view() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", &lines(100)));
        editor.set_view_size(ViewSize::new(10, 20));
        editor.current_mut().0.selections = SelectionSet::new(5 * "line 000\n".len());
        editor.follow_cursor();
        let grid = PixelGrid::new(10.0, 20.0);
        editor.set_pixel_grid(grid);
        let before = editor.cursor_area(grid).map(|area| area.y);
        assert_eq!(before, Some(8.0 + 5.0 * 20.0));
        assert!(editor.scroll_view(editor.tiled().0.id(), 2));
        let after = editor.cursor_area(grid).map(|area| area.y);
        assert_eq!(after, Some(8.0 + 3.0 * 20.0));
    }

    #[test]
    fn the_composition_is_placed_where_it_is_drawn_after_a_sideways_scroll() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", &"a".repeat(18)));
        editor.set_view_size(ViewSize::new(10, 20));
        editor.current_mut().0.selections = SelectionSet::new(18);
        editor.follow_cursor();
        let grid = PixelGrid::new(10.0, 20.0);
        editor.set_pixel_grid(grid);
        let before = editor.cursor_area(grid).unwrap();
        let mut positions = vec![1.0];
        assert_eq!(
            editor.preedit_layout(grid, &mut positions),
            None,
            "none composed"
        );
        assert!(positions.is_empty());
        // Too wide to show beside the cursor box: the window scrolls sideways (ADR 0069).
        editor.set_preedit(Some(Preedit::new("かかかかか".into(), None)));
        let first = editor.preedit_layout(grid, &mut positions).unwrap();
        let left = editor.window().scroll().left;
        assert!(left > 0, "scrolled sideways");
        assert_eq!(
            first.x,
            before.x - left as f32 * 10.0,
            "moved with the text"
        );
        assert_eq!((first.y, first.height), (before.y, before.height));
        let text = grid.rect(editor.tiled_regions().text);
        assert_eq!(positions.len(), 6, "each character and the end");
        for position in &positions {
            let x = first.x + position;
            assert!(
                text.x <= x && x <= text.x + text.width,
                "inside the text area"
            );
        }
        assert!(positions.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn a_composition_whose_row_is_out_of_view_gets_no_place() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", &lines(100)));
        editor.set_view_size(ViewSize::new(10, 20));
        editor.set_preedit(Some(Preedit::new("か".into(), None)));
        assert!(editor.scroll_view(editor.tiled().0.id(), 30));
        let mut positions = vec![1.0];
        let grid = PixelGrid::new(10.0, 20.0);
        assert_eq!(editor.preedit_layout(grid, &mut positions), None);
        assert!(positions.is_empty());
    }

    #[test]
    fn the_wheel_leaves_the_cursor_where_a_composition_is() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", &lines(100)));
        editor.set_view_size(ViewSize::new(10, 20));
        editor.set_preedit(Some(Preedit::new("か".into(), None)));
        assert!(editor.scroll_view(editor.tiled().0.id(), 30));
        assert_eq!(editor.top_row(), 30);
        assert_eq!(
            editor.window().selections.primary().cursor,
            0,
            "the cursor stays"
        );
        editor.set_preedit(None);
        assert_eq!(editor.top_row(), 0, "the view comes back to it");
        assert!(editor.scroll_view(editor.tiled().0.id(), 30));
        assert_ne!(
            editor.window().selections.primary().cursor,
            0,
            "with none, it moves"
        );
    }

    #[test]
    fn the_view_follows_the_preedit_to_the_cursor_box() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", "abcdefgh"));
        editor.set_view_size(ViewSize::new(3, 10));
        editor.current_mut().0.selections = SelectionSet::new(6);
        editor.follow_cursor();
        assert_eq!(editor.window().scroll().left, 0);
        // At column 6, four cells of preedit and the box on `g` need 11 columns.
        let preedit = Preedit::new("かな".into(), None);
        assert!(editor.set_preedit(Some(preedit)));
        assert_eq!(
            editor.window().scroll().left,
            1,
            "from 6 to the box's end at 11"
        );
        // Wider than the window, it shows the box.
        let long = Preedit::new("かなかなかなか".into(), None);
        assert!(editor.set_preedit(Some(long)));
        assert_eq!(editor.window().scroll().left, 11);
        assert!(editor.preedit().is_some());
        editor.set_preedit(Some(Preedit::new(String::new(), None)));
        assert!(editor.preedit().is_none(), "no text is no preedit");
    }

    #[test]
    fn starts_with_scratch() {
        let editor = Editor::default();
        let (window, buffer) = editor.current();
        assert_eq!(buffer.name(), SCRATCH);
        assert_eq!(window.selections.primary().cursor, 0);
    }

    #[test]
    fn killing_a_shown_buffer_shows_scratch() {
        let mut editor = Editor::default();
        let file = editor.add_buffer(Buffer::visiting(PathBuf::from("/a")));
        editor.show(file);
        assert_eq!(editor.current().1.name(), "a");
        editor.kill_buffer(file);
        assert_eq!(editor.current().1.name(), SCRATCH);
        assert_eq!(editor.buffers().count(), 1);
        // Killing scratch itself makes a new one.
        let (scratch, _) = editor.buffers().next().unwrap();
        editor.kill_buffer(scratch);
        assert_eq!(editor.current().1.name(), SCRATCH);
    }

    #[test]
    fn a_file_named_like_scratch_is_not_scratch() {
        let mut editor = Editor::default();
        let (scratch, _) = editor.buffers().next().unwrap();
        let file = editor.add_buffer(Buffer::visiting(PathBuf::from("/a/*scratch*")));
        editor.show(file);
        editor.kill_buffer(scratch);
        // A kill falls back to it as to any buffer of the user's (ADR 0171), so the one made
        // again is asked for here.
        let made = editor.scratch();
        assert_ne!(made, file);
        assert_eq!(editor.buffer(made).unwrap().path(), None);
    }

    #[test]
    fn buffers_can_be_changed_by_id() {
        let mut editor = Editor::default();
        let file = editor.add_buffer(Buffer::visiting(PathBuf::from("/a/b")));
        editor.buffer_mut(file).unwrap().finish_empty();
        assert_eq!(editor.buffer(file).unwrap().loading(), None);
        assert_eq!(editor.buffer(file).unwrap().name(), "b");
        assert!(editor.buffer_mut(BufferId(u64::MAX)).is_none());
        assert_eq!(editor.selected_window(), 0);
    }

    #[test]
    fn shows_secret_follows_what_the_windows_show() {
        let mut editor = Editor::default();
        assert!(!editor.shows_secret());
        let file = editor.add_buffer(Buffer::visiting(PathBuf::from("/a/.env")));
        assert!(!editor.shows_secret(), "not shown yet");
        editor.show(file);
        assert!(editor.shows_secret());
        let (scratch, _) = editor.buffers().next().unwrap();
        editor.show(scratch);
        assert!(!editor.shows_secret(), "switched away");
    }

    #[test]
    fn the_view_follows_the_cursor_and_the_wheel_moves_the_cursor() {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", &lines(100)));
        editor.set_view_size(ViewSize::new(10, 20));
        editor.windows[0].selections = crate::selection::SelectionSet::new(15 * 9);
        assert!(editor.follow_cursor());
        assert_eq!(editor.top_row(), 6);
        assert!(!editor.follow_cursor());

        assert!(editor.scroll_view(editor.tiled().0.id(), 20));
        assert_eq!(editor.top_row(), 26);
        let cursor = editor.window().selections.primary().cursor;
        assert_eq!(cursor, 26 * 9, "moved to the start of the top row");
        assert!(editor.scroll_view(editor.tiled().0.id(), -3));
        assert_eq!(editor.window().selections.primary().cursor, 26 * 9);
        assert!(editor.scroll_view(editor.tiled().0.id(), -100));
        assert_eq!(editor.top_row(), 0);
        assert!(!editor.scroll_view(editor.tiled().0.id(), -1));
    }
}

#[cfg(test)]
mod conflict_tests;
#[cfg(test)]
mod edit_tests;
#[cfg(test)]
mod highlight_tests;
#[cfg(test)]
mod isearch_migemo_tests;
#[cfg(test)]
mod isearch_preedit_tests;
#[cfg(test)]
mod isearch_regexp_tests;
#[cfg(test)]
mod isearch_tests;
#[cfg(test)]
mod jump_actions_tests;
#[cfg(test)]
mod jump_expression_tests;
#[cfg(test)]
mod jump_follow_tests;
#[cfg(test)]
mod jump_tests;
#[cfg(test)]
mod key_time_tests;
#[cfg(test)]
mod kill_undo_tests;
#[cfg(test)]
mod migemo_costs;
#[cfg(test)]
mod migemo_dictionary_costs;
#[cfg(test)]
mod migemo_dictionary_tests;
#[cfg(test)]
mod migemo_lookup_costs;
#[cfg(test)]
mod migemo_prompt_costs;
#[cfg(test)]
mod migemo_prompt_tests;
#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod prompt_tests;
#[cfg(test)]
mod reload_tests;
#[cfg(test)]
mod reviews_tests;
#[cfg(test)]
mod row_px_tests;
#[cfg(test)]
mod save_tests;
#[cfg(test)]
mod scaled_tests;
#[cfg(test)]
mod starts_tests;
#[cfg(test)]
mod test_buffers;
mod tool_requests;
#[cfg(test)]
mod trim_all_tests;
#[cfg(test)]
mod trim_tests;
#[cfg(test)]
mod undo_tests;
#[cfg(test)]
mod wrap_tests;
