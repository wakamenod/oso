//! What the editor knows of the agent channel (ADR 0085): whether it is on and whether an
//! agent is connected, for the modeline; what a person asked of it, for the host; the
//! prompts the channel caused, labelled for the person; `*Agent*`, the list of what was
//! asked over it; and `*Browser log*`, what agents did in pages (ADR 0206, B6a).
//!
//! Must not depend on: sockets, threads or the host's channel; the host says what holds, and
//! takes what was asked.

use super::Editor;
use crate::buffer::{Buffer, BufferId, ChangedBy};
use crate::frame::FloatFamily;
use crate::minibuffer::{self, Kind, PromptError, PromptId};

use super::sources::{AGENT, chip_cells};

/// The name of the internal buffer that lists the channel's requests.
pub(crate) const AGENT_LOG: &str = "*Agent*";

/// What a label of a prompt the channel caused starts with, after its depth, so that the
/// person can tell it from oso's own.
pub(crate) const AGENT_LABEL: &str = "Agent: ";

/// The label a prompt of `kind` shows for `label`, at `depth` from 1: a question's ends with
/// its keys, and one the channel caused, `from_agent`, starts with [`AGENT_LABEL`].
pub(super) fn prompt_label(
    mut label: String,
    kind: Kind,
    from_agent: bool,
    depth: usize,
) -> String {
    if let Kind::Question { third, .. } = kind {
        label.push_str(minibuffer::question_end(third.is_some()));
    }
    if from_agent {
        label.insert_str(0, AGENT_LABEL);
    }
    if depth > 1 {
        label = format!("[{depth}] {label}");
    }
    label
}

/// The most rows `*Agent*` keeps; the oldest goes first.
pub(crate) const MAX_AGENT_LOG: usize = 1000;

/// The name of the internal buffer that lists what agents did in pages (ADR 0206, B6a).
pub(crate) const BROWSER_LOG: &str = "*Browser log*";

/// Whether the agent channel is on, for the modeline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentChannel {
    /// Off, as it starts.
    #[default]
    Off,
    /// On, with no agent connected.
    On,
    /// An agent the person let in is connected.
    Connected,
}

/// The editor's part of the agent channel.
#[derive(Debug, Default)]
pub(super) struct Agent {
    status: AgentChannel,
    /// The person ran a command to turn it on or off, for the host.
    request: Option<bool>,
    /// The person answered `y` to a connection's question, for the host.
    allowed: bool,
    /// A command runs for the channel now: the prompts it opens are the agent's.
    running: bool,
    /// The person just answered `y` to a question the agent caused, so what the answer runs
    /// is the agent's too.
    answered: bool,
    /// The dispatcher took that answer: the next run for the agent is what it runs, with the
    /// person there, so its questions open at once.
    follows: bool,
    /// What runs for the agent now is what the person's `y` runs.
    person_there: bool,
    log: Option<BufferId>,
    /// `*Browser log*`, once something was logged there.
    browser_log: Option<BufferId>,
    /// The open marks the person's commands let go, for the host (ADR 0118).
    pub(super) released: Vec<(BufferId, crate::buffer::Starts)>,
    /// `⚠ Agent asks` blinks off now, as the host says (ADR 0315, as amended).
    asks_dark: bool,
}

impl Editor {
    /// Whether the agent channel is on, and whether an agent is connected.
    pub fn agent_channel(&self) -> AgentChannel {
        self.agent.status
    }

    /// The host says whether the channel is on and an agent connected.
    pub fn set_agent_channel(&mut self, status: AgentChannel) {
        self.agent.status = status;
    }

    /// The host says whether `⚠ Agent asks` blinks off now: it is drawn as blanks as wide, so
    /// nothing after it moves (ADR 0315, as amended), and its text stays.
    pub fn set_agent_asks_dark(&mut self, dark: bool) {
        self.agent.asks_dark = dark;
    }

    /// A command asks the host to turn the channel on or off.
    pub fn request_agent_channel(&mut self, on: bool) {
        self.agent.request = Some(on);
    }

    /// What a command asked of the channel since the host last looked.
    pub fn take_agent_channel_request(&mut self) -> Option<bool> {
        self.agent.request.take()
    }

    /// The person let the waiting connection in, by answering its question.
    pub fn allow_agent(&mut self) {
        self.agent.allowed = true;
    }

    /// Whether the person let the waiting connection in since the host last looked.
    pub fn take_agent_allowed(&mut self) -> bool {
        std::mem::take(&mut self.agent.allowed)
    }

