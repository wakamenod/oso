//! What commands ask of the host about agent sessions (ADR 0121), and what the editor keeps
//! for them: the side window (`side`), the window trees of spaces (`trees`) and the windows
//! docked under a native session's transcript (`docks`, ADR 0170), how wide its text is
//! (`text_width`, ADR 0327) and what is done in the float `claude` opens (`pick`, ADR 0333) and
//! with a pull request (`pull`, ADR 0243), and the sign of what waits for the person (`sign`).
//!
//! Must not depend on: the host's threads or I/O. A command asks; the host takes the request
//! after the command, does the work on its sessions worker or its worktree jobs, and fills an
//! internal buffer with [`Editor::set_internal_text`].

use std::path::PathBuf;
use std::sync::Arc;

use super::{Editor, SendStopped};
use crate::buffer::BufferId;
use crate::complete::Candidate;
use crate::complete::Candidates;
use crate::diagnostic::Severity;
use crate::minibuffer::PromptId;

mod docks;
mod native;
mod pick;
mod pictures;
mod pull;
mod requests;
mod side;
mod sign;
mod text_width;
mod trees;

pub use native::NativeAction;
pub(super) use native::takes_session_flags;
pub use pick::PickAct;
pub use pull::PullAct;
use side::SideWindow;
pub use sign::{SignKind, WaitSign};
pub use trees::WindowTree;

/// What the editor keeps for agent sessions.
#[derive(Default)]
pub(super) struct Sessions {
    requests: Vec<SessionRequest>,
    /// The side window, while it is shown.
    pub(super) side: Option<SideWindow>,
    /// What the docked windows asked and where they went at the last layout (ADR 0170).
    pub(super) docks: docks::Docks,
    marks: SessionMarks,
    /// What waits for the person, which the selected window's status says.
    sign: WaitSign,
    /// The most cells a row of a transcript holds, if there is a limit (ADR 0327).
    text_width: Option<usize>,
    /// Whether a transcript's text stands in the middle of its window rather than at its left
    /// (ADR 0327, "The text's place, as amended").
    text_centred: bool,
    /// What the space in front is called, as the person sees it, for the selected window's
    /// modeline (ADR 0159); empty with none.
    space: String,
    /// Spaces are off (ADR 0194), as the host says: kept here for the toggles menu's `[x]` and
    /// for the commands that need spaces.
    spaces_off: bool,
    /// What the host gave for each list an [`ArgSpec::Listed`](crate::command::ArgSpec)
    /// completes over.
    listed: Vec<(&'static str, Arc<[Candidate]>)>,
    /// The prompt that opened before the host had its rows, until it gives them.
    awaiting_rows: Option<PromptId>,
    /// A `session-resume` waits for a host's answer.
    resume_asks: bool,
}

/// What the selected window's modeline says of the sessions whose turn ended (ADR 0121). What waits
/// for an answer is [`WaitSign`]'s to say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionMarks {
    /// How many told the person something they have not seen, while the sign says what waits: `✓ N` (ADR 0393).
    pub told: u16,
    /// How many are done or ready for review: `● N`.
    pub done: u16,
    /// The mark blinks off: blanks as wide stand in for it, so nothing after it moves.
    pub dark: bool,
}

impl SessionMarks {
    /// Writes the modeline's segment into `out`, the mark with two blanks after it.
    pub(super) fn write(self, out: &mut String) {
        use std::fmt::Write as _;
        let start = out.len();
        if self.told > 0 {
            let _ = write!(out, "✓ {}  ", self.told);
        }
        if self.done > 0 {
            let _ = write!(out, "● {}  ", self.done);
        }
        if self.dark {
            // Each mark takes one cell, as its digits and blanks do.
            let cells = out[start..].chars().count();
            out.truncate(start);
            out.extend(std::iter::repeat_n(' ', cells));
        }
    }
}

