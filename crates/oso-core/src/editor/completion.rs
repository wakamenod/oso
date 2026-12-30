//! Completion in a prompt: its candidates, matched again after each command, the selected
//! one, and what `TAB` and `RET` take from it (ADR 0076).
//!
//! Must not depend on: `command` or `keymap`, or the host's window.
//!
//! The candidates' order is fixed as the prompt opens, from its history unless a buffer
//! that may hold secrets is shown, as that history is then neither read nor recorded
//! (ADR 0072). What is typed is matched once a command ends, so a key that edits the
//! answer and one that moves through the candidates cost one match at most.

use std::sync::Arc;

use super::Editor;
use super::migemo::Cache;
use crate::buffer::Replacement;
use crate::complete::{Candidate, Candidates, InputFirst, MAX_INPUT_BYTES, ROWS, WORKER_PAST};
use crate::frame::completion_regions;
use crate::migemo;
use crate::minibuffer::{self, Kind, PromptError, PromptId};

pub(super) use worker::CompletionWork;

#[cfg(test)]
mod height_tests;
#[cfg(test)]
mod under_text_tests;
#[cfg(test)]
mod whole_tests;
mod worker;

/// How a prompt that completes orders its candidates, and what it takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompletionStyle {
    /// The candidates keep the order given, as buffers do, most recent first (ADR 0088),
    /// instead of ADR 0076's history, then length, then alphabetical.
    pub given_order: bool,
    /// Any text is an answer, not only a candidate's: a buffer or a file that need not exist
    /// yet (ADR 0087, ADR 0088).
    pub takes_input: bool,
    /// The float shows the selected candidate beside the list, as `C-.` does (ADR 0088).
    pub preview: bool,
    /// The window beneath the float shows the selected buffer in place of its own, as
    /// `C-x b` does, and the list takes the float's width (ADR 0232).
    pub behind: bool,
    /// With `behind`, the window beneath shows the selected row only once `C-M-n` or `C-M-p`
    /// asks for it, as consult's `preview-key` does, and it stays as the selection moves
    /// (ADR 0233, PR E).
    pub behind_on_key: bool,
}

impl Editor {
    /// Whether the innermost prompt's rows are text and no names (ADR 0354): what a search of a
    /// project or a buffer found, a kill or a past prompt, or a place with its line, as a mark's,
    /// a definition's, a reference's and a diagnostic's is.
    ///
    /// A list not named here is one of names, as most are: a new one of text that is forgotten has
    /// its selected row in bold, which hides nothing and changes no answer. The other way round, a
    /// new list would lose the look of the others with nothing to show why. No type names every
    /// kind of list, so a new one is not made to choose.
    pub fn lists_text(&self) -> bool {
        let places = self.place_list.as_ref().is_some_and(|list| {
            self.prompt()
                .is_some_and(|prompt| prompt.id() == list.prompt)
        });
        places
            || self.searches_project()
            || self.kill_list_open()
            || self.lists_xrefs()
            || self.lists_diagnostics()
    }

    /// Opens a prompt that says `label` and completes over `items`, kept in the history
    /// `history`. They show in its order first, unless a buffer that may hold secrets is
    /// shown now.
    ///
    /// # Errors
    ///
    /// [`PromptError::TooDeep`] with as many prompts open as may be. Nothing changes.
    pub fn open_completion(
        &mut self,
        label: impl Into<String>,
        history: &'static str,
        items: Arc<[Candidate]>,
    ) -> Result<PromptId, PromptError> {
        self.open_completion_as(label, history, items, CompletionStyle::default())
    }

    /// Opens a prompt that completes, as [`Editor::open_completion`] does, in `style`.
    ///
    /// # Errors
    ///
    /// As [`Editor::open_completion`].
    pub fn open_completion_as(
        &mut self,
        label: impl Into<String>,
        history: &'static str,
        items: Arc<[Candidate]>,
        style: CompletionStyle,
    ) -> Result<PromptId, PromptError> {
        let id = self.open_prompt(label, Kind::Complete { history })?;
        let records = self
            .prompts
            .last()
            .is_some_and(|prompt| !prompt.around_secret);
        let mut candidates = if style.given_order {
            Candidates::in_given_order(items)
        } else if records {
            Candidates::new(items, self.histories.entries(history))
        } else {
            Candidates::new(items, [])
        };
        if style.takes_input {
            candidates.take_input();
        }
        if style.preview {
            candidates.show_preview();
        }
        let revision = self.prompt_revision().unwrap_or_default();
        if let Some(prompt) = self.prompts.last_mut() {
            prompt.completion = Some((candidates, revision));
        }
        self.relayout_prompt();
        // A reader opens its prompt once its command has ended: what `C-x b` shows behind its
        // float shows at once (ADR 0232).
        if style.behind {
            self.behind.prompt = Some(id);
            self.behind.on_key = style.behind_on_key.then_some(id);
        }
        self.fit_behind();
        Ok(id)
    }

