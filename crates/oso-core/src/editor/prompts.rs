//! Prompts on the editor: opening and closing them, their answers and histories, and
//! the `C-g` chain (ADR 0072).
//!
//! Must not depend on: `command` or `keymap`, or the host's window.
//!
//! A prompt's window goes after the tiled ones and a buffer float's in [`Editor::windows`]
//! (ADR 0193), and is the selected
//! one while it is open, so commands act on its buffer unchanged (ADR 0008). The window
//! it came from is the one beneath, which the modeline speaks of and the wheel scrolls.
//! Only the innermost prompt shows. Closing one drops its window and its buffer, so no
//! text of it stays behind.

use super::Editor;
use crate::buffer::{Buffer, Replacement};
use crate::minibuffer::{
    self, Kind, MAX_DEPTH, Outcome, Prompt, PromptError, PromptId, PromptLayout,
};
use crate::window::Window;

mod default;
mod growing;
mod keyed;
mod third;
mod waiting;
pub(super) use waiting::Waiting;

/// What one `C-g` did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quit {
    /// It ended a jump, with nothing moved, whatever else was under way (ADR 0116).
    Jump,
    /// It hid the selected window's region, on every cursor (ADR 0071).
    Region,
    /// It closed the innermost prompt, and ran nothing.
    Prompt,
    /// It took a failing part or a running search off isearch, back to the last string
    /// that matched, and the search goes on (ADR 0082).
    SearchStep,
    /// It ended isearch, and put the cursors and the view back as they were.
    Search,
    /// It ended query-replace, keeping what it replaced (ADR 0113).
    Replace,
    /// It left the selected window its primary cursor alone (ADR 0091).
    Cursors,
    /// It asked the running file operation to stop after the file in hand (ADR 0134).
    Operation,
    /// Nothing was in progress.
    Nothing,
}

impl Editor {
    /// Opens a prompt that says `label` and reads `kind`, over the selected window. Its
    /// answer enters its history unless a buffer that may hold secrets is shown now.
    ///
    /// # Errors
    ///
    /// [`PromptError::TooDeep`] with [`MAX_DEPTH`] open already. Nothing changes.
    pub fn open_prompt(
        &mut self,
        label: impl Into<String>,
        kind: Kind,
    ) -> Result<PromptId, PromptError> {
        // The agent's question waits for the person, and ends nothing they do (ADR 0315).
        if self.parks(kind) {
            return Ok(self.park_new(label.into(), kind));
        }
        if self.prompts.len() >= MAX_DEPTH {
            return Err(PromptError::TooDeep);
        }
        // A prompt over a search ends it, as a key it does not bind does (ADR 0082), and so
        // it does query-replace (ADR 0113), a jump, with nothing moved (ADR 0116), and the
        // completion popup (ADR 0138).
        self.isearch_leave();
        self.replace_abandon();
        self.jump_end();
        // And it closes a server's description at point for good (ADR 0138).
        self.close_hover();
        self.close_completion_popup();
        let depth = self.prompts.len() + 1;
        let from_agent = self.runs_for_agent();
        let asked: String = label.into();
        let label = super::agent::prompt_label(asked.clone(), kind, from_agent, depth);
        let around_secret = self.shows_secret();
        let passphrase = kind == Kind::Passphrase;
        if passphrase {
            self.macro_passphrase_asked();
        }
        let buffer = self.add_buffer(Buffer::prompt(format!(" *Minibuf-{depth}*"), passphrase));
        let beneath = self.windows[self.selected].id();
        let window = self.new_window(buffer);
        self.windows.push(window);
        self.selected = self.windows.len() - 1;
        let id = self.next_prompt_id();
        let mut prompt = Prompt::new(
            id,
            label,
            kind,
            (buffer, beneath),
            (from_agent, around_secret),
        );
        // Asked as the person's `y` runs, theirs to put off with `C-g` too (ADR 0315).
        prompt.asked = (from_agent && kind.is_question()).then(|| asked.into_boxed_str());
        self.prompts.push(prompt);
        self.start_date_read();
        self.offer_date_default();
        self.relayout_prompt();
        Ok(id)
    }

    /// Asks `question`, answered by `y` or `n`: `y` runs the command `yes`, and `n` runs
    /// nothing. That command checks again what is true by then.
    ///
    /// # Errors
    ///
    /// [`PromptError::TooDeep`] with [`MAX_DEPTH`] open already.
    pub fn ask(
        &mut self,
        question: impl Into<String>,
        yes: &'static str,
    ) -> Result<PromptId, PromptError> {
        self.ask_with(question, yes, minibuffer::VERBS)
    }