/// What a command asks of the host about agent sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionRequest {
    /// Explain the saved screen in this file with the rules in force (`session-explain-file`).
    ExplainFile(PathBuf),
    /// Start a session (`claude`): in `directory`, else the selected window's project root,
    /// else the buffer's directory, named `name`, else after its directory; on the agent program
    /// `driver` names, else on the one the configuration says (ADR 0341).
    Start {
        driver: Option<String>,
        name: Option<String>,
        directory: Option<PathBuf>,
    },
    /// Resume the stopped session whose terminal is this buffer (`session-resume`).
    Resume(BufferId),
    /// Copy the conversation of the session whose terminal is this buffer under a new id, in a
    /// new buffer (`session-fork`).
    Fork(BufferId),
    /// Switch the session whose buffer this is, its terminal, its native transcript or its
    /// composer, to its other mode (`session-switch-mode`, ADR 0165, part 4d).
    SwitchMode(BufferId),
    /// Resume the conversation this `session-adopt` candidate names, which runs or ran outside
    /// oso, as a hosted session in a new buffer (`session-adopt`).
    Adopt(String),
    /// Go to the conversation of the session `session`, at its message `message`, which
    /// `session-search`'s row gave (ADR 0145): show it if oso hosts it, else adopt it as
    /// `session-adopt` does.
    GoToConversation { session: String, message: usize },
    /// Read the conversation of the session `session` in `*conversation: NAME*`, at its
    /// message `message` (ADR 0145, step 2).
    ReadConversation { session: String, message: usize },
    /// Fork the conversation of the session `session`: resume a copy of it under a new id in a
    /// new hosted session (ADR 0145, step 2).
    ForkConversation { session: String },
    /// Open `*Brief*` for a new worktree session on `branch`, a new one starting at `base`
    /// (`session-worktree`).
    Worktree {
        branch: String,
        base: Option<String>,
    },
    /// Send the brief in this `*Brief*` buffer: make the worktree and start its session
    /// (`brief-send`, `C-c C-c`).
    SendBrief(BufferId),
    /// Drop this `*Brief*` buffer unsent (`brief-cancel`, `C-c C-k`).
    CancelBrief(BufferId),
    /// List the native sessions' hosts in oso's private directory in `*Session Hosts*`, or list
    /// them again there (`session-hosts`, ADR 0312, step 6b).
    Hosts,
    /// Stop the host at point in `*Session Hosts*` after the person's `y`, which runs it again
    /// (`session-host-stop`).
    HostStop,
    /// Attach the orphaned host at point in `*Session Hosts*` (`session-host-attach`, ADR 0312,
    /// step 7a).
    HostAttach,
    /// In `*report: NAME*`, compare the worker's files again (`session-report-refresh`, ADR 0352).
    ReportRefresh,
    /// In `*report: NAME*`, open the file on line `line` (`session-report-visit`).
    ReportVisit { line: usize },
    /// List the selected project's linked worktrees in `*Worktrees*` (`worktree-list`).
    WorktreeList,
    /// Remove a linked worktree once every check holds: this directory, else the row at point
    /// in `*Worktrees*`, else the selected buffer's worktree (`worktree-remove`).
    WorktreeRemove(Option<PathBuf>),
    /// The person's `y` to the removal's question (`worktree-remove-confirmed`).
    WorktreeRemoveConfirmed,
    /// Stop a running removal: the one at point in `*Worktrees*`, else the only one
    /// (`worktree-remove-stop`).
    WorktreeRemoveStop,
    /// The person's `y` to the stop's warning (`worktree-remove-stop-confirmed`).
    WorktreeRemoveStopConfirmed,
    /// The person's `y` to "another session runs in this directory" (`session-start-shared`).
    StartShared,
    /// The person's `?` in a question the agent caused: show what it would run
    /// (`agent-question-details`).
    QuestionDetails,
    /// Let the sessions the person started start sessions without asking, as the configuration
    /// says, or make every start ask until oso restarts (`agent-starts-allow`,
    /// `agent-starts-ask`).
    AgentStarts(bool),
    /// Let the sessions the person started restart oso without asking, as the configuration
    /// says, or make every agent's restart ask, across restarts, until the person allows them
    /// again (`agent-restarts-allow`, `agent-restarts-ask`).
    AgentRestarts(bool),
    /// Take out every message of the prompt history, here and in its file
    /// (`native-prompt-history-clear`, ADR 0165).
    ClearPromptHistory,
    /// Show `*Spaces*` in the side window and select it; select it if shown; while it is
    /// selected, select the tree's window selected last (`sessions-select`, ADR 0140).
    ShowList,
    /// Show `*Spaces*` in the side window, not selected, or hide it while it is shown
    /// (`sessions`, ADR 0140, as amended on 2026-12-21).
    TogglePane,
    /// Show the session whose buffer has this name, switching to its space (`session-switch`).
    Switch(String),
    /// Show the next session that needs input (`session-next-waiting`).
    NextWaiting,
    /// Go to the next session or agent's question that waits (`request-go`); `quiet` with none.
    GoWaiting { quiet: bool },
    /// No sound for what waits, for so many minutes or an hour, or sounds again (`notify-quiet`).
    Quiet { minutes: Option<u32> },
    /// Play the sound once (`notify-try`).
    TrySound,
    /// Show the session done or ready for review longest (`session-next-done`).
    NextDone,
    /// Show the space of this name (`space-switch`).
    Space(String),
    /// The selected window alone, and back (`space-zoom`).
    Zoom,
    /// Turn spaces on (`Some(true)`), off (`Some(false)`), or the other way (`None`)
    /// (`spaces-mode`, ADR 0194).
    SpacesMode(Option<bool>),
    /// Explain the last look at the screen of the session whose terminal is this buffer
    /// (`session-explain`).
    Explain(BufferId),
    /// Act on what line `line` of `*Spaces*`, from 0, shows.
    Row { line: usize, action: RowAction },
    /// Act on the session whose terminal is this buffer, as on its row (`C-c K`, `C-c P`,
    /// `C-c A` in session mode, ADR 0132).
    OnBuffer(BufferId, RowAction),
    /// Act on the row of native session buffer `buffer` that holds its line `line`, from 0
    /// (ADR 0165).
    Native {
        buffer: BufferId,
        line: usize,
        action: NativeAction,
    },
    /// The text the person wrote for the request the host asked about last: a denial's note (ADR
    /// 0165, step 2e-2).
    RequestText(String),
    /// Give the session whose rename the host asked about last this name (`session-rename-to`,
    /// the answer to `session-rename`'s prompt, ADR 0155).
    RenameTo(String),
    /// Open the file picked among those a path written in a native session's reply may name,
    /// as the prompt the host opened for it shows it (`native-session-visit-pick`, ADR 0198).
    VisitPick(String),
    /// Act in the float `claude` opens (ADR 0333).
    Pick(PickAct),
    /// Group `*Spaces*` by state, or by space.
    Regroup,
    /// Fold `*Spaces*` to its spaces, then open it down to its worktrees, then everything, in
    /// turn (`sessions-cycle-folds`, ADR 0140).
    CycleFolds,
    /// Make `*Spaces*`' pane this many columns wider, narrower if negative, for this oso
    /// instance (`sessions-wider`, `sessions-narrower`, ADR 0131).
    PaneWidth(isize),
    /// Render `*Spaces*` again, with its ages as of now.
    Refresh,
    /// Paste `parts` into a session as the person's bracketed paste, not submitted
    /// (`session-send`, `session-mention`). The host puts them together against the session's
    /// directory, and refuses while the session needs input or does not run.
    Send { to: SendTo, parts: Vec<SendPart> },
    /// Show the session that sent the newest message to the session whose terminal is this
    /// buffer (`session-follow-message`).
    FollowMessage(BufferId),
    /// Keep the clipboard's image in a file and paste an `@` reference to it into the session
    /// whose terminal is this buffer, not submitted (`session-yank-image`, ADR 0142).
    YankImage(BufferId),
    /// Act on the issue spaces (ADR 0136).
    Spaces(SpaceRequest),
    /// `sessions-tidy`: list the sessions to archive, those untouched `days` or more among
    /// them, the host's default unless given, and ask once (ADR 0275).
    Tidy { days: Option<u32> },
    /// Show Claude Code's plan usage in `*usage*`, in a float: asked of a running native session,
    /// else of a CLI started for the question alone (`claude-usage`, ADR 0208).
    Usage,
    /// Ask for the usage `*usage*` shows again (`usage-refresh`).
    UsageRefresh,
    /// Turn the breakdown of what spends the limits on or off, and ask again
    /// (`usage-toggle-breakdown`).
    UsageBreakdown,
    /// Open the selected native session's side questions in `*btw: NAME*`, or with none, read
    /// one (`side-question`, ADR 0239); with a question, ask it of the session the host read it
    /// for.
    SideQuestion(Option<String>),
    /// Open the side questions of the running native session the host listed as this, picked
    /// by `side-question` from another buffer (ADR 0239).
    SideQuestionSession(String),
}