    /// Opens a prompt that reads any text and lists `items` in their order below it. What is typed
    /// is its answer, an item only with nothing typed or once it is moved to.
    ///
    /// # Errors
    ///
    /// As [`Editor::open_completion`].
    pub fn open_text_over(
        &mut self,
        label: impl Into<String>,
        history: &'static str,
        items: Arc<[Candidate]>,
    ) -> Result<PromptId, PromptError> {
        let style = CompletionStyle {
            given_order: true,
            takes_input: true,
            ..CompletionStyle::default()
        };
        let id = self.open_completion_as(label, history, items, style)?;
        self.prefer_typed_input();
        Ok(id)
    }

    /// Lists `items`, in their order, under the prompt `id`, which reads any text, in place of those
    /// it has: as [`Editor::open_text_over`] does, or with `choose` false with none selected until it
    /// is moved to. What was typed and moved to stays. Returns whether they show: only under the
    /// innermost prompt.
    pub fn list_under_text(&mut self, id: PromptId, items: Arc<[Candidate]>, choose: bool) -> bool {
        let table = self.migemo.table();
        let Some(prompt) = self.prompts.last().filter(|prompt| prompt.id == id) else {
            return false;
        };
        let (Kind::Text {
            history: Some(history),
        }
        | Kind::Complete { history }) = prompt.kind
        else {
            return false;
        };
        let Some(buffer) = self.buffer(prompt.buffer) else {
            return false;
        };
        let revision = buffer.revision();
        let text = (buffer.text().len() <= MAX_INPUT_BYTES).then(|| buffer.text().to_string());
        let mut candidates = Candidates::in_given_order(items);
        candidates.take_input();
        candidates.prefer_input(if choose {
            InputFirst::Typed
        } else {
            InputFirst::Always
        });
        match text {
            Some(text) => candidates.set_input_with(&text, table.as_ref()),
            None => candidates.set_too_long(),
        }
        let before = (prompt.completion.as_ref()).and_then(|(before, _)| before.choice());
        if let Some(before) = before {
            candidates.keep(&before);
        }
        if let Some(prompt) = self.prompts.last_mut() {
            prompt.kind = Kind::Complete { history };
            prompt.completion = Some((candidates, revision));
        }
        self.relayout_prompt();
        true
    }

    /// Keeps the answer of the prompt `id` out of its history: a control socket request opened
    /// it, so it is not the person's (ADR 0076).
    pub fn keep_out_of_history(&mut self, id: PromptId) {
        if let Some(prompt) = self.prompts.iter_mut().find(|prompt| prompt.id == id) {
            prompt.from_socket = true;
        }
    }

    /// The revision of the innermost prompt's buffer.
    pub(super) fn prompt_revision(&self) -> Option<u64> {
        let prompt = self.prompts.last()?;
        Some(self.buffer(prompt.buffer)?.revision())
    }

    /// Matches the innermost prompt's answer against its candidates again, if it changed
    /// since they were last matched, and reads a date prompt's answer again (ADR 0193). The
    /// dispatcher calls it as each command ends, so what a command typed is matched once. Past [`WORKER_PAST`] candidates, it leaves the match for
    /// the worker (ADR 0096).
    pub fn match_completion(&mut self) {
        // A date prompt's calendar follows what is typed (ADR 0193).
        self.follow_date_input();
        // A path's segments decide the list before its last is matched (ADR 0087).
        self.refresh_files();
        // The files a project's walk found since go in first (ADR 0114).
        self.merge_pending_batches();
        // A list on its way takes in what is typed now once it comes.
        if self.building_completion() {
            return;
        }
        let Some(prompt) = self.prompts.last() else {
            return;
        };
        let Some((_, seen)) = &prompt.completion else {
            return;
        };
        let Some(buffer) = self.buffer(prompt.buffer) else {
            return;
        };
        if buffer.revision() == *seen {
            return;
        }
        let revision = buffer.revision();
        // A project's search takes the answer as what to look for, and the rows stay its own.
        if self.searches_project() {
            if let Some((_, seen)) = self.completion_mut() {
                *seen = revision;
            }
            self.search_input_changed();
            self.relayout_prompt();
            return;
        }
        // An answer too long to match, such as a whole file yanked into it, is never read.
        let text = (buffer.text().len() <= MAX_INPUT_BYTES).then(|| buffer.text().to_string());
        let unmerged = self.has_pending_batches();
        let table = self.migemo.table();
        let Some((candidates, seen)) = self.completion_mut() else {
            return;
        };
        *seen = revision;
        candidates.stale_for(migemo::generation(table.as_ref()));
        match text {
            // A job adding a walk's batches matches the input too, so none is lost to a match.
            Some(_) if unmerged => {
                if !self.merge_job_for(revision) {
                    self.leave_batches_for_worker();
                }
            }
            Some(text) if candidates.total() > WORKER_PAST => {
                match candidates.matching_with(&text, table.as_ref()) {
                    Some(matching) => self.leave_match(matching, revision),
                    // Back to what was matched last: a job for what came between is stale.
                    None => self.stop_completion_job(),
                }
            }
            Some(text) => candidates.set_input_with(&text, table.as_ref()),
            None => {
                candidates.set_too_long();
                self.stop_completion_job();
                self.merge_pending_batches();
            }
        }
        self.note_completion_wants_dictionary();
        // Which also keeps the selection in view, in the rows the float has now.
        self.relayout_prompt();
    }