    /// Asks `question` as [`Self::ask`] does, with `verbs` saying what `y` and `n` do after
    /// their keys, such as `exit` and `stay` (ADR 0075).
    ///
    /// # Errors
    ///
    /// [`PromptError::TooDeep`] with [`MAX_DEPTH`] open already.
    pub fn ask_with(
        &mut self,
        question: impl Into<String>,
        yes: &'static str,
        verbs: [&'static str; 2],
    ) -> Result<PromptId, PromptError> {
        self.ask_question(question, (yes, verbs), None, None)
    }

    /// The open prompts, the outermost first.
    pub fn prompts(&self) -> &[Prompt] {
        &self.prompts
    }

    /// The innermost prompt, which shows and takes the keys.
    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompts.last()
    }

    /// The open prompts' windows, the outermost first, as [`Editor::prompts`] lists them.
    pub fn prompt_windows(&self) -> impl Iterator<Item = &Window> {
        self.windows[self.windows.len() - self.prompts.len()..].iter()
    }

    /// The tiled window beneath every prompt, which is the selected window with none
    /// open, and the buffer it shows.
    pub fn tiled(&self) -> (&Window, &Buffer) {
        let window = &self.windows[self.tiled_index()];
        (window, self.shown(window))
    }

    /// Gives the innermost prompt's answer to whoever reads [`Editor::take_prompt_outcome`],
    /// records it in its history, and closes the prompt.
    ///
    /// # Errors
    ///
    /// [`PromptError::NoPrompt`] if the innermost prompt is a question or there is none,
    /// and [`PromptError::Invalid`] for a number that is not one, or a prompt that completes
    /// with nothing matching, which the prompt then says, staying open. A prompt that
    /// completes gives its selected candidate (ADR 0076).
    pub fn submit_prompt(&mut self) -> Result<(), PromptError> {
        self.submit(false)
    }

    /// Gives what is typed in the innermost prompt, whatever candidate is selected, as `M-RET`
    /// does in a prompt that takes any text (`vertico-exit-input`). Elsewhere it is
    /// [`Editor::submit_prompt`].
    ///
    /// # Errors
    ///
    /// As [`Editor::submit_prompt`].
    pub fn submit_typed(&mut self) -> Result<(), PromptError> {
        self.submit(true)
    }

    fn submit(&mut self, typed: bool) -> Result<(), PromptError> {
        let completes = matches!(self.prompt().map(Prompt::kind), Some(Kind::Complete { .. }));
        // What was typed last is matched first.
        self.match_completion();
        if let Some(given) = self.answer_references(typed) {
            return given;
        }
        // A prompt that reads a path gives a path (ADR 0087).
        if let Some(given) = self.submit_path(typed) {
            return given;
        }
        // Around a secret no history orders the list, so its first candidate is no choice: an
        // empty answer takes one only once the person moved to it (ADR 0076).
        // A list in an order of its own, as buffers most recent first, needs no history to make
        // its first a choice (ADR 0088).
        let unchosen = self.prompt().is_some_and(|prompt| {
            prompt.around_secret
                && prompt.candidates().is_some_and(|candidates| {
                    candidates.defaulted() && !candidates.in_order_given()
                })
        });
        // What is typed goes as it is only in a prompt that takes any text, and only once
        // something is typed: otherwise `M-RET` is `RET`.
        let typed_given = typed
            && self.prompt().is_some_and(|prompt| {
                prompt
                    .candidates()
                    .is_some_and(crate::complete::Candidates::takes_input)
                    && self
                        .buffer(prompt.buffer)
                        .is_some_and(|buffer| !buffer.text().is_empty())
            });
        let typed = typed_given;
        if completes && unchosen && !typed {
            self.prompt_says("Type a name, or move to one");
            return Err(PromptError::Invalid);
        }
        let (takes_input, on_input) = self
            .prompt()
            .and_then(Prompt::candidates)
            .map_or((false, false), |candidates| {
                (candidates.takes_input(), candidates.on_input())
            });
        let selected = if completes && !on_input && !(typed && takes_input) {
            match self.selected_completion() {
                Ok(text) => Some(text),
                // A prompt that takes any text gives what is typed (ADR 0087, ADR 0088).
                Err(PromptError::Invalid) if takes_input => None,
                Err(PromptError::Invalid) => {
                    self.prompt_says("No match");
                    return Err(PromptError::Invalid);
                }
                Err(error) => return Err(error),
            }
        } else {
            None
        };
        self.note_run_row(selected.is_some() || self.default_taken().is_some());
        if let Some(date) = self.date_answer() {
            return date.and_then(|date| self.give_answer_recording(date.to_string(), None));
        }
        let Some(prompt) = self.prompts.last().filter(|p| !p.kind.is_question()) else {
            return Err(PromptError::NoPrompt);
        };
        let text = self.answer_or_default(selected);
        if let Some(why) = self.answer_refused(prompt.id, prompt.kind, &text) {
            self.prompt_says(why);
            return Err(PromptError::Invalid);
        }
        // An empty answer takes the last pair (ADR 0113).
        if prompt.regexp && !text.is_empty() {
            // One a secret was yanked into is not kept, as query-replace may refuse it.
            let secret = self.buffer(prompt.buffer).is_some_and(Buffer::is_secret);
            match crate::search::compile_regexp(&text) {
                // Kept, so that query-replace compiles it once.
                Ok(regexp) if !secret => self.replace_checked(text.clone(), regexp),
                Ok(_) => {}
                Err(why) => {
                    self.prompt_says(why);
                    return Err(PromptError::Invalid);
                }
            }
        }
        // A search's row is given as its file's whole path, and the history keeps the input.
        if let Some((path, input)) = self.search_answer() {
            return self.give_answer_recording(path, input.as_deref());
        }
        // A diagnostic's row and a server's place are given as their file's whole path, a code
        // action by its title, and no history keeps any (ADR 0138).
        if let Some(answer) = self.server_list_answer() {
            return self.give_answer_recording(answer?, None);
        }
        // A project's file is given as its whole path, and kept in the history by its path
        // from the root, as the list shows it (ADR 0114).
        if let Some(path) = self.project_file_answer(&text) {
            return self.give_answer_recording(path, Some(text.trim()));
        }
        self.give_answer(text)
    }

