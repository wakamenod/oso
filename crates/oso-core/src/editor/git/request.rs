//! What git's commands ask of the host (ADR 0127): the request, and the choices each menu's
//! heads and keys carry with it, from the commit menu's kinds to a graph's acts.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; these
//! are plain values a command hands the host.

use crate::buffer::BufferId;
use crate::project::ProjectId;

use super::GitLines;

/// Which commit a head of the commit menu makes (ADR 0127, step 1b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitKind {
    /// A new commit of what is staged (`c`).
    New,
    /// `HEAD` made again with what is staged, its message edited (`a`).
    Amend,
    /// `HEAD` made again with what is staged, its message kept (`e`).
    Extend,
    /// `HEAD`'s message alone, edited (`w`).
    Reword,
    /// A `fixup!` commit of what is staged for the commit at point, made at once (`f`, step 2).
    Fixup,
    /// A `squash!` commit of what is staged for the commit at point, its message edited (`s`,
    /// step 2).
    Squash,
}

/// The commit menu's switches that were on as its head ran.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommitSwitches {
    /// `--no-verify`: the `pre-commit` and `commit-msg` hooks do not run.
    pub no_verify: bool,
    /// `--signoff`.
    pub signoff: bool,
    /// `--allow-empty`.
    pub allow_empty: bool,
}

/// Where the push menu's head pushes the branch checked out (ADR 0127, step 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PushTarget {
    /// git's own push target, `@{push}` (`p`); with none, a remote is read in a prompt.
    PushRemote,
    /// The upstream (`u`); with none, a remote is read in a prompt and set as it.
    Upstream,
    /// A remote's branch read in a prompt (`e`).
    Elsewhere,
    /// What the prompt one of the others opened read: a remote, or `REMOTE/BRANCH`.
    Named(String),
    /// What the question before a forced push asked about, after the person's `y`.
    Asked,
}

/// The push menu's switches that were on as its head ran.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PushSwitches {
    /// `--force-with-lease`, with the remote's tip as oso last saw it, after a question.
    pub force_with_lease: bool,
    /// `--no-verify`: the `pre-push` hook does not run.
    pub no_verify: bool,
}

/// What the fetch menu's head fetches from (ADR 0127, step 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchFrom {
    /// The upstream's remote (`u`).
    Upstream,
    /// Every remote (`a`).
    All,
}

/// How the pull menu's head pulls (ADR 0127, step 3a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullHow {
    /// Fast-forward only, with no switch on.
    FfOnly,
    /// Rebase the branch onto what came (`-r`).
    Rebase,
    /// Fast-forward, else a merge commit with git's message (`-m`).
    Merge,
}

/// Where the pull menu's head pulls from (ADR 0127, step 2; `p` and `e` from ADR 0225).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PullFrom {
    /// The upstream (`u`).
    Upstream,
    /// Where the push menu's `p` pushes, `@{push}`, the branch's own name there when git names
    /// only its remote (`p`); with none, the pull is refused.
    PushRemote,
    /// A remote's branch read in a prompt (`e`).
    Elsewhere,
    /// What the prompt `Elsewhere` opened read: `REMOTE/BRANCH`.
    Named(String),
}

/// What the stash menu's head asks, or what a prompt or a question it opened gave back (ADR
/// 0127, step 3b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StashAction {
    /// Stash the changes, untracked files too if `untracked` (`z z`); a message is read first.
    Push { untracked: bool },
    /// Stash only the staged changes, leaving the rest (`z i`); a message is read first.
    PushStaged,
    /// Stash the changes but keep the staged ones in the index and the work tree, untracked
    /// files too if `untracked` (`z x`); a message is read first.
    PushKeepIndex { untracked: bool },
    /// The message the prompt a push opened read, empty for git's own.
    Message(String),
    /// Apply the stash at point, keeping it (`z a`).
    Apply,
    /// Apply the stash at point and drop it (`z p`).
    Pop,
    /// Drop the stash at point, after a question (`z k`).
    Drop,
    /// The stash the prompt one of the others opened read, as `stash@{N}`.
    Picked(String),
    /// What the question before dropping asked about, after the person's `y`.
    Confirmed,
}

/// What the tag menu's head asks, or what a prompt or a question it opened gave back (ADR
/// 0127, step 3c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagAction {
    /// Delete a local tag read in a prompt, after a question (`t k`).
    Delete,
    /// Push a tag read in a prompt to a remote, after a question (`t p`).
    Push,
    /// Delete a tag read in a prompt from a remote, after a question (`t K`).
    DeleteRemote,
    /// The tag the prompt one of the others opened read.
    Picked(String),
    /// The remote the prompt a push or a remote's delete opened read.
    Remote(String),
    /// What the question before it asked about, after the person's `y`.
    Confirmed,
}