    /// Matches the innermost prompt's answer again if a migemo component took its words from
    /// another dictionary than the one migemo has now, as one came or went (ADR 0116), and
    /// says if one compiled with none.
    pub(super) fn completion_look_again(&mut self) {
        if self.searches_project() {
            return;
        }
        let generation = migemo::generation(self.migemo.table().as_ref());
        let Some((candidates, seen)) = self.completion_mut() else {
            return;
        };
        if candidates.stale_for(generation) {
            // No revision: the answer is matched as if it was typed.
            *seen = u64::MAX;
            self.match_completion();
        } else {
            self.note_completion_wants_dictionary();
        }
    }

    /// Says migemo wants its dictionary if the innermost prompt's query has a migemo
    /// component compiled with none, unless the prompt or a window is around a buffer that
    /// may hold secrets.
    fn note_completion_wants_dictionary(&mut self) {
        let Some(prompt) = self.prompts.last() else {
            return;
        };
        let wants = prompt
            .completion
            .as_ref()
            .is_some_and(|(candidates, _)| candidates.query().wants_dictionary());
        if wants {
            let cache = Cache::unless(prompt.around_secret || self.shows_secret());
            self.migemo.wanted_without(cache);
        }
    }

    /// Makes the innermost prompt, one that completes and takes any text, give what is typed,
    /// while anything is, until a candidate is moved to, as a browser's address bar does: a
    /// candidate a site's address made never stands in for typed text unasked (ADR 0206, B4a).
    /// With nothing typed, the first candidate is selected, as before.
    pub fn prefer_typed_input(&mut self) {
        if let Some((candidates, _)) = self.completion_mut() {
            candidates.prefer_input(InputFirst::Typed);
        }
    }

    /// The innermost prompt's candidates, if it completes.
    pub(super) fn completion_mut(&mut self) -> Option<&mut (Candidates, u64)> {
        self.prompts.last_mut()?.completion.as_mut()
    }

    /// How many candidate rows the innermost prompt shows.
    pub fn candidate_rows(&self) -> usize {
        self.prompt_layout()
            .map_or(0, |layout| layout.regions.candidates.rows)
    }

    /// How many rows the innermost prompt's list takes (ADR 0076, as amended): as many as it
    /// has, its groups' titles included, up to [`ROWS`]; all of them beside a preview while
    /// anything matches, as the preview fills them. While its list is on its way it only grows,
    /// from what it had, so that its edge does not go up and down between a key and its answer.
    fn list_rows(&mut self) -> usize {
        let waits = self.files_pending();
        let Some(prompt) = self.prompts.last_mut() else {
            return 0;
        };
        let Some((candidates, _)) = &prompt.completion else {
            return 0;
        };
        let needed = match candidates.rows_needed(ROWS) {
            needed if needed > 0 && candidates.previews() => ROWS,
            needed => needed,
        };
        prompt.list_rows = if waits || candidates.pending() {
            needed.max(prompt.list_rows)
        } else {
            needed
        };
        prompt.list_rows
    }

    /// [`Editor::list_rows`], with those that a selected row that shows whole needs, up to [`ROWS`]
    /// (ADR 0361).
    pub(super) fn rows_wanted(&mut self) -> usize {
        let rows = self.list_rows();
        let Some(prompt) = self.prompts.last() else {
            return rows;
        };
        let Some((candidates, _)) = &prompt.completion else {
            return rows;
        };
        let whole = |(_, one): (usize, &Candidate)| one.is_whole_when_selected();
        if !candidates.shown(ROWS).any(whole) {
            return rows;
        }
        let anchor = self.float_anchor(self.family_of(prompt));
        let list = completion_regions(anchor, (ROWS, rows), candidates.previews()).candidates;
        (rows + minibuffer::most_lines_below(candidates, list.columns, ROWS)).min(ROWS)
    }

