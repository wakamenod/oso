//! Who asks an open prompt when it is not the person (ADR 0315): the words its float's chip
//! shows on its top edge, such as `Agent worker-3` or `Page example.com`, and its label without
//! the words that named the asker, which the float shows in their place. The label itself, as
//! `get-state`, `screen` and the agent channel give it, keeps them.
//!
//! Must not depend on: the host, the control socket or the agent channel.

use super::Editor;
use super::agent::AGENT_LABEL;
use crate::minibuffer::{Prompt, PromptId};

/// The askers of the open prompts that have one.
#[derive(Debug, Default)]
pub(super) struct Sources(Vec<(PromptId, Source)>);

#[derive(Debug)]
struct Source {
    /// What the chip says.
    chip: Box<str>,
    /// The label without the words that named the asker.
    shown: Box<str>,
}

impl Editor {
    /// Says that prompt `id`, if it is open, is asked by `chip`, such as `Page example.com`, and
    /// that `says`, the first such words in its label, named the asker there: its float shows the
    /// chip on its top edge, and the label without them (ADR 0315).
    pub fn set_prompt_source(&mut self, id: PromptId, chip: &str, says: &str) {
        let Some(prompt) = self.prompts.iter().find(|prompt| prompt.id == id) else {
            return;
        };
        let shown = prompt.label.replacen(says, "", 1).into_boxed_str();
        let open: Vec<PromptId> = self.prompts.iter().map(|prompt| prompt.id).collect();
        self.sources
            .0
            .retain(|(at, _)| *at != id && open.contains(at));
        let chip = chip.into();
        self.sources.0.push((id, Source { chip, shown }));
        if self.prompts.last().is_some_and(|prompt| prompt.id == id) {
            self.relayout_prompt();
        }
    }

    /// Marks the prompts the agent channel caused that have no asker yet as the agent's: `Agent`,
    /// their label without [`AGENT_LABEL`] (ADR 0315).
    pub(super) fn note_agent_sources(&mut self) {
        let new: Vec<PromptId> = (self.prompts.iter())
            .filter(|prompt| prompt.from_agent && self.prompt_source(prompt.id).is_none())
            .map(|prompt| prompt.id)
            .collect();
        for id in new {
            self.set_prompt_source(id, "Agent", AGENT_LABEL);
        }
    }

    /// Names the agent that asks prompt `id`, one the agent channel caused: its chip says
    /// `Agent` and `name`, such as a hosted session's (ADR 0315).
    pub fn name_prompt_agent(&mut self, id: PromptId, name: &str) {
        if self
            .prompts
            .iter()
            .any(|prompt| prompt.id == id && prompt.from_agent)
        {
            self.set_prompt_source(id, &format!("Agent {name}"), AGENT_LABEL);
        }
    }

    /// Who asks prompt `id`, if it is open and not the person's own: what its float's chip says.
    pub fn prompt_source(&self, id: PromptId) -> Option<&str> {
        self.source(id).map(|source| &*source.chip)
    }

    /// What `prompt`'s float shows as its label: without the words that named its asker, who is
    /// on the chip (ADR 0315).
    pub fn shown_label<'a>(&'a self, prompt: &'a Prompt) -> &'a str {
        self.source(prompt.id)
            .map_or(prompt.label(), |source| &source.shown)
    }

    fn source(&self, id: PromptId) -> Option<&Source> {
        let open = self.prompts.iter().any(|prompt| prompt.id == id);
        (self.sources.0.iter())
            .find(|(at, _)| *at == id && open)
            .map(|(_, source)| source)
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::Editor;

    #[test]
    fn an_agent_s_question_names_its_asker_on_the_chip_and_keeps_its_label() {
        let mut editor = Editor::default();
        let id = editor
            .ask_for_agent("Save over notes.md?", "save-buffer", ["save", "keep"])
            .unwrap();
        let prompt = editor.prompt().unwrap();
        assert!(
            prompt.label().starts_with("Agent: Save over"),
            "{}",
            prompt.label()
        );
        assert_eq!(editor.prompt_source(id), Some("Agent"));
        assert!(editor.shown_label(prompt).starts_with("Save over"));
    }

    #[test]
    fn an_agent_s_chip_takes_its_name_and_a_person_s_prompt_none() {
        let mut editor = Editor::default();
        let id = editor
            .ask_for_agent("Save over notes.md?", "save-buffer", ["save", "keep"])
            .unwrap();
        editor.name_prompt_agent(id, "worker-3");
        assert_eq!(editor.prompt_source(id), Some("Agent worker-3"));
        assert!(
            editor
                .shown_label(editor.prompt().unwrap())
                .starts_with("Save over")
        );
        let own = editor.ask("Revert notes.md?", "save-buffer").unwrap();
        editor.name_prompt_agent(own, "worker-3");
        assert_eq!(editor.prompt_source(own), None);
    }

    #[test]
    fn a_page_s_question_shows_its_host_on_the_chip() {
        let mut editor = Editor::default();
        let id = editor
            .ask("Page bank.example says: Leave?", "save-buffer")
            .unwrap();
        editor.set_prompt_source(id, "Page bank.example", "Page bank.example says: ");
        let prompt = editor.prompt().unwrap();
        assert_eq!(editor.prompt_source(id), Some("Page bank.example"));
        assert!(editor.shown_label(prompt).starts_with("Leave?"));
        assert!(prompt.label().starts_with("Page bank.example says: "));
    }

    #[test]
    fn a_person_s_own_prompt_has_no_asker() {
        let mut editor = Editor::default();
        let id = editor.ask("Revert notes.md?", "save-buffer").unwrap();
        assert_eq!(editor.prompt_source(id), None);
        let prompt = editor.prompt().unwrap();
        assert_eq!(editor.shown_label(prompt), prompt.label());
    }
}