    /// Runs `work` as the agent channel's: each prompt it opens is the agent's, and its label
    /// starts with `Agent: `, after its depth (ADR 0085).
    ///
    /// Each buffer visiting a file whose text `work` changed is marked as the agent's
    /// ([`ChangedBy::Agent`]), so that an Org file asks before it tangles again (ADR 0228, Q11).
    pub fn for_agent<R>(&mut self, work: impl FnOnce(&mut Self) -> R) -> R {
        let revisions: Vec<(BufferId, u64)> = (self.buffers.iter())
            .filter(|(_, buffer)| buffer.path().is_some())
            .map(|(id, buffer)| (*id, buffer.revision()))
            .collect();
        let outer = std::mem::replace(&mut self.agent.running, true);
        let follows = std::mem::take(&mut self.agent.follows);
        let there = self.agent.person_there;
        self.agent.person_there |= follows;
        let out = work(self);
        self.agent.running = outer;
        self.agent.person_there = there;
        self.note_agent_sources();
        for (id, revision) in revisions {
            if let Some(buffer) = self.buffer_mut(id)
                && buffer.revision() != revision
            {
                buffer.note_changed_by(ChangedBy::Agent);
            }
        }
        out
    }

    /// Whether what runs now runs for the agent channel: a command it ran, or the command
    /// the person's `y` to its question runs.
    pub fn runs_for_agent(&self) -> bool {
        self.agent.running
    }

    /// The question just answered `y` was the agent's.
    pub(super) fn note_agents_answer(&mut self, agents: bool) {
        self.agent.answered = agents;
    }

    /// Whether the question just answered `y` was the agent's, once, for the dispatcher to
    /// run its command as the agent's. The next [`Self::for_agent`] runs it with the person
    /// there: the questions it asks open at once.
    pub fn take_agents_answer(&mut self) -> bool {
        let answered = std::mem::take(&mut self.agent.answered);
        self.agent.follows = answered;
        answered
    }

    /// Whether what runs for the agent now is what the person's `y` to its question runs: they
    /// are there, so a question it asks opens at once (ADR 0315).
    pub(super) fn agent_answer_runs(&self) -> bool {
        self.agent.person_there
    }

