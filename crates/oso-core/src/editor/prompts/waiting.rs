//! The agent's questions that wait for the person (ADR 0315, step 7): a question the agent
//! channel causes opens no float and takes no key by itself. It waits, off the prompt stack,
//! until the person goes to it; `C-g` on it puts it back to wait, and only its `n` refuses.
//!
//! Must not depend on: `command` or `keymap`, or the host's window.
//!
//! - A waiting question has its buffer, empty, as a question's is, and no window; going to it
//!   gives it one over the selected window, as opening a prompt does, at the depth it opens at.
//! - The command the person's `y` runs opens its own questions at once, as the person is there;
//!   `C-g` puts those off too.

use super::super::Editor;
use super::super::agent::prompt_label;
use crate::buffer::{Buffer, BufferId};
use crate::minibuffer::{Kind, MAX_DEPTH, Prompt, PromptError, PromptId};
use crate::window::WindowId;

/// The questions that wait, the oldest first.
#[derive(Debug, Default)]
pub(in crate::editor) struct Waiting(pub(in crate::editor) Vec<Prompt>);

impl Prompt {
    /// Prompt `id`, saying `label` and reading `kind` into `buffer`, over the window `beneath`;
    /// the agent channel's if `from_agent`, and opened `around_secret` or not.
    pub(crate) fn new(
        id: PromptId,
        label: String,
        kind: Kind,
        (buffer, beneath): (BufferId, WindowId),
        (from_agent, around_secret): (bool, bool),
    ) -> Self {
        Self {
            id,
            label,
            kind,
            buffer,
            beneath,
            message: None,
            message_withheld: false,
            around_secret,
            from_socket: false,
            walk: None,
            typed: None,
            default: None,
            from_agent,
            asked: None,
            label_withheld: false,
            completion: None,
            list_rows: 0,
            regexp: false,
            history_key: None,
            listed: false,
            date: None,
            low: false,
            in_float: false,
        }
    }
}

impl Editor {
    /// Whether a prompt of `kind` opened now waits for the person: a question the agent channel
    /// causes, but for one the person's own `y` to its question opens.
    pub(super) fn parks(&self, kind: Kind) -> bool {
        kind.is_question() && self.runs_for_agent() && !self.agent_answer_runs()
    }

    /// A question that says `asked` and reads `kind`, the agent's, that waits for the person.
    pub(super) fn park_new(&mut self, asked: String, kind: Kind) -> PromptId {
        let label = prompt_label(asked.clone(), kind, true, 1);
        let buffer = self.add_buffer(Buffer::prompt(" *Agent question*".to_owned(), false));
        let beneath = self.windows[self.selected].id();
        let id = self.next_prompt_id();
        let mut prompt = Prompt::new(id, label, kind, (buffer, beneath), (true, false));
        prompt.asked = Some(asked.into_boxed_str());
        self.waiting.0.push(prompt);
        id
    }

    /// The agent's questions that wait for the person, the oldest first: none shows, and none
    /// takes a key (ADR 0315).
    pub fn waiting_prompts(&self) -> &[Prompt] {
        &self.waiting.0
    }

    /// Opens the oldest of the agent's questions that wait, over the selected window, as the
    /// person goes to it; it takes the keys from now on.
    ///
    /// # Errors
    ///
    /// [`PromptError::NoPrompt`] with none waiting, and [`PromptError::TooDeep`] with
    /// [`MAX_DEPTH`] prompts open. Nothing changes.
    pub fn open_waiting_prompt(&mut self) -> Result<PromptId, PromptError> {
        let oldest = self.waiting.0.first().ok_or(PromptError::NoPrompt)?.id;
        self.go_to_waiting_prompt(oldest)
    }