/// What the branch menu's head asks, or what a prompt or a question it opened gave back (ADR
/// 0127, step 3b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchAction {
    /// Check out a branch read in a prompt, local or a remote's (`b b`).
    Checkout,
    /// Make a branch at a revision and name read in prompts, checking it out if `checkout`
    /// (`b c`, `b n`).
    Create { checkout: bool },
    /// Rename a branch read in a prompt (`b m`).
    Rename,
    /// Delete a branch read in a prompt, asking first if it is not merged (`b k`).
    Delete,
    /// Merge a branch read in a prompt into the one checked out, after a question: with a
    /// merge commit (`m m`), or staging its changes without one if `squash` (`m s`).
    Merge { squash: bool },
    /// The branch or revision the prompt one of the others opened read.
    Picked(String),
    /// The new name the prompt one of the others opened read.
    Named(String),
    /// What the question before a forced delete asked about, after the person's `y`.
    Confirmed,
}

/// Which commits a graph shows (ADR 0127, step 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphScope {
    /// The branch checked out, or `HEAD` (`l l`, `C-x v l`).
    Current,
    /// Every branch, remote branch and tag (`l a`).
    All,
    /// A ref read in a prompt over the branches, `HEAD` first (`l o`).
    Pick,
    /// What that prompt read: a ref it listed, or any revision typed.
    Named(String),
}

/// Which text of a file an annotation shows (ADR 0209).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlameTarget {
    /// The buffer's text as it is now, unsaved edits too, which git annotates from `HEAD`: a
    /// line no commit has is uncommitted (`C-x v g`).
    Buffer,
    /// The file as the revision named holds it (`C-u C-x v g`).
    Revision(String),
}

/// What a key asks of an annotation's line, or of the whole annotation (ADR 0209).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlameAct {
    /// Read it again (`g`).
    Refresh,
    /// Go to the line in the file's buffer (`RET`).
    Visit,
    /// Show or hide the columns before each line's text (`v`).
    ToggleColumns,
    /// Annotate the revision of the file `by` steps after the one shown, following its
    /// renames: `n` one later, `p` (a negative `by`) one earlier, a prefix argument as many
    /// (step 2).
    Step { by: isize },
    /// Annotate the revision before the line's commit that held its lines (`a`).
    PreviousToLine,
    /// Annotate the revision of the line's commit (`j`).
    RevisionAtLine,
    /// Annotate the buffer's text again, as `C-x v g` does (`w`).
    Working,
    /// Show the line's commit in the repository's graph (`L`).
    Log,
    /// Show the file's log from the line's commit, following its renames (`l`).
    FileLog,
    /// Review the line's commit, only the file shown (`d`, `=`).
    Diff,
    /// Review the line's commit, all its files (`D`).
    ChangesetDiff,
    /// Show the file as the line's commit holds it, read-only, at the line (`f`, step 3).
    FindRevision,
}

/// What a key asks of the commit on a graph's line, or of the whole graph (ADR 0127, step 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphAct {
    /// Review the commit, read-only (`RET`).
    Review,
    /// Copy its full id (`w`).
    CopyId,
    /// Read the graph again (`g`).
    Refresh,
    /// Mark or unmark the commit, for a range or a cherry-pick (`m`, step 4b).
    Mark,
    /// Check out the branch whose label is on the line, or the commit, detached (`c`).
    Checkout,
    /// Make a branch at the commit, its name read in a prompt (`b`).
    Branch,
    /// Make a tag at the commit, its name read in a prompt (`t`), annotated with a message
    /// read after it if `annotated` (`C-u t`).
    Tag { annotated: bool },
    /// Cherry-pick the commit, or the marked ones, oldest first, after a question (`C`).
    CherryPick,
    /// Revert the commit after a question (`V`).
    Revert,
    /// What the question one of the others asked asked about, after the person's `y`.
    Confirmed,
}

/// What a key asks of a pull request's buffer, or of a list of them, at a line (ADR 0127, step
/// 5a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrAct {
    /// Read it again (`g`).
    Refresh,
    /// Visit what the line names: a review thread's file at its line, a check's address in the
    /// echo area, or, in a list, the pull request (`RET`).
    Visit,
    /// Open the pull request in the browser, after the echo area shows its address (`o`).
    Open,
    /// Copy the address the line names, or the pull request's (`w`).
    CopyLink,
    /// Review the pull request, or the one the line names in a list, as ADR 0122's pull
    /// request scope (`r`, ADR 0122, step 12b).
    Review,
    /// Send the check on the line to an agent session, through `*review message*` (`x`, ADR
    /// 0127, step 6b).
    SendCheck,
    /// Send every failing check (`X`).
    SendFailing,
    /// Send the review thread on the line (`c`).
    SendThread,
    /// Send every unresolved review thread (`C`).
    SendUnresolved,
}