    /// Asks `question` for the agent channel, as [`Self::ask_with`] does, as a prompt that is
    /// the agent's. Forgets an earlier `y` first, so that only this question's answer counts.
    ///
    /// # Errors
    ///
    /// As [`Self::ask_with`].
    pub fn ask_for_agent(
        &mut self,
        question: impl Into<String>,
        yes: &'static str,
        verbs: [&'static str; 2],
    ) -> Result<PromptId, PromptError> {
        self.agent.allowed = false;
        self.for_agent(|editor| editor.ask_with(question, yes, verbs))
    }

    /// Withholds prompt `id`'s label from agents, if it is open: the agent channel's state
    /// then says only that its label is withheld (ADR 0248). For a question whose label quotes
    /// what no agent may read.
    pub fn withhold_prompt_label_from_agents(&mut self, id: PromptId) {
        let mut asked = self.prompts.iter_mut().chain(&mut self.waiting.0);
        if let Some(prompt) = asked.find(|prompt| prompt.id == id) {
            prompt.label_withheld = true;
        }
    }

    /// Whether `question`, asked now with [`Self::ask_for_agent`] and `verbs`, would show whole
    /// in the frame as it is, not cut with `…`: for a question whose every word the person
    /// must see before answering, as an address an agent shows them (ADR 0206).
    pub fn agent_question_fits(&self, question: &str, verbs: [&'static str; 2]) -> bool {
        self.question_shows_whole(question, verbs, true)
    }

    /// Whether `question`, asked now with [`Self::ask_with`] and `verbs`, would show whole in
    /// the frame as it is: [`Self::agent_question_fits`] for a question of the person's own.
    pub fn question_fits(&self, question: &str, verbs: [&'static str; 2]) -> bool {
        self.question_shows_whole(question, verbs, false)
    }

    fn question_shows_whole(
        &self,
        question: &str,
        verbs: [&'static str; 2],
        from_agent: bool,
    ) -> bool {
        let kind = Kind::Question {
            yes: "",
            verbs,
            third: None,
            no: None,
        };
        let depth = self.prompts.len() + 1;
        let family = match from_agent {
            true => FloatFamily::Request,
            false => FloatFamily::Ask,
        };
        let laid = |from_agent| {
            let label = prompt_label(question.to_owned(), kind, from_agent, depth);
            minibuffer::layout(self.float_anchor(family), &label, kind, None)
        };
        // The agent's float names it on a chip, or in its label where the chip has no room
        // (ADR 0315, as amended).
        let named = laid(false);
        let on_chip = !from_agent || chip_cells(&named, AGENT).is_some();
        !named.label_cut && (on_chip || !laid(true).label_cut)
    }

    /// Adds a row to `*Agent*`, which is made the first time. `row` is one line, which the
    /// caller builds from what it may show: never a text argument or buffer text.
    pub fn agent_log(&mut self, row: &str) {
        let id = match self.agent.log {
            Some(id) if self.buffer(id).is_some() => id,
            _ => {
                let id = self.add_buffer(Buffer::internal(AGENT_LOG));
                self.agent.log = Some(id);
                id
            }
        };
        let row: String = row
            .chars()
            .map(|c| if c == '\n' { ' ' } else { c })
            .collect();
        self.add_row(id, &row, super::messages::Keep::Rows(MAX_AGENT_LOG));
    }

    /// Adds a row to `*Browser log*`, which is made the first time, withheld from agents, as
    /// its rows name the sites agents' pages went to (ADR 0206, B6a). It keeps as many rows as
    /// `*Agent*`. `row` is one line, which the caller builds: never text an agent typed.
    pub fn browser_log(&mut self, row: &str) {
        let id = match self.agent.browser_log {
            Some(id) if self.buffer(id).is_some() => id,
            _ => {
                let mut buffer = Buffer::internal(BROWSER_LOG);
                buffer.withhold_from_agents();
                let id = self.add_buffer(buffer);
                self.agent.browser_log = Some(id);
                id
            }
        };
        let row: String = row
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        self.add_row(id, &row, super::messages::Keep::Rows(MAX_AGENT_LOG));
    }

    /// The buffer `*Browser log*`, once something was logged there.
    pub(super) fn browser_log_buffer(&self) -> Option<BufferId> {
        self.agent.browser_log
    }

    /// The buffer `*Agent*`, once something was logged there.
    pub(super) fn agent_log_buffer(&self) -> Option<BufferId> {
        self.agent.log
    }

    /// What the frame's agent mark says where `frame_segments` show: an agent's question that waits
    /// for the person first (ADR 0315), else `Agent` while the channel is on; and whether it is a
    /// waiting question's that blinks off now (ADR 0315, as amended).
    pub(super) fn agent_mark(
        &self,
        frame_segments: bool,
        channel: super::AgentChannel,
    ) -> (&'static str, bool) {
        match () {
            () if !frame_segments => ("", false),
            () if !self.waiting_prompts().is_empty() => (AGENT_ASKS, self.agent.asks_dark),
            () if channel == super::AgentChannel::Off => ("", false),
            () => (super::status::AGENT, false),
        }
    }
}

/// What [`super::Status::agent`] says while an agent's question waits for the person, with the
/// key that goes to it (ADR 0315).
pub(crate) const AGENT_ASKS: &str = "⚠ Agent asks · C-c C-j  ";

/// What is drawn for [`AGENT_ASKS`] while it blinks off: as many blanks as it has cells.
pub(crate) const AGENT_ASKS_DARK: &str = "                        ";

#[cfg(test)]
mod tests {
    use super::{AGENT_ASKS, AGENT_ASKS_DARK, AGENT_LOG, AgentChannel, BROWSER_LOG, MAX_AGENT_LOG};
    use crate::buffer::{Buffer, ChangedBy, Replacement};
    use crate::editor::Editor;

    #[test]
    fn the_asks_mark_blinks_off_to_blanks_as_wide() {
        use crate::minibuffer::cells_of;
        assert_eq!(cells_of(AGENT_ASKS_DARK), cells_of(AGENT_ASKS));
        assert!(AGENT_ASKS_DARK.chars().all(|c| c == ' '));
    }

    #[test]
    fn a_file_buffer_the_agent_changed_is_marked_as_the_agents_until_forgotten() {
        let mut editor = Editor::default();
        let visiting = |path: &str| {
            let mut buffer = Buffer::visiting(path.into());
            buffer.finish_empty();
            buffer
        };
        let notes = editor.add_buffer(visiting("/tmp/notes.org"));
        let other = editor.add_buffer(visiting("/tmp/other.org"));
        let unnamed = editor.add_buffer(Buffer::from_text("scratch", ""));
        let insert = |text| [Replacement { range: 0..0, text }];
        editor.apply_edits(notes, &insert("typed ")).unwrap();
        assert_eq!(
            editor.buffer(notes).unwrap().changed_by(),
            None,
            "the person's"
        );
        editor.for_agent(|editor| {
            editor.apply_edits(notes, &insert("agent ")).unwrap();
            editor.apply_edits(unnamed, &insert("agent ")).unwrap();
        });
        let changed_by = |editor: &Editor, id| editor.buffer(id).unwrap().changed_by();
        assert_eq!(changed_by(&editor, notes), Some(ChangedBy::Agent));
        assert_eq!(changed_by(&editor, other), None, "unchanged");
        assert_eq!(changed_by(&editor, unnamed), None, "no file");
        let buffer = editor.buffer_mut(notes).unwrap();
        buffer.note_changed_by(ChangedBy::Outside);
        assert_eq!(
            buffer.changed_by(),
            Some(ChangedBy::Agent),
            "the agent's is kept"
        );
        buffer.forget_changed_by();
        assert_eq!(buffer.changed_by(), None);
        buffer.note_changed_by(ChangedBy::Outside);
        assert_eq!(buffer.changed_by(), Some(ChangedBy::Outside));
    }

    #[test]
    fn a_prompt_the_agent_caused_says_so_after_its_depth() {
        let mut editor = Editor::default();
        editor.for_agent(|editor| editor.ask("Save over notes.md?", "save-buffer").unwrap());
        assert!(
            editor.prompt().is_none(),
            "it waits for the person (ADR 0315)"
        );
        editor.open_waiting_prompt().unwrap();
        let prompt = editor.prompt().unwrap();
        assert!(prompt.from_agent());
        assert_eq!(prompt.label(), "Agent: Save over notes.md? (y or n)");

        editor.ask("Exit?", "save-buffers-kill-terminal").unwrap();
        assert!(!editor.prompt().unwrap().from_agent(), "a person's own");
        editor
            .ask_for_agent("Let it in?", "agent-channel-allow", ["allow", "refuse"])
            .unwrap();
        editor.open_waiting_prompt().unwrap();
        assert_eq!(
            editor.prompt().unwrap().label(),
            "[3] Agent: Let it in? (y or n)"
        );
    }

    #[test]
    fn asking_for_the_agent_forgets_an_earlier_yes() {
        let mut editor = Editor::default();
        editor.allow_agent();
        editor
            .ask_for_agent("Let it in?", "agent-channel-allow", ["allow", "refuse"])
            .unwrap();
        assert!(!editor.take_agent_allowed());
    }

    #[test]
    fn requests_and_answers_are_taken_once() {
        let mut editor = Editor::default();
        assert_eq!(editor.agent_channel(), AgentChannel::Off);
        editor.request_agent_channel(true);
        assert_eq!(editor.take_agent_channel_request(), Some(true));
        assert_eq!(editor.take_agent_channel_request(), None);
        editor.allow_agent();
        assert!(editor.take_agent_allowed());
        assert!(!editor.take_agent_allowed());
        editor.set_agent_channel(AgentChannel::Connected);
        assert_eq!(editor.agent_channel(), AgentChannel::Connected);
    }

    #[test]
    fn the_log_keeps_one_row_per_request_and_drops_the_oldest() {
        let mut editor = Editor::default();
        assert_eq!(editor.agent_log_buffer(), None);
        for n in 0..=MAX_AGENT_LOG {
            editor.agent_log(&format!("run forward-char {n}\nok"));
        }
        let id = editor.agent_log_buffer().unwrap();
        let buffer = editor.buffer(id).unwrap();
        assert_eq!(buffer.name(), AGENT_LOG);
        let text = buffer.text().to_string();
        assert_eq!(text.lines().count(), MAX_AGENT_LOG);
        assert!(text.starts_with("run forward-char 1 ok\n"), "{text:.40}");
        assert!(text.ends_with(&format!("run forward-char {MAX_AGENT_LOG} ok\n")));
    }

    #[test]
    fn the_browser_log_is_one_row_each_and_withheld_from_agents() {
        let mut editor = Editor::default();
        editor.browser_log("browser_open *web: docs.rs* https://docs.rs/\u{7}x\nok");
        let id = editor.buffer_named(BROWSER_LOG).unwrap();
        let buffer = editor.buffer(id).unwrap();
        assert!(buffer.withheld_from_agents());
        assert_eq!(
            buffer.text().to_string(),
            "browser_open *web: docs.rs* https://docs.rs/ x ok\n"
        );
        editor.browser_log("browser_close *web: docs.rs* ok");
        assert_eq!(editor.buffer_named(BROWSER_LOG), Some(id));
        assert_eq!(
            editor
                .buffer(id)
                .unwrap()
                .text()
                .to_string()
                .lines()
                .count(),
            2
        );
    }
}