/// What a command asks of the host about issue spaces (ADR 0136). Each acts on the space in
/// front, but for a new one, one reopened, and one closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpaceRequest {
    /// Make a space for what this description says, of the selected buffer's repository, enter
    /// it and start its orchestrator (`space-new`, ADR 0159).
    New(String),
    /// Add this repository, a path or a listed one's text (`space-add-repo`).
    AddRepo(String),
    /// Take out the repository of this name (`space-remove-repo`).
    RemoveRepo(String),
    /// Replace the space in front's orchestrator by a new one, which takes over from it
    /// (`space-orchestrator-replace`).
    ReplaceOrchestrator,
    /// Use the repository of this name of the space in front for the project commands run
    /// from its orchestrator's buffer (`space-use-repo`).
    UseRepo(String),
    /// Archive the open space of this name (`space-close`).
    Close(String),
    /// Open the archived space of this name again, and enter it (`space-reopen`).
    Reopen(String),
    /// Open `space-rename-to`'s prompt holding the display name of the space in front
    /// (`space-rename`, ADR 0159).
    AskRename,
    /// Give the space `space-rename` asked about this display name; its slug stays
    /// (`space-rename-to`, the answer to that prompt, ADR 0159).
    Rename(String),
    /// Edit the space's instructions (`space-instructions`).
    Instructions,
    /// Show the space's own directory (`space-directory`).
    Directory,
    /// Start the space's orchestrator in its directory, made again first where it has gone
    /// when `remake_directory` (`space-orchestrator-start`, ADR 0136 step 3).
    StartOrchestrator { remake_directory: bool },
    /// The person answered `y` to the space question the host asked last (`space-confirm`).
    Confirmed,
    /// Show the space in front's pull requests in `*pulls: SPACE*`, or every open space's when
    /// `all`, reading them again if that is due (`space-pulls`, ADR 0243).
    Pulls { all: bool },
    /// Read again the pull requests `*pulls: SPACE*` shows (`space-pulls-refresh`, its `g`).
    PullsRefresh,
    /// Act on the pull request at point in `*pulls: SPACE*` (ADR 0243).
    Pull(PullAct),
    /// Add to the space `*pulls: SPACE*` shows the pull request this names, `NUMBER` or
    /// `REPO#NUMBER`, by hand (`space-pull-add`, its `+`; ADR 0275).
    PullAdd(String),
    /// Mark the space in front permanent, or no longer (`space-toggle-permanent`, ADR 0275).
    TogglePermanent,
    /// Open `space-issue-to`'s prompt holding the issue of the space in front
    /// (`space-set-issue`, ADR 0275).
    AskIssue,
    /// `n` to a duplicate's question: enter that space, reopened if closed (ADR 0275).
    EnterDuplicate,
    /// The answer to `space-issue-to`'s prompt, which `space-set-issue` or `space-new` opened:
    /// an issue, or empty for none (ADR 0275).
    Issue(String),
    /// Show the plan of the finish of the open space of this name, else of the space in front,
    /// in `*finish: SPACE*` (`space-finish`, ADR 0275).
    Finish(Option<String>),
    /// Ask the one question of `*finish: SPACE*` (`space-finish-go`, its `x` and `y`).
    FinishGo,
    /// Read again the plan `*finish: SPACE*` shows (`space-finish-refresh`, its `g`).
    FinishRefresh,
    /// Mark the worktree on this line of `*finish: SPACE*` removed, or kept
    /// (`space-finish-mark`, its `m`).
    FinishMark { line: usize },
    /// Show the plan of deleting this closed space in `*delete: spaces*` (ADR 0275).
    Delete(String),
    /// Ask the one question of `*delete: spaces*` (`space-delete-go`, its `x` and `y`).
    DeleteGo,
    /// The plan of deleting spaces closed this many days ago or more, else 30 (ADR 0275).
    DeleteClosed(Option<u32>),
    /// Move the worktree `M` asked about to the space of this name (ADR 0275, step 9).
    MoveWorktree(String),
}

