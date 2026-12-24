//! Git status buffers (ADR 0127): each one's record, the text the host builds for it off the UI
//! thread, and what commands ask of the host for them.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host runs git on its workers and hands each status text in whole.
//!
//! - A status buffer is an internal, read-only buffer in `GitStatus` mode that does not wrap,
//!   one for each project, `*git: NAME*`. As magit's are, and as a directory's listing is, it is
//!   listed by `C-x b` and killed by `C-x k`.
//! - Its text comes whole, with its display map, and goes in at O(1), as a file's load does.
//! - What a line names (a section, a file, a hunk) is the host's: the editor keeps only the
//!   outline, the line and depth of each heading, which the commands that move between headings
//!   read, and a command sends the lines it means. A status's sections, of depth 0, are its
//!   titles, drawn at the scale (ADR 0354, step 8).
//! - A status is named as given, told apart from another buffer of that name by `<2>`, `<3>`…
//! - A commit's message is the person's to write, in a buffer of [`Mode::GitCommit`]; what the
//!   commit menu's head asks for comes to the host with the switches that were on (step 1b).
//! - What git's long runs wrote is a log of [`Mode::GitLog`], which the host adds to at its
//!   end and which keeps the last [`MAX_GIT_LOG`] bytes, in whole lines. The host notes while
//!   git runs, so that quitting names it.
//! - A repository's commits show as a graph, an internal buffer of [`Mode::GitGraph`] that the
//!   host fills as a status, one per project, `*graph: NAME*` (step 4). Its record keeps the
//!   filters its commits are read with, [`GraphFilters`], which its commands set and the host
//!   reads (step 4c).
//! - A pull request shows in an internal buffer of [`Mode::GitPr`], `*pr: #N*` or `*pr: NAME*`
//!   for the branch's, and a repository's open ones in one of [`Mode::GitPrList`], which the host
//!   fills as a status (step 5a). A pull request's title and body are the person's to write, in
//!   a buffer of [`Mode::GitPrMessage`]. A repository's open issues show in one of
//!   [`Mode::GitIssueList`] and an issue in one of [`Mode::GitIssue`], filled as a status
//!   (step 5b-1).

use super::Editor;
use crate::buffer::{Buffer, BufferId, Mode};
use crate::load::LoadSnapshot;
use crate::project::ProjectId;
use crate::selection::SelectionSet;
use crate::syntax::Highlights;
use crate::window::WindowId;

mod request;

pub use request::*;

/// The lines one selection covers in a status buffer: from `first` to `last`, both included,
/// and whether it is a region, which means its lines, or a cursor, which means what it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GitLines {
    pub first: usize,
    pub last: usize,
    pub region: bool,
}

/// A heading of a status buffer's outline: a section's, a file's or a hunk's, at `line`, with
/// its depth, 0 for a section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GitHeading {
    pub line: usize,
    pub depth: u8,
}

/// The most bytes a log of git's runs keeps (ADR 0127): older lines go first.
pub const MAX_GIT_LOG: usize = 4 * 1024 * 1024;

/// A status buffer's record, a graph buffer's (step 4), or a pull request's or a list's (step
/// 5a): which it is, its buffer's mode says.
#[derive(Debug)]
struct Status {
    project: ProjectId,
    outline: Vec<GitHeading>,
    /// A graph's filters; always empty for another kind.
    filters: GraphFilters,
}

/// What a graph's commits are filtered by (ADR 0127, step 4c): each text as the person gave it,
/// which the host checks again before git sees it, and each switch. Empty, it shows every
/// commit of its scope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphFilters {
    /// A pattern a commit's message matches (`--grep`).
    pub message: Option<String>,
    /// Only the commits whose message does not match (`--invert-grep`).
    pub invert: bool,
    /// A pattern a commit's author matches (`--author`).
    pub author: Option<String>,
    /// A string whose count of occurrences the commit changes (`-S`).
    pub pickaxe: Option<String>,
    /// A pattern a line the commit adds or removes matches (`-G`).
    pub diff: Option<String>,
    /// A date, `YYYY-MM-DD`, or `N days ago` and the like, the commits are no older than.
    pub since: Option<String>,
    /// One the commits are no newer than.
    pub until: Option<String>,
    /// Only the commits with at most one parent.
    pub no_merges: bool,
    /// Its patterns and string match whatever the letters' case.
    pub ignore_case: bool,
}