    /// As [`Editor::open_waiting_prompt`], of the agent's questions that wait the one that is `id`.
    ///
    /// # Errors
    ///
    /// [`PromptError::NoPrompt`] if `id` does not wait, and [`PromptError::TooDeep`] with
    /// [`MAX_DEPTH`] prompts open. Nothing changes.
    pub fn go_to_waiting_prompt(&mut self, id: PromptId) -> Result<PromptId, PromptError> {
        let waits = self.waiting.0.iter().position(|prompt| prompt.id == id);
        let at = waits.ok_or(PromptError::NoPrompt)?;
        if self.prompts.len() >= MAX_DEPTH {
            return Err(PromptError::TooDeep);
        }
        // As a prompt that opens over them, it ends a search, a jump and what floats at point.
        self.isearch_leave();
        self.replace_abandon();
        self.jump_end();
        self.close_hover();
        self.close_completion_popup();
        let mut prompt = self.waiting.0.remove(at);
        let depth = self.prompts.len() + 1;
        if let Some(asked) = &prompt.asked {
            prompt.label = prompt_label(asked.to_string(), prompt.kind, true, depth);
        }
        prompt.around_secret |= self.shows_secret();
        prompt.beneath = self.windows[self.selected].id();
        let id = prompt.id;
        let window = self.new_window(prompt.buffer);
        self.windows.push(window);
        self.selected = self.windows.len() - 1;
        self.prompts.push(prompt);
        self.note_agent_source_label(id);
        self.relayout_prompt();
        Ok(id)
    }

    /// `C-g` on the innermost prompt, if it is the agent's question: it closes and waits again,
    /// first of those that wait, so that `C-c C-j` brings it back. Whether it did.
    pub(super) fn park_innermost(&mut self) -> bool {
        if (self.prompts.last()).is_none_or(|prompt| prompt.asked.is_none()) {
            return false;
        }
        let Some(mut prompt) = self.prompts.pop() else {
            return false;
        };
        self.windows.pop();
        self.selected = self.window_index(prompt.beneath).unwrap_or(0);
        prompt.message = None;
        if let Some(asked) = &prompt.asked {
            prompt.label = prompt_label(asked.to_string(), prompt.kind, true, 1);
        }
        let id = prompt.id;
        self.waiting.0.insert(0, prompt);
        self.note_agent_source_label(id);
        self.relayout_prompt();
        true
    }

    /// Closes the agent's question `id`, whether it waits or is the innermost prompt, and runs
    /// nothing: its connection went, or the agent took it back. Whether it was there.
    pub fn withdraw_agent_question(&mut self, id: PromptId) -> bool {
        if let Some(at) = self.waiting.0.iter().position(|prompt| prompt.id == id) {
            let prompt = self.waiting.0.remove(at);
            self.drop_prompt_buffer(prompt.buffer);
            return true;
        }
        if (self.prompts.last()).is_some_and(|prompt| prompt.id == id && prompt.from_agent) {
            self.close_innermost();
            return true;
        }
        false
    }

    /// The name of the next prompt to open.
    pub(in crate::editor) fn next_prompt_id(&mut self) -> PromptId {
        let id = PromptId(self.next_prompt);
        self.next_prompt += 1;
        id
    }

    /// Drops the buffer of a prompt that never opened or no longer waits.
    fn drop_prompt_buffer(&mut self, id: crate::buffer::BufferId) {
        self.buffers.retain(|(other, _)| *other != id);
        self.buffer_order.forget(id);
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::Editor;
    use crate::minibuffer::PromptError;

    const VERBS: [&str; 2] = ["allow", "refuse"];

    #[test]
    fn the_agents_question_waits_and_opens_as_the_person_goes_to_it() {
        let mut editor = Editor::default();
        let tiled = editor.window().id();
        let id = editor
            .ask_for_agent("Let it in?", "agent-channel-allow", VERBS)
            .unwrap();
        assert!(editor.prompt().is_none(), "nothing opens by itself");
        assert_eq!(
            editor.window().id(),
            tiled,
            "and the keys stay where they were"
        );
        let waiting = editor.waiting_prompts();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].label(), "Agent: Let it in? (y or n)");
        assert!(waiting[0].from_agent());