/// Which session a send goes to (ADR 0121).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendTo {
    /// The session whose buffer has this name, as the send list completes it.
    Named(String),
    /// The session whose terminal is this buffer.
    Buffer(BufferId),
}

/// One part of what is sent to a session (ADR 0121).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendPart {
    /// Text the person wrote, sent as it is.
    Note(String),
    /// Lines of a buffer: `@region` with their text, `@file:L-L` without it.
    Excerpt(SendExcerpt),
    /// A language server's diagnostics of a buffer or its region, `@diagnostics`, one line each
    /// (ADR 0121, ADR 0138, step 11).
    Diagnostics(Vec<SendDiagnostic>),
    /// The diagnostic at point, its lines around and the words that ask to fix it
    /// (`session-fix-error`, ADR 0121, ADR 0138, step 11).
    FixError {
        diagnostic: SendDiagnostic,
        around: SendExcerpt,
    },
    /// The calls or the variables of a program that stands under the debugger (ADR 0371, ADR 0373).
    Stopped(SendStopped),
}

/// A language server's diagnostic of a buffer, as a send gives it: where it starts, its line
/// and column from 1, the column in characters, its severity and its message (ADR 0138,
/// step 11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendDiagnostic {
    /// The file the buffer visits; `None` for a buffer that visits none.
    pub path: Option<PathBuf>,
    /// The buffer's name.
    pub buffer: String,
    pub line: usize,
    /// From 1, in characters; 0 where the part shows no column, as `@diagnostics` does.
    pub column: usize,
    pub severity: Severity,
    /// The server's whole message, which a send cuts and escapes.
    pub message: String,
}