impl GraphFilters {
    /// Whether none is set.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// The status buffers and what commands asked for them.
#[derive(Debug, Default)]
pub(super) struct Statuses {
    records: Vec<(BufferId, Status)>,
    requests: Vec<GitRequest>,
    /// The logs of the repositories git runs in now.
    running: Vec<BufferId>,
}

/// What [`Editor::set_git_text`] puts in beside the text.
#[derive(Debug)]
pub struct GitShown {
    /// The highlights, built with the text, covering it whole.
    pub highlights: Highlights,
    pub outline: Vec<GitHeading>,
    /// The line a window's cursor goes to unless `lines` says.
    pub line: usize,
    /// The line each window's cursor goes to.
    pub lines: Vec<(WindowId, usize)>,
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_git(&mut self, request: GitRequest) {
        self.git.requests.push(request);
    }

    /// What commands asked of the host for git, oldest first.
    pub fn take_git_requests(&mut self) -> Vec<GitRequest> {
        std::mem::take(&mut self.git.requests)
    }

    /// Adds an empty status buffer for `project`, named `name`, shown in no window yet, which
    /// does not wrap.
    pub fn add_git_status(&mut self, project: ProjectId, name: impl Into<String>) -> BufferId {
        self.add_git_buffer(project, name.into(), Mode::GitStatus)
    }

    /// Adds an empty graph buffer for `project`, named `name`, shown in no window yet, which
    /// does not wrap (step 4).
    pub fn add_git_graph(&mut self, project: ProjectId, name: impl Into<String>) -> BufferId {
        self.add_git_buffer(project, name.into(), Mode::GitGraph)
    }

    /// The project of the graph buffer `buffer`, if it is one and is still there.
    pub fn git_graph_of(&self, buffer: BufferId) -> Option<ProjectId> {
        is_git_graph(self.buffer(buffer)?).then_some(())?;
        self.git_record(buffer).map(|status| status.project)
    }

    /// The filters of the graph buffer `buffer`, if it is one and is still there (step 4c).
    pub fn git_graph_filters(&self, buffer: BufferId) -> Option<&GraphFilters> {
        is_git_graph(self.buffer(buffer)?).then_some(())?;
        self.git_record(buffer).map(|status| &status.filters)
    }

    /// Sets the filters of the graph buffer `buffer`; `false` if it is no graph. The host reads
    /// them at the graph's next read.
    pub fn set_git_graph_filters(&mut self, buffer: BufferId, filters: GraphFilters) -> bool {
        if !self.buffer(buffer).is_some_and(is_git_graph) {
            return false;
        }
        let record = (self.git.records.iter_mut()).find(|(of, _)| *of == buffer);
        record.is_some_and(|(_, status)| {
            status.filters = filters;
            true
        })
    }

    /// Adds an empty annotation of a file of `project`, named `name`, shown in no window yet,
    /// which does not wrap (ADR 0209). The host keeps which file it is of.
    pub fn add_git_blame(&mut self, project: ProjectId, name: impl Into<String>) -> BufferId {
        self.add_git_buffer(project, name.into(), Mode::GitBlame)
    }

    /// The project of the annotation `buffer`, if it is one and is still there.
    pub fn git_blame_of(&self, buffer: BufferId) -> Option<ProjectId> {
        is_git_blame(self.buffer(buffer)?).then_some(())?;
        self.git_record(buffer).map(|status| status.project)
    }

