//! The projects `project-switch-project` reads one of (ADR 0197): the prompt that lists them,
//! the scan the host runs for it, and the rows the scan sends, added to the list as they come.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or I/O; the host finds the
//! projects and hands over its rows.
//!
//! The prompt opens with the rows the host keeps for its list, in the order given, the current
//! buffer's project last, so that `RET` at once goes to the project before, as `C-x b RET`
//! goes to the buffer before. Rows a scan finds go before that last one, in the order they
//! come, each text once. The count shows `…` until the scan ends, and `+` if it stopped at its
//! limit. Closing the prompt, or a newer one, moves the scan's generation on, and the scan
//! stops at its next directory.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::Editor;
use super::completion::CompletionStyle;
use super::walks::WalkEnd;
use crate::complete::Candidate;
use crate::complete::path::typed_form;
use crate::minibuffer::{PromptError, PromptId};

/// A scan for projects the host should start, as `C-c p p` opens (ADR 0197). `Debug` gives
/// its generation only.
#[derive(Clone)]
pub struct ProjectScanRequest {
    /// The list it is for, which [`Editor::projects_scanned`] is given back.
    pub generation: u64,
    /// The live list's generation: the scan stops at its next directory once this has moved
    /// past [`ProjectScanRequest::generation`].
    pub live: Arc<AtomicU64>,
}

impl fmt::Debug for ProjectScanRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectScanRequest")
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

/// What the prompt that lists projects keeps beside its candidates.
#[derive(Default)]
pub(super) struct ProjectList {
    prompt: Option<PromptId>,
    /// The generation of this list's scan.
    generation: u64,
    /// The newest list's generation, shared with each scan, which stops once it moves on.
    live: Arc<AtomicU64>,
    /// The scan to start, until the host takes it.
    request: Option<ProjectScanRequest>,
    /// The scan has not ended.
    scanning: bool,
    /// The scan stopped at its limit.
    cut: bool,
    /// The texts listed, so that each shows once, and the index of each one's item.
    listed: HashMap<Box<str>, usize>,
    /// The current buffer's project, as its row says, which stays last.
    current: Option<Box<str>>,
    /// Whether the current project's row is in the list yet.
    current_listed: bool,
}

impl Editor {
    /// Opens a prompt that says `prompt` and lists projects, kept in the history `history`:
    /// the rows the host keeps for `list` ([`Editor::set_listed`]), in their order, each text
    /// once, the current buffer's project last; and asks the host to scan for more
    /// ([`Editor::take_project_scan`]), whose rows [`Editor::projects_scanned`] adds. Its
    /// count shows `…` until the scan ends. A scan for a list before stops at its next
    /// directory.
    ///
    /// # Errors
    ///
    /// [`PromptError::TooDeep`] with as many prompts open as may be, and
    /// [`PromptError::Invalid`] while a list of projects is open already, which keeps its own.
    /// Nothing changes.
    pub fn open_project_list(
        &mut self,
        list: &'static str,
        prompt: &'static str,
        history: &'static str,
    ) -> Result<PromptId, PromptError> {
        if self.project_list.prompt.is_some() {
            return Err(PromptError::Invalid);
        }
        let current = self.current_project_row();
        let mut listed: HashMap<Box<str>, usize> = HashMap::new();
        let mut rows: Vec<Candidate> = Vec::new();
        let mut last = None;
        for row in self.listed_candidates(list).iter() {
            if listed.contains_key(row.text()) {
                continue;
            }
            if current.as_deref() == Some(row.text()) {
                last = Some(row.duplicate());
            } else {
                listed.insert(row.text().into(), rows.len());
                rows.push(row.duplicate());
            }
        }
        if let Some(last) = &last {
            listed.insert(last.text().into(), rows.len());
        }
        let current_listed = last.is_some();
        rows.extend(last);
        let style = CompletionStyle {
            given_order: true,
            ..CompletionStyle::default()
        };
        let id = self.open_completion_as(prompt, history, rows.into(), style)?;
        let live = Arc::clone(&self.project_list.live);
        let generation = live.fetch_add(1, Ordering::Relaxed) + 1;
        self.project_list = ProjectList {
            prompt: Some(id),
            generation,
            request: Some(ProjectScanRequest {
                generation,
                live: Arc::clone(&live),
            }),
            live,
            scanning: true,
            cut: false,
            listed,
            current,
            current_listed,
        };
        self.relayout_prompt();
        Ok(id)
    }