/// Lines `first..=last`, counted from 1, of a buffer (ADR 0121).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendExcerpt {
    /// The file the buffer visits; `None` for a buffer that visits none.
    pub path: Option<PathBuf>,
    /// The buffer's name.
    pub buffer: String,
    pub first: usize,
    pub last: usize,
    /// The lines' text; `None` sends the place only: with `C-u`, or from a buffer that may
    /// hold secrets.
    pub text: Option<String>,
}

/// What a key of `*Spaces*` does to the row it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAction {
    /// Show the session in the tree's window selected last, and select that window.
    Show,
    /// Fold or open the group, or the sessions nested under the session.
    Fold,
    /// Pin or unpin the session: pinned ones come first in their group.
    Pin,
    /// Archive the session, or bring an archived one back; on a space's row, close the space.
    Archive,
    /// Resume the stopped session.
    Resume,
    /// Hang up the session's terminal, asking first while it works or needs input.
    Stop,
    /// Explain the last look at the session's screen.
    Explain,
    /// Read a new name for the session (`session-rename`, ADR 0155).
    Rename,
    /// Open or copy the address of the row's pull request, or its space's newest (ADR 0243).
    Pull(PullAct),
    /// On a space's row, show the plan of its finish, as `space-finish` does (ADR 0275).
    Finish,
    /// On a closed space's row, show the plan of its deletion (`space-delete`, ADR 0275).
    Delete,
    /// On a linked worktree's row, read the space to move it to (ADR 0275, step 9).
    Move,
    /// Give the session the rule its turn ends wake its space's orchestrator by
    /// (`session-wake`, ADR 0302): one of the rules' names, which the host checks again.
    Wake(&'static str),
    /// Turn the wakes of the space's orchestrator, which the session is, off, or back on
    /// (`session-wakes-toggle`, ADR 0302).
    WakesToggle,
    /// Show the session's report in `*report: NAME*` (`session-report-show`, ADR 0352).
    Report,
}