    /// The graph buffer of `project`, if one is open.
    pub fn git_graph_buffer(&self, project: ProjectId) -> Option<BufferId> {
        (self.git.records.iter())
            .filter(|(id, _)| self.buffer(*id).is_some_and(is_git_graph))
            .find(|(_, status)| status.project == project)
            .map(|(id, _)| *id)
    }

    /// Adds an empty pull request's buffer for `project`, named `name`, shown in no window
    /// yet, which does not wrap (step 5a).
    pub fn add_git_pr(&mut self, project: ProjectId, name: impl Into<String>) -> BufferId {
        self.add_git_buffer(project, name.into(), Mode::GitPr)
    }

    /// Adds an empty list of a repository's pull requests for `project`, named `name`, as
    /// [`Editor::add_git_pr`] does (step 5a).
    pub fn add_git_pr_list(&mut self, project: ProjectId, name: impl Into<String>) -> BufferId {
        self.add_git_buffer(project, name.into(), Mode::GitPrList)
    }

    /// Adds an empty issue's buffer for `project`, named `name`, shown in no window yet, which
    /// does not wrap (step 5b-1).
    pub fn add_git_issue(&mut self, project: ProjectId, name: impl Into<String>) -> BufferId {
        self.add_git_buffer(project, name.into(), Mode::GitIssue)
    }

    /// Adds an empty list of a repository's issues for `project`, named `name`, as
    /// [`Editor::add_git_issue`] does (step 5b-1).
    pub fn add_git_issue_list(&mut self, project: ProjectId, name: impl Into<String>) -> BufferId {
        self.add_git_buffer(project, name.into(), Mode::GitIssueList)
    }

    /// The project of the issue's buffer, or list of them, `buffer`, if it is one and is still
    /// there (step 5b-1).
    pub fn git_issue_of(&self, buffer: BufferId) -> Option<ProjectId> {
        is_git_issue(self.buffer(buffer)?).then_some(())?;
        self.git_record(buffer).map(|status| status.project)
    }

    /// The project of the pull request's buffer, or list of them, `buffer`, if it is one and is
    /// still there.
    pub fn git_pr_of(&self, buffer: BufferId) -> Option<ProjectId> {
        is_git_pr(self.buffer(buffer)?).then_some(())?;
        self.git_record(buffer).map(|status| status.project)
    }

    /// Adds an internal buffer of `mode` for `project`, named `name`, told apart from another of
    /// that name by `<2>`, `<3>`…, which does not wrap, and its record.
    fn add_git_buffer(&mut self, project: ProjectId, name: String, mode: Mode) -> BufferId {
        let mut unique = name.clone();
        let mut n = 1;
        while self.buffer_named(&unique).is_some() {
            n += 1;
            unique = format!("{name}<{n}>");
        }
        let id = self.add_internal_buffer(unique, mode);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_wraps(false);
        }
        let (outline, filters) = (Vec::new(), GraphFilters::default());
        (self.git.records).push((
            id,
            Status {
                project,
                outline,
                filters,
            },
        ));
        id
    }

    /// The project of the status buffer `buffer`, if it is one and is still there.
    pub fn git_status_of(&self, buffer: BufferId) -> Option<ProjectId> {
        is_git_status(self.buffer(buffer)?).then_some(())?;
        self.git_record(buffer).map(|status| status.project)
    }

    /// The status buffer of `project`, if one is open.
    pub fn git_status_buffer(&self, project: ProjectId) -> Option<BufferId> {
        self.git_statuses()
            .find(|(_, of)| *of == project)
            .map(|(id, _)| id)
    }

    /// Every status buffer still there, with its project.
    pub fn git_statuses(&self) -> impl Iterator<Item = (BufferId, ProjectId)> {
        (self.git.records.iter())
            .filter(|(id, _)| self.buffer(*id).is_some_and(is_git_status))
            .map(|(id, status)| (*id, status.project))
    }