        assert_eq!(editor.open_waiting_prompt(), Ok(id));
        assert!(editor.waiting_prompts().is_empty());
        let prompt = editor.prompt().unwrap();
        assert_eq!(
            (prompt.id(), prompt.label()),
            (id, "Agent: Let it in? (y or n)")
        );
        assert_eq!(editor.prompt_source(id), Some("Agent"));
        assert_eq!(editor.open_waiting_prompt(), Err(PromptError::NoPrompt));
    }

    #[test]
    fn c_g_puts_it_back_to_wait_and_n_answers_it() {
        let mut editor = Editor::default();
        let id = editor
            .ask_for_agent("Let it in?", "agent-channel-allow", VERBS)
            .unwrap();
        editor.open_waiting_prompt().unwrap();
        editor.quit();
        assert!(editor.prompt().is_none());
        assert_eq!(editor.waiting_prompts()[0].id(), id, "it waits on");
        assert!(editor.take_prompt_outcome().is_none(), "and nothing ran");

        editor.open_waiting_prompt().unwrap();
        editor.answer_question(false).unwrap();
        assert!(editor.prompt().is_none() && editor.waiting_prompts().is_empty());
        assert!(!editor.take_agent_allowed());
    }

    #[test]
    fn any_of_those_that_wait_can_be_gone_to() {
        let mut editor = Editor::default();
        let mut ask = |says| (editor.ask_for_agent(says, "agent-channel-allow", VERBS)).unwrap();
        let (first, second) = (ask("Let a in?"), ask("Let b in?"));
        assert_eq!(editor.go_to_waiting_prompt(second), Ok(second));
        assert_eq!(editor.prompt().unwrap().id(), second);
        assert_eq!(editor.waiting_prompts()[0].id(), first, "it waits on");
        assert_eq!(
            editor.go_to_waiting_prompt(second),
            Err(PromptError::NoPrompt),
            "it is open"
        );
    }

    #[test]
    fn it_opens_over_the_persons_prompt_at_its_depth() {
        let mut editor = Editor::default();
        editor
            .for_agent(|editor| editor.ask("Save over notes.md?", "save-buffer"))
            .unwrap();
        editor.ask("Exit?", "save-buffers-kill-terminal").unwrap();
        editor.open_waiting_prompt().unwrap();
        assert_eq!(
            editor.prompt().unwrap().label(),
            "[2] Agent: Save over notes.md? (y or n)"
        );
        editor.quit();
        assert_eq!(editor.prompt().unwrap().label(), "Exit? (y or n)");
        assert_eq!(
            editor.waiting_prompts()[0].label(),
            "Agent: Save over notes.md? (y or n)"
        );
    }

    #[test]
    fn what_the_persons_yes_runs_asks_at_once() {
        let mut editor = Editor::default();
        editor
            .for_agent(|editor| editor.ask("Save over notes.md?", "save-buffer"))
            .unwrap();
        editor.open_waiting_prompt().unwrap();
        editor.answer_question(true).unwrap();
        assert!(editor.take_agents_answer());
        editor
            .for_agent(|editor| editor.ask("Make its directory?", "save-buffer"))
            .unwrap();
        assert!(editor.prompt().unwrap().from_agent(), "the person is there");
        assert!(editor.waiting_prompts().is_empty());
        editor.quit();
        assert!(editor.prompt().is_none());
        assert_eq!(
            editor.waiting_prompts().len(),
            1,
            "C-g puts it off as any of the agent's"
        );
        // An agent's next command asks to wait again.
        editor
            .for_agent(|editor| editor.ask("Save over b.md?", "save-buffer"))
            .unwrap();
        assert!(editor.prompt().is_none());
    }

    #[test]
    fn a_question_withdrawn_closes_where_it_is() {
        let mut editor = Editor::default();
        let waits = editor
            .ask_for_agent("Let it in?", "agent-channel-allow", VERBS)
            .unwrap();
        let buffer = editor.waiting_prompts()[0].buffer();
        assert!(editor.withdraw_agent_question(waits));
        assert!(editor.waiting_prompts().is_empty());
        assert!(editor.buffer(buffer).is_none(), "its buffer goes");
        assert!(!editor.withdraw_agent_question(waits));

        let open = editor
            .ask_for_agent("Let it in?", "agent-channel-allow", VERBS)
            .unwrap();
        editor.open_waiting_prompt().unwrap();
        assert!(editor.withdraw_agent_question(open));
        assert!(editor.prompt().is_none() && editor.waiting_prompts().is_empty());
    }
}