    /// Gives `text` as the innermost prompt's answer, records it in its history, and closes
    /// the prompt.
    ///
    /// # Errors
    ///
    /// [`PromptError::NoPrompt`] if the innermost prompt is a question or there is none.
    pub(super) fn give_answer(&mut self, text: String) -> Result<(), PromptError> {
        let recorded = text.trim().to_owned();
        self.give_answer_recording(text, Some(&recorded))
    }

    /// Gives `text` as the innermost prompt's answer, records `recorded` in its history in its
    /// place, as a project's file is recorded by its path from the root (ADR 0114), or nothing
    /// for `None`, and closes the prompt.
    ///
    /// # Errors
    ///
    /// As [`Editor::give_answer`].
    pub(super) fn give_answer_recording(
        &mut self,
        text: String,
        recorded: Option<&str>,
    ) -> Result<(), PromptError> {
        let Some(prompt) = self.prompts.last().filter(|p| !p.kind.is_question()) else {
            return Err(PromptError::NoPrompt);
        };
        let id = prompt.id;
        // Also not if a buffer that may hold secrets came beneath it since it opened.
        let around_secret = prompt.around_secret || self.shows_secret();
        let records = !around_secret && !prompt.from_socket;
        let secret =
            (self.prompt_windows().last()).is_some_and(|window| self.shown(window).is_secret());
        self.note_kill_pick();
        if let Some(prompt) = self.close_innermost()
            && records
            && let Some(recorded) = recorded
            && let Some(name) = prompt.history_name()
            // An empty name is no history, as `C-.`'s rows are the buffer's text (ADR 0088).
            && !name.is_empty()
        {
            self.histories.record(name, recorded);
        }
        self.outcome = Some(Outcome::Answered {
            prompt: id,
            text,
            secret,
            around_secret,
        });
        Ok(())
    }

    /// Answers the innermost prompt's question and closes it. `y` leaves its command for
    /// [`Editor::take_prompt_outcome`]; `n` its `no`, else nothing, forgetting a refused exit.
    ///
    /// # Errors
    ///
    /// [`PromptError::NoPrompt`] unless the innermost prompt is a question.
    pub fn answer_question(&mut self, yes: bool) -> Result<(), PromptError> {
        let Some(Kind::Question { yes: run, no, .. }) = self.prompt().map(Prompt::kind) else {
            return Err(PromptError::NoPrompt);
        };
        let agents = self.prompt().is_some_and(Prompt::from_agent);
        self.close_innermost();
        if let Some(command) = yes.then_some(run).or(no) {
            self.note_agents_answer(agents);
            self.outcome = Some(Outcome::Run(command));
        } else {
            self.reset_exit_guard();
        }
        Ok(())
    }

    /// How the last prompt to end ended, once, for the dispatcher.
    pub fn take_prompt_outcome(&mut self) -> Option<Outcome> {
        self.outcome.take()
    }