    /// The headings of the status buffer `buffer`, in order: empty for any other buffer.
    pub fn git_outline(&self, buffer: BufferId) -> &[GitHeading] {
        self.git_record(buffer)
            .map_or(&[], |status| status.outline.as_slice())
    }

    /// Each window's id and the buffer line its cursor is on, for the windows that show the
    /// status buffer `id`, so that the host can tell what each is on before it puts in a new
    /// text.
    pub fn git_points(&self, id: BufferId) -> Vec<(WindowId, usize)> {
        self.cursor_rows(id)
    }

    /// Puts in the whole text of the status buffer `id`, or of a graph buffer or an annotation, built off the UI
    /// thread, with its
    /// outline and highlights. O(1) for the text: each window that shows it has its cursor at
    /// the start of the line `lines` gives for it, else of `line`, and a window that will come
    /// back to it at `line` too. No undo. The host keeps the highlights given back, which the
    /// new ones replaced or which did not fit, to free them off the UI thread.
    pub fn set_git_text(
        &mut self,
        id: BufferId,
        text: LoadSnapshot,
        shown: GitShown,
    ) -> Option<Highlights> {
        let GitShown {
            highlights,
            outline,
            line,
            lines,
        } = shown;
        if self.git_record(id).is_none() {
            return Some(highlights);
        }
        let fits = |buffer: &&mut Buffer| {
            is_git_status(buffer)
                || is_git_graph(buffer)
                || is_git_blame(buffer)
                || is_git_pr(buffer)
                || is_git_issue(buffer)
        };
        let Some(buffer) = self.buffer_mut(id).filter(fits) else {
            return Some(highlights);
        };
        // Taken first, as the load would drop them here, on the UI thread.
        let old = buffer.take_generated_highlights();
        buffer.apply_load(text);
        // Before the windows take the text below, so that they lay it out once.
        if is_git_status(buffer) {
            let sections = outline.iter().filter(|heading| heading.depth == 0);
            buffer.set_titles(sections.map(|heading| heading.line));
        }
        let refused = if buffer.text().len() == highlights.len() {
            buffer.set_generated_highlights(highlights).or(old)
        } else {
            Some(highlights)
        };
        let Some(buffer) = self.buffer(id) else {
            return refused;
        };
        let text = buffer.text();
        let start_of = |line: usize| text.line_start(line.min(text.max_point().row));
        let default = start_of(line);
        let placed: Vec<(WindowId, usize)> = lines
            .iter()
            .map(|(window, line)| (*window, start_of(*line)))
            .collect();
        for window in &mut self.windows {
            if let Some(place) = window.places_mut().get_mut(id) {
                place.selections = SelectionSet::new(default);
            }
            if window.buffer() != id {
                continue;
            }
            let at = placed
                .iter()
                .find(|(shown, _)| *shown == window.id())
                .map_or(default, |(_, at)| *at);
            window.selections = SelectionSet::new(at);
        }
        if let Some((_, status)) = self.git.records.iter_mut().find(|(of, _)| *of == id) {
            status.outline = outline;
        }
        self.loaded(id);
        if self.window().buffer() == id {
            self.follow_cursor();
        }
        refused
    }

    /// Puts in `highlights` for the text of the status buffer `id`, which did not change, as
    /// when its hunks' syntax colours came (ADR 0127, step 1d). O(1); the text, points and
    /// outline stay. Returns the highlights replaced, or `highlights` themselves, changing
    /// nothing, for another buffer or when they do not cover its text, for the host to free
    /// off the UI thread.
    pub fn set_git_highlights(
        &mut self,
        id: BufferId,
        highlights: Highlights,
    ) -> Option<Highlights> {
        let fits =
            |buffer: &&mut Buffer| is_git_status(buffer) && buffer.text().len() == highlights.len();
        let Some(buffer) = self.buffer_mut(id).filter(fits) else {
            return Some(highlights);
        };
        let old = buffer.take_generated_highlights();
        buffer.set_generated_highlights(highlights).or(old)
    }