    /// The scan the host should start, once.
    pub fn take_project_scan(&mut self) -> Option<ProjectScanRequest> {
        self.project_list.request.take()
    }

    /// Takes in rows the scan `generation` found and, with `end`, that it ended. A row whose
    /// text is listed already gives that row its annotation, as whether a buffer visits the
    /// project may have changed; the others go before the current project's row, in the order
    /// given, matched on their own, and the selected row stays selected. The current project's
    /// own row, found, goes last. Rows of a scan that is not the newest list's, or whose prompt
    /// has closed, are dropped.
    pub fn projects_scanned(
        &mut self,
        generation: u64,
        rows: Vec<Candidate>,
        end: Option<WalkEnd>,
    ) {
        let list = &mut self.project_list;
        if list.prompt.is_none() || generation != list.generation {
            return;
        }
        if let Some(end) = end {
            list.scanning = false;
            list.cut = end.cut;
        }
        let id = list.prompt;
        let prompt = self.prompts.iter_mut().find(|prompt| Some(prompt.id) == id);
        let Some((candidates, _)) = prompt.and_then(|prompt| prompt.completion.as_mut()) else {
            return;
        };
        let mut next = candidates.items().len();
        let mut added = Vec::with_capacity(rows.len());
        let mut last = None;
        for row in rows {
            if let Some(&index) = list.listed.get(row.text()) {
                let shown = candidates.items().get(index).map(Candidate::annotation);
                if shown.is_some_and(|shown| shown != row.annotation()) {
                    candidates.patch(index, row);
                }
            } else if list.current.as_deref() == Some(row.text()) {
                last = Some(row);
            } else {
                list.listed.insert(row.text().into(), next);
                next += 1;
                added.push(row);
            }
        }
        candidates.insert_before_last(added, usize::from(list.current_listed));
        if let Some(last) = last {
            list.listed.insert(last.text().into(), next);
            list.current_listed = true;
            candidates.insert_before_last([last], 0);
        }
        if self.lists_projects() {
            self.keep_selection_in_view();
            self.relayout_prompt();
        }
    }

    /// The current buffer's project's root as a row of the list says it: from the home
    /// directory as `~/`. A buffer with no file stands in its directory, as for `C-x p f` (ADR
    /// 0141), so the dired listing a switch opened at a root keeps that project last.
    fn current_project_row(&self) -> Option<Box<str>> {
        let (window, buffer) = self.current();
        let root = match buffer.project().and_then(|id| self.project(id)) {
            Some(project) => project.root().to_path_buf(),
            None if buffer.path().is_none() => self.default_directory(window.buffer()),
            None => return None,
        };
        Some(typed_form(&root, false, self.home()).into())
    }

    /// Whether the innermost prompt lists projects.
    pub(super) fn lists_projects(&self) -> bool {
        self.project_list
            .prompt
            .is_some_and(|id| self.prompts.last().is_some_and(|prompt| prompt.id == id))
    }

    /// Whether the innermost prompt lists a project's files that have not all come (ADR 0114),
    /// or projects whose scan has not ended.
    pub(super) fn projects_pending(&self) -> bool {
        self.project_files_pending() || (self.lists_projects() && self.project_list.scanning)
    }

    /// Whether the innermost prompt lists a project's files (ADR 0114) or projects, and the
    /// walk or the scan stopped at its limit.
    pub(super) fn projects_cut(&self) -> bool {
        self.project_files_cut() || (self.lists_projects() && self.project_list.cut)
    }

    /// Forgets the prompt that listed projects, once it has closed: its scan stops at its next
    /// directory.
    pub(super) fn forget_project_list(&mut self, closed: PromptId) {
        if self.project_list.prompt == Some(closed) {
            self.project_list.live.fetch_add(1, Ordering::Relaxed);
            let live = Arc::clone(&self.project_list.live);
            self.project_list = ProjectList {
                live,
                ..ProjectList::default()
            };
        }
    }
}

#[cfg(test)]
mod tests;