    /// Each history's name and answers, the newest first, which a restart carries to the
    /// instance that replaces this one (ADR 0090).
    pub fn histories(&self) -> impl Iterator<Item = (&str, impl Iterator<Item = &str>)> {
        self.histories.all()
    }

    /// Puts answers another instance's history `name` held behind what this one holds, the
    /// newest first, leaving out what a history would not keep (ADR 0090).
    pub fn carry_history(&mut self, name: &str, newest_first: impl IntoIterator<Item = String>) {
        self.histories.extend_older(name, newest_first);
    }

    /// Puts the answer `older` steps from where the innermost prompt's history walk is in
    /// its buffer, as `M-p` and `M-n` do. Past the newest, what was typed comes back.
    ///
    /// # Errors
    ///
    /// [`PromptError::NoHistory`] with no history to walk, and [`PromptError::Invalid`] at
    /// its end. Nothing changes.
    pub fn walk_history(&mut self, older: bool) -> Result<(), PromptError> {
        if let Some(walked) = self.walk_default(older) {
            return walked;
        }
        let Some(prompt) = self.prompts.last() else {
            return Err(PromptError::NoPrompt);
        };
        let name = prompt
            .history_name()
            .filter(|_| !prompt.around_secret)
            .ok_or(PromptError::NoHistory)?;
        let next = match (prompt.walk, older) {
            (None, true) => Some(0),
            (Some(at), true) => Some(at + 1),
            (Some(0), false) => None,
            (Some(at), false) => Some(at - 1),
            (None, false) => return Err(PromptError::Invalid),
        };
        let text = match next {
            Some(index) => self.histories.get(name, index).map(str::to_owned),
            None => Some(prompt.typed.clone().unwrap_or_default()),
        }
        .ok_or(PromptError::Invalid)?;
        let id = prompt.buffer;
        // What was typed is kept once, as the walk begins, and given back as it ends.
        let typed = match prompt.walk {
            None => self.buffer(id).map(|buffer| buffer.text().to_string()),
            Some(_) => None,
        };
        let end = self.buffer(id).map_or(0, |buffer| buffer.text().len());
        self.apply_edits(
            id,
            &[Replacement {
                range: 0..end,
                text: &text,
            }],
        )
        .map_err(|_| PromptError::NoPrompt)?;
        if let Some(prompt) = self.prompts.last_mut() {
            prompt.walk = next;
            if typed.is_some() {
                prompt.typed = typed;
            } else if next.is_none() {
                prompt.typed = None;
            }
        }
        Ok(())
    }

    /// Shows `text` in the innermost prompt until the next key, as a message from a key
    /// typed there does.
    pub fn prompt_says(&mut self, text: impl Into<String>) {
        self.say_in_prompt(text.into(), false);
    }

    /// Shows `text` in the innermost prompt, withheld from the control socket if `withheld`.
    pub(super) fn say_in_prompt(&mut self, text: String, withheld: bool) {
        if let Some(prompt) = self.prompts.last_mut() {
            prompt.message = Some(text);
            prompt.message_withheld = withheld;
        }
        self.relayout_prompt();
    }

    /// Where the innermost prompt's parts go, if one is open. It is worked out when what it
    /// depends on changes, so a frame or an event only reads it.
    pub fn prompt_layout(&self) -> Option<&PromptLayout> {
        self.prompt_layout.as_ref()
    }

    /// Works out where the innermost prompt's parts go, and gives its window the size of
    /// where its answer is typed. Called whenever the frame, the innermost prompt or its
    /// message changes.
    pub(super) fn relayout_prompt(&mut self) {
        let cut = self.files_cut();
        let rows = self.rows_wanted();
        let placed = self.prompts.last().map(|prompt| {
            let message = prompt.message.as_deref();
            // Over a selected page, an ask of one row reads on the echo row (ADR 0315, Q7).
            if let Some(layout) = self.echo_row_layout(prompt, message) {
                return (layout, None);
            }
            if let Some(layout) = self.float_ask_layout(prompt, message) {
                return (layout, None);
            }
            let anchor = self.float_anchor(self.family_of(prompt));
            self.place_with_source(prompt, |label| match prompt.candidates() {
                // A prompt that completes floats at the center (ADR 0076).
                Some(candidates) => minibuffer::completion_layout(
                    anchor,
                    label,
                    message,
                    (candidates.total(), cut),
                    candidates.previews(),
                    rows,
                ),
                // A date prompt floats at a completion's place, its calendar below (ADR 0193).
                None if matches!(prompt.kind, Kind::Date { .. }) => {
                    minibuffer::date_layout(anchor, label, message)
                }
                None => self.text_prompt_layout(prompt, label, message),
            })
        });
        self.prompt_layout = placed.map(|(layout, shown)| self.note_shown(layout, shown));
        self.size_answer();
        self.fit_float_to_prompt();
        self.keep_selection_in_view();
    }