    /// Adds `text` at the end of the log of git's runs `id`, an internal buffer of
    /// [`Mode::GitLog`], taking out the oldest lines past [`MAX_GIT_LOG`] bytes. Cursors at the
    /// end stay at the end. Nothing happens to another buffer.
    pub fn append_git_log(&mut self, id: BufferId, text: &str) {
        let Some(buffer) = self.buffer(id) else {
            return;
        };
        if !is_git_log(buffer) {
            return;
        }
        self.append_keeping_last(id, text, MAX_GIT_LOG);
    }

    /// Adds `text` at the end of the internal buffer `id`, taking out the oldest lines past
    /// `max` bytes, as a log keeps its end: git's (ADR 0127) and a shell command's (ADR 0261).
    /// Cursors at the end stay at the end.
    pub(super) fn append_keeping_last(&mut self, id: BufferId, text: &str, max: usize) {
        let Some(buffer) = self.buffer(id) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let rope = buffer.text();
        let len = rope.len();
        // A text past the whole keeps its last lines alone.
        let text = if text.len() > max {
            let from = text.ceil_char_boundary(text.len() - max);
            let from = text[from..].find('\n').map_or(from, |at| from + at + 1);
            &text[from..]
        } else {
            text
        };
        let over = (len + text.len()).saturating_sub(max);
        let oldest = if over == 0 {
            0
        } else if over >= len {
            len
        } else {
            let row = rope.offset_to_point(over).row;
            let start = rope.line_start(row);
            if start == over {
                start
            } else {
                rope.line_start(row + 1).max(over)
            }
        };
        self.trim_and_append(id, oldest, text);
    }

    /// Notes whether git runs in the repository whose log is `log` (ADR 0127): `C-x C-c` names
    /// it, and quitting when idle waits for it.
    pub fn set_git_running(&mut self, log: BufferId, running: bool) {
        self.git.running.retain(|id| *id != log);
        if running {
            self.git.running.push(log);
        }
    }

    /// The logs of the repositories git runs in now, still there, in the order the runs began.
    pub fn git_runs(&self) -> impl Iterator<Item = BufferId> + '_ {
        (self.git.running.iter().copied()).filter(|id| self.buffer(*id).is_some())
    }

    /// Drops the record of the status buffer `id`, as its buffer goes.
    pub(super) fn forget_git_status(&mut self, id: BufferId) {
        self.git.records.retain(|(of, _)| *of != id);
    }

    fn git_record(&self, id: BufferId) -> Option<&Status> {
        (self.git.records.iter())
            .find(|(of, _)| *of == id)
            .map(|(_, status)| status)
    }
}

/// Whether `buffer` is a status buffer.
pub(super) fn is_git_status(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.mode() == Mode::GitStatus
}

/// Whether `buffer` is a graph buffer (step 4).
pub(super) fn is_git_graph(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.mode() == Mode::GitGraph
}

/// Whether `buffer` is an annotation (ADR 0209).
pub(super) fn is_git_blame(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.mode() == Mode::GitBlame
}

/// Whether `buffer` is a pull request's buffer or a list of them (step 5a).
pub(super) fn is_git_pr(buffer: &Buffer) -> bool {
    buffer.is_internal() && matches!(buffer.mode(), Mode::GitPr | Mode::GitPrList)
}

/// Whether `buffer` is an issue's buffer or a list of them (step 5b-1).
pub(super) fn is_git_issue(buffer: &Buffer) -> bool {
    buffer.is_internal() && matches!(buffer.mode(), Mode::GitIssue | Mode::GitIssueList)
}

/// Whether `buffer` is a log of git's runs, which `C-x b` lists and `C-x k` kills as a status.
pub(super) fn is_git_log(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.mode() == Mode::GitLog
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod titles_tests;