/// What a key asks of an issue's buffer, or of a list of them, at a line (ADR 0127, step 5b-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueAct {
    /// Read it again (`g`).
    Refresh,
    /// In a list, show the issue on the line (`RET`).
    Visit,
    /// Open the issue in the browser, after the echo area shows its address (`o`).
    Open,
    /// Copy the issue's address (`y`).
    CopyLink,
    /// Start a worktree session from the issue, its brief made from it (`w`).
    StartWorktree,
}

/// How `N m` merges a pull request (ADR 0127, step 5a): `gh pr merge`'s `--squash`, `--merge`
/// or `--rebase`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeMethod {
    Squash,
    Merge,
    Rebase,
}

/// What a command asks of the host for git (ADR 0127).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitRequest {
    /// Show the status buffer of `project` in the selected window, read again: `C-x g`.
    Status { project: ProjectId },
    /// Read the status again: `g`.
    Refresh { buffer: BufferId },
    /// Show or hide what the heading at or above `line` holds: a file's hunks, or a section's
    /// rows (`TAB`).
    Toggle { buffer: BufferId, line: usize },
    /// Stage what each of `lines` is on (`s`).
    Stage {
        buffer: BufferId,
        lines: Vec<GitLines>,
    },
    /// Unstage what each of `lines` is on (`u`).
    Unstage {
        buffer: BufferId,
        lines: Vec<GitLines>,
    },
    /// Stage every unstaged change shown (`S`), and with `untracked` every untracked file listed
    /// (`C-u S`).
    StageAll { buffer: BufferId, untracked: bool },
    /// Unstage every staged change shown (`U`).
    UnstageAll { buffer: BufferId },
    /// Visit the file `line` is about, at the line of the file it shows, if any (`RET`).
    Visit {
        buffer: BufferId,
        line: usize,
        column: usize,
    },
    /// Review what `line` of the status `buffer` is in (`d`): its commit, the unstaged or the
    /// staged changes, else every uncommitted one.
    Review { buffer: BufferId, line: usize },
    /// Make the commit `kind` in the repository of the status `buffer`, with `switches` (the
    /// commit menu's heads); a fixup or a squash is for the commit on `line`, point's.
    Commit {
        buffer: BufferId,
        kind: CommitKind,
        switches: CommitSwitches,
        line: usize,
    },
    /// Commit with the message `buffer` holds (`C-c C-c`).
    CommitFinish { buffer: BufferId },
    /// Drop the commit's message `buffer`, keeping its text for `M-p` (`C-c C-k`).
    CommitCancel { buffer: BufferId },
    /// Put an older (`M-p`) or a newer (`M-n`) message of those kept in `buffer`, a commit's
    /// message.
    CommitRing { buffer: BufferId, older: bool },
    /// Show the log of git's runs in the repository of `buffer`, a status (`$`).
    ShowLog { buffer: BufferId },
    /// Stop what git runs in the repository of `buffer`, a status or its log (`C-g`, `k`).
    Stop { buffer: BufferId },
    /// Discard what each of `lines` is on in the status `buffer` (`k`), after the person's
    /// `y` to the question it asks (`confirmed`), keeping a copy first (step 1c).
    Discard {
        buffer: BufferId,
        lines: Vec<GitLines>,
        confirmed: bool,
    },
    /// Write back the copy at `line` of the list of what discards kept, `buffer` (`RET`), after
    /// the person's `y` (`confirmed`).
    RestoreDiscarded {
        buffer: BufferId,
        line: usize,
        confirmed: bool,
    },
    /// Show what discards kept in the repository of `buffer`: a status, that list, or a
    /// buffer of the project (`M-x git-discarded`, `g` in the list).
    ShowDiscarded { buffer: BufferId },
    /// Take away the index's lock oso noted in the repository of `buffer`, a status, its log or
    /// a buffer of the project, after the person's `y` (`confirmed`), if it is still the file
    /// noted (`M-x git-remove-stale-lock`, ADR 0168).
    RemoveLock { buffer: BufferId, confirmed: bool },
    /// Ask the agent session of the repository's worktree for a draft of the commit's message
    /// `buffer`, which it gives back with the session tool `draft_set` (`C-c C-d`, step 6a).
    DraftMessage { buffer: BufferId },
    /// Ask the agent session of the repository's worktree to fix what made its last commit
    /// fail, from `buffer`, that commit's message or the log (`C-c C-f`, `F`, step 6a).
    FixWithAgent { buffer: BufferId },
    /// Push the branch checked out in the repository of the status `buffer` to `target`, with
    /// `switches` (the push menu's heads, step 2).
    Push {
        buffer: BufferId,
        target: PushTarget,
        switches: PushSwitches,
    },
    /// Pull `from` into the branch checked out, as `how` says (`F u`, step 2; the switches
    /// from step 3a; `F p` and `F e` from ADR 0225).
    Pull {
        buffer: BufferId,
        how: PullHow,
        from: PullFrom,
    },
    /// Fetch from `from`, pruning what the remote deleted (`f u`, `f a`, step 2).
    Fetch { buffer: BufferId, from: FetchFrom },
    /// Go on with the merge, rebase, pick, revert or `git am` stopped in the repository of the
    /// status `buffer` (`C-c C-c`, step 3a).
    Continue { buffer: BufferId },
    /// Skip the commit the rebase, pick, revert or `git am` stopped at, after the person's `y`
    /// to the question it asks (`confirmed`) (`C-c C-s`, step 3a).
    Skip { buffer: BufferId, confirmed: bool },
    /// Abort what is stopped, after the person's `y` to the question it asks (`confirmed`)
    /// (`C-c C-k`, step 3a).
    Abort { buffer: BufferId, confirmed: bool },
    /// What the stash menu's head `action` asks in the repository of the status `buffer`, for
    /// the stash on `line`, point's (step 3b).
    Stash {
        buffer: BufferId,
        action: StashAction,
        line: usize,
    },
    /// What the branch menu's head `action` asks in the repository of the status `buffer`
    /// (step 3b).
    Branch {
        buffer: BufferId,
        action: BranchAction,
    },
    /// What the tag menu's head `action` asks in the repository of the status `buffer` (step
    /// 3c).
    Tag { buffer: BufferId, action: TagAction },
    /// Show the graph of `project`'s commits that `scope` names, in its graph buffer (step 4).
    Graph {
        project: ProjectId,
        scope: GraphScope,
    },
    /// Show every ref in the graph `buffer`, or the branch checked out again (`a`).
    GraphToggle { buffer: BufferId },
    /// What `act` asks of the commit on `line` of the graph `buffer`.
    GraphAct {
        buffer: BufferId,
        act: GraphAct,
        line: usize,
    },
    /// What a prompt a graph's act opened read, over the graph `buffer` (step 4b).
    GraphAnswer { buffer: BufferId, text: String },
    /// Annotate the file the buffer `buffer` visits, each line with the commit that last
    /// changed it, as `target` says, in the file's annotation (`C-x v g`, ADR 0209).
    Blame {
        buffer: BufferId,
        target: BlameTarget,
    },
    /// What `act` asks of the line `line` of the annotation `buffer`.
    BlameAct {
        buffer: BufferId,
        act: BlameAct,
        line: usize,
    },
    /// Show the pull request of `project`'s branch checked out, or the one numbered `number`,
    /// in `*pr: #N*`, at its checks if `checks` (`N v`, `N k`; step 5a).
    PrView {
        project: ProjectId,
        number: Option<u64>,
        checks: bool,
    },
    /// Show `project`'s repository's open pull requests (`N l`).
    PrList { project: ProjectId },
    /// Open the pull request of `project`'s branch in the browser, after the echo area shows
    /// its address (`N o`).
    PrOpen { project: ProjectId },
    /// What `act` asks of `line` of the pull request's buffer, or list of them, `buffer`.
    PrAct {
        buffer: BufferId,
        act: PrAct,
        line: usize,
    },
    /// Write a pull request for `project`'s branch checked out, a draft if `draft`, into the
    /// remote's default branch, or into a base read in a prompt first if `ask_base` (`N c`,
    /// `N c - b`).
    PrCreate {
        project: ProjectId,
        draft: bool,
        ask_base: bool,
    },
    /// The base `N c - b`'s prompt read for `project`'s pull request: the host joins it to the
    /// switches `N c` had.
    PrCreateBase { project: ProjectId, base: String },
    /// Make the pull request the message `buffer` holds (`C-c C-c`).
    PrCreateFinish { buffer: BufferId },
    /// Drop the pull request's message `buffer`, keeping its text for `M-p` (`C-c C-k`).
    PrCreateCancel { buffer: BufferId },
    /// Show an earlier message in `buffer`, or a later one (`M-p`, `M-n`).
    PrRing { buffer: BufferId, older: bool },
    /// Merge the pull request of `project`'s branch as `method`, deleting its branch on the
    /// remote if `delete_branch`, after a question (`N m`).
    PrMerge {
        project: ProjectId,
        method: MergeMethod,
        delete_branch: bool,
    },
    /// The `y` to a pull request's question: to push first, or to merge.
    PrConfirmed,
    /// Show `project`'s repository's open issues (`C-x v i`, `N i`; step 5b-1).
    IssueList { project: ProjectId },
    /// What `act` asks of `line` of the issue's buffer, or list of them, `buffer`.
    IssueAct {
        buffer: BufferId,
        act: IssueAct,
        line: usize,
    },
}