/// What an approved plan leaves the session's permission mode at (ADR 0165, part 3d), as the
/// TUI offers: each is one the CLI takes; none lets calls run unchecked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approval {
    /// Calls ask again, as in the CLI's `default` mode.
    Manual,
    /// Edits run unasked: the CLI's `acceptEdits`.
    AcceptEdits,
    /// The CLI's `auto`, whose classifier lets what it judges safe run unasked.
    Auto,
}

impl Editor {
    /// Sets what the selected window's modeline says of the sessions whose turn ended.
    /// The host asks for a frame itself.
    pub fn set_session_marks(&mut self, marks: SessionMarks) {
        self.sessions.marks = marks;
    }

    /// What the selected window's modeline says of the sessions whose turn ended.
    pub fn session_marks(&self) -> SessionMarks {
        self.sessions.marks
    }

    /// Sets what the selected window's modeline calls the space in front (ADR 0159): its
    /// display name, cleaned by the host; empty for none. The host asks for a frame itself.
    pub fn set_front_space(&mut self, label: &str) {
        if self.sessions.space != label {
            label.clone_into(&mut self.sessions.space);
        }
    }

    /// What the selected window's modeline calls the space in front, as the host set it; empty
    /// for none.
    pub fn front_space_label(&self) -> &str {
        &self.sessions.space
    }

    /// Sets whether spaces are on (ADR 0194), as the host switched them. The host asks for a
    /// frame itself.
    pub fn set_spaces_on(&mut self, on: bool) {
        self.sessions.spaces_off = !on;
    }

    /// Whether spaces are on (ADR 0194): on unless the host turned them off.
    pub fn spaces_on(&self) -> bool {
        !self.sessions.spaces_off
    }

    /// Sets the candidates of `list`, which an
    /// [`ArgSpec::Listed`](crate::command::ArgSpec) prompt over it completes over from its next
    /// opening.
    pub fn set_listed(&mut self, list: &'static str, items: Arc<[Candidate]>) {
        match self
            .sessions
            .listed
            .iter_mut()
            .find(|(name, _)| *name == list)
        {
            Some((_, kept)) => *kept = items,
            None => self.sessions.listed.push((list, items)),
        }
    }

    /// Says that `prompt`, one that completes, opened before the host had its rows, which it
    /// gives with [`Editor::give_rows`]: its count shows `…`, and `RET` and `TAB` wait for
    /// them, as for a worker's match (ADR 0096).
    pub fn await_rows(&mut self, prompt: PromptId) {
        let completes = |p: &crate::minibuffer::Prompt| p.id == prompt && p.completion.is_some();
        let Some(open) = self.prompts.iter_mut().find(|p| completes(p)) else {
            return;
        };
        if let Some((candidates, _)) = open.completion.as_mut() {
            candidates.set_pending(true);
        }
        self.sessions.awaiting_rows = Some(prompt);
        self.relayout_prompt();
    }

    /// Gives `prompt` the rows it waited for, or newer ones, matched against what is typed in it
    /// now, in the order and with the settings it opened with; with `takes_input`, any text is an
    /// answer too, as when no rows could be had. What was selected stays so while it matches:
    /// what was moved to, or the first row while nothing is typed. What the prompt said, as that
    /// its rows are on their way, goes. Nothing happens once it has closed.
    pub fn give_rows(&mut self, prompt: PromptId, items: Arc<[Candidate]>, takes_input: bool) {
        if self.sessions.awaiting_rows == Some(prompt) {
            self.sessions.awaiting_rows = None;
        }
        let Some(open) = self.prompts.iter().find(|p| p.id == prompt) else {
            return;
        };
        let Some((before, _)) = open.completion.as_ref() else {
            return;
        };
        let choice = before.choice();
        let records = !open.around_secret;
        let history = open.history_name().unwrap_or("");
        let mut next = if before.in_order_given() {
            Candidates::in_given_order(items)
        } else if records {
            Candidates::new(items, self.histories.entries(history))
        } else {
            Candidates::new(items, [])
        };
        if takes_input || before.takes_input() {
            next.take_input();
        }
        if before.previews() {
            next.show_preview();
        }
        if let Some(open) = self.prompts.iter_mut().find(|p| p.id == prompt) {
            // Matched anew against what is typed, now or once it is the innermost again.
            open.completion = Some((next, u64::MAX));
            open.message = None;
        }
        self.match_completion();
        if let Some(choice) = choice
            && let Some(open) = self.prompts.last_mut().filter(|p| p.id == prompt)
            && let Some((candidates, _)) = open.completion.as_mut()
        {
            candidates.keep(&choice);
            self.keep_selection_in_view();
        }
    }