    /// Scrolls the innermost prompt's candidates so that the selected one shows in the rows
    /// its float has.
    pub(super) fn keep_selection_in_view(&mut self) {
        let (rows, columns) = self.prompt_layout().map_or((0, 0), |layout| {
            let list = layout.regions.candidates;
            (list.rows, list.columns)
        });
        if let Some((candidates, _)) = self.completion_mut() {
            candidates.unfold(None);
            candidates.keep_in_view(rows);
            let below = minibuffer::lines_below(candidates, columns, rows);
            if below.is_some() {
                candidates.unfold(below);
                candidates.keep_in_view(rows);
            }
        }
        // Rows that come into view show what looks found of them (ADR 0096).
        self.patch_looks();
    }

    /// Selects the candidate `by` places after the selected one, or before it for a negative
    /// `by`, stopping at the first and the last.
    ///
    /// # Errors
    ///
    /// [`PromptError::NoPrompt`] unless the innermost prompt completes, and
    /// [`PromptError::Invalid`] where nothing matches.
    pub fn move_completion(&mut self, by: isize) -> Result<(), PromptError> {
        self.with_candidates(|candidates| candidates.move_by(by))
    }

    /// Selects the first candidate, or the last if `last`.
    ///
    /// # Errors
    ///
    /// As [`Editor::move_completion`].
    pub fn select_completion_end(&mut self, last: bool) -> Result<(), PromptError> {
        self.with_candidates(|candidates| {
            candidates.select(if last { usize::MAX } else { 0 });
        })
    }

    /// Moves the selection by `pages` of the rows shown, as `C-v` and `M-v` do.
    ///
    /// # Errors
    ///
    /// As [`Editor::move_completion`].
    pub fn page_completion(&mut self, pages: isize) -> Result<(), PromptError> {
        let rows = isize::try_from(self.candidate_rows().max(1)).unwrap_or(isize::MAX);
        self.move_completion(pages.saturating_mul(rows))
    }

    fn with_candidates(&mut self, f: impl FnOnce(&mut Candidates)) -> Result<(), PromptError> {
        // What was typed last is matched before the selection moves over it.
        self.match_completion();
        let (candidates, _) = self.completion_mut().ok_or(PromptError::NoPrompt)?;
        if candidates.is_empty() {
            return Err(PromptError::Invalid);
        }
        f(candidates);
        self.keep_selection_in_view();
        Ok(())
    }

    /// Puts the selected candidate in the innermost prompt's answer, as `TAB` does.
    ///
    /// # Errors
    ///
    /// As [`Editor::move_completion`].
    pub fn insert_completion(&mut self) -> Result<(), PromptError> {
        // A search's input is what it looks for, which a row's text would replace (ADR 0114).
        if self.searches_project() {
            return Ok(());
        }
        // With what is typed selected, a path's first name goes in, as vertico's `TAB` puts
        // the first candidate in from the prompt (ADR 0141).
        if self.reads_path() {
            self.match_completion();
            // No row shown is of the path typed yet.
            if self.path_rows_outdated() {
                self.prompt_says(super::files::NOT_LISTED);
                return Err(PromptError::Invalid);
            }
            if let Some((candidates, _)) = self.completion_mut()
                && candidates.on_input()
                && !candidates.is_empty()
            {
                candidates.select(0);
            }
        }
        let text = self.selected_completion()?;
        // A path goes in whole, the segments it expanded too, as `~/` from the home directory.
        let text = self.selected_file().map_or(text, |(_, form)| form);
        let Some(prompt) = self.prompts.last() else {
            return Err(PromptError::NoPrompt);
        };
        let id = prompt.buffer;
        let end = self.buffer(id).map_or(0, |buffer| buffer.text().len());
        self.apply_edits(
            id,
            &[Replacement {
                range: 0..end,
                text: &text,
            }],
        )
        .map_err(|_| PromptError::NoPrompt)?;
        self.match_completion();
        Ok(())
    }

    /// The text of the innermost prompt's selected candidate, with what was typed last
    /// matched first.
    ///
    /// # Errors
    ///
    /// As [`Editor::move_completion`].
    pub(super) fn selected_completion(&mut self) -> Result<String, PromptError> {
        self.match_completion();
        let prompt = self.prompts.last().ok_or(PromptError::NoPrompt)?;
        let candidates = prompt.candidates().ok_or(PromptError::NoPrompt)?;
        candidates
            .selected_candidate()
            .map(|candidate| candidate.text().to_owned())
            .ok_or(PromptError::Invalid)
    }
}