    /// Closes the innermost prompt, with its window and its buffer, and selects the window it
    /// came from again.
    pub(super) fn close_innermost(&mut self) -> Option<Prompt> {
        // A passphrase's prompt is a buffer that may hold secrets going off the screen, so a
        // command running now says nothing more (ADR 0063).
        if self.prompts.last()?.kind == Kind::Passphrase {
            self.window_moves_on();
        }
        let mut prompt = self.prompts.pop()?;
        let reference = super::reference_list::typed_in(self, &prompt);
        self.forget_marks(prompt.id);
        self.forget_kill_list(prompt.id);
        self.forget_files(prompt.id);
        self.forget_project_files(prompt.id);
        self.forget_project_list(prompt.id);
        self.forget_project_search(prompt.id);
        self.forget_diagnostics_list(prompt.id);
        self.forget_xref_list(prompt.id);
        self.forget_code_actions(prompt.id);
        self.forget_completion_work(prompt.id);
        self.forget_draft(prompt.id);
        // A list of 100,000 is dropped on the worker (ADR 0096).
        self.free_prompts_list(&mut prompt);
        self.windows.pop();
        self.selected = self.window_index(prompt.beneath).unwrap_or(0);
        let id = prompt.buffer;
        self.buffers.retain(|(other, _)| *other != id);
        self.buffer_order.forget(id);
        self.relayout_prompt();
        // A dictionary that came or went while the prompt now innermost was covered is taken
        // now (ADR 0116).
        self.project_search_look_again();
        self.completion_look_again();
        self.save_some_closed(prompt.id);
        self.references_closed(prompt.id, &reference.unwrap_or_default());
        Some(prompt)
    }

    /// Does what one `C-g` does once a pending prefix is dealt with: the first that applies of
    /// the steps of ADR 0072: a jump (ADR 0116), then the region, then the innermost prompt,
    /// then isearch's two steps (ADR 0082). M2-21 (extra cursors) adds its part after them. Closing a question runs nothing and forgets
    /// a refused exit.
    pub fn quit(&mut self) -> Quit {
        // A jump reads every key while it is on, so one `C-g` ends it first (ADR 0116).
        if self.jump_quit() {
            return Quit::Jump;
        }
        // A region in a prompt goes before the prompt, as with Emacs's
        // `delete-selection-mode`.
        if self.deactivate_mark() {
            return Quit::Region;
        }
        if self.park_innermost() {
            return Quit::Prompt;
        }
        if let Some(prompt) = self.prompts.last() {
            if prompt.kind.is_question() {
                self.reset_exit_guard();
            }
            // A draft's text is not lost: it goes to the kill ring (ADR 0122).
            self.kill_draft_text();
            self.close_innermost();
            return Quit::Prompt;
        }
        if let Some(quit) = self.isearch_quit() {
            return quit;
        }
        // query-replace ends, keeping what it replaced, as Emacs's does (ADR 0113).
        if self.replace_quit() {
            return Quit::Replace;
        }
        if self.quit_cursors() {
            return Quit::Cursors;
        }
        if self.stop_operation() {
            return Quit::Operation;
        }
        Quit::Nothing
    }

    /// Makes the innermost prompt take only a regexp that compiles: another answer leaves it
    /// open, saying why (ADR 0113).
    pub fn prompt_takes_regexp(&mut self) {
        if let Some(prompt) = self.prompts.last_mut() {
            prompt.regexp = true;
        }
    }

    /// Clears what a key typed in the innermost prompt said, as the next key does.
    pub(super) fn clear_prompt_message(&mut self) {
        if let Some(prompt) = self.prompts.last_mut()
            && prompt.message.take().is_some()
        {
            self.relayout_prompt();
        }
    }

    /// Marks that the command about to run gets a passphrase: what it says stays out of the
    /// log and `*Messages*`, as around a buffer that may hold secrets, and its echo out of
    /// the control socket, until the next key (ADR 0072). The dispatcher calls this after
    /// [`Editor::begin_command`].
    pub fn command_reads_passphrase(&mut self) {
        self.passphrase_command = self.in_command();
    }

    /// Whether a message said now goes in the innermost prompt: one from a command run while
    /// it is selected.
    pub(super) fn message_goes_in_prompt(&self) -> bool {
        self.in_command() && !self.prompts.is_empty()
    }
}