    /// Whether the innermost prompt waits for its rows: those the host gives with
    /// [`Editor::give_rows`], or a listing of the path typed, the rows shown being of the one
    /// before (ADR 0087).
    pub fn rows_awaited(&self) -> bool {
        let innermost = self.prompts.last().map(|prompt| prompt.id);
        innermost.is_some_and(|id| self.sessions.awaiting_rows == Some(id))
            || self.path_rows_awaited()
    }

    /// The candidates the host last gave for `list`, or none.
    pub fn listed_candidates(&self, list: &str) -> Arc<[Candidate]> {
        self.sessions
            .listed
            .iter()
            .find_map(|(name, items)| (*name == list).then(|| Arc::clone(items)))
            .unwrap_or_else(|| Arc::from([]))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{SessionMarks, SessionRequest};
    use crate::editor::{Editor, Status};
    use crate::frame::Way;

    fn modeline(editor: &Editor, id: crate::window::WindowId) -> String {
        let mut status = Status::default();
        editor.status_into(id, &mut status);
        status.sessions
    }

    #[test]
    fn the_marks_are_on_the_selected_windows_modeline_only() {
        let mut editor = Editor::default();
        editor.set_view_size(crate::window::ViewSize::new(20, 80));
        let first = editor.window().id();
        let other = editor.split_window(Way::Down, false).unwrap();
        assert_eq!(modeline(&editor, first), "");
        let marks = SessionMarks {
            told: 0,
            done: 13,
            dark: false,
        };
        editor.set_session_marks(marks);
        assert_eq!(editor.session_marks(), marks);
        assert_eq!(modeline(&editor, first), "● 13  ");
        assert_eq!(modeline(&editor, other), "");
        let mut status = Status::default();
        editor.status_into(first, &mut status);
        assert!(status.modeline().starts_with("● 13  "));
    }

    #[test]
    fn a_list_keeps_what_the_host_gave_last() {
        use crate::complete::Candidate;
        let mut editor = Editor::default();
        assert!(editor.listed_candidates("sessions").is_empty());
        let one = |text: &str| -> std::sync::Arc<[Candidate]> {
            vec![Candidate::new(text, "", "needs input")].into()
        };
        editor.set_listed("sessions", one("*claude: a*"));
        editor.set_listed("spaces", one("oso"));
        editor.set_listed("sessions", one("*claude: b*"));
        assert_eq!(
            editor.listed_candidates("sessions")[0].text(),
            "*claude: b*"
        );
        assert_eq!(editor.listed_candidates("spaces")[0].text(), "oso");
    }

    #[test]
    fn dark_marks_leave_blanks_as_wide() {
        let mut editor = Editor::default();
        editor.set_view_size(crate::window::ViewSize::new(20, 80));
        let id = editor.window().id();
        editor.set_session_marks(SessionMarks {
            told: 0,
            done: 1,
            dark: true,
        });
        assert_eq!(modeline(&editor, id), " ".repeat("● 1  ".chars().count()));
        // What a session told the person, beside the sign of what waits (ADR 0393).
        editor.set_session_marks(SessionMarks {
            told: 2,
            done: 1,
            dark: false,
        });
        assert!(modeline(&editor, id).starts_with("✓ 2  ● 1  "));
    }

    #[test]
    fn requests_are_taken_once_in_order() {
        let mut editor = Editor::default();
        assert!(editor.take_session_requests().is_empty());
        editor.request_session(SessionRequest::ExplainFile(PathBuf::from("a")));
        editor.request_session(SessionRequest::ExplainFile(PathBuf::from("b")));
        assert_eq!(
            editor.take_session_requests(),
            [
                SessionRequest::ExplainFile(PathBuf::from("a")),
                SessionRequest::ExplainFile(PathBuf::from("b")),
            ]
        );
        assert!(editor.take_session_requests().is_empty());
    }
}
