//! Starting the browser for an agent (ADR 0206, "The agent", B6a, the author's choice): an
//! agent's `browser_open` while CEF has not started asks the person, `y` or `n`, as the
//! channel's other questions do, and only `y` starts it and opens the page. CEF's start starts
//! processes, loads the person's extensions and writes their profile, which an agent never does
//! on its own (ADR 0085's `Person`).
//!
//! Must not depend on: CEF; the start is the pages' own, once a page waits.
//!
//! - One question at a time: another agent's `browser_open` meanwhile is refused, to try again
//!   once the person has answered.
//! - The question names the address's host in ASCII only, opens once the person is free, takes
//!   no answer in its first quiet moment, as every question the channel causes, and closes when
//!   its connection goes.

use std::sync::mpsc::Sender;

use oso_core::minibuffer::PromptId;

use super::super::super::App;
use super::super::Phase;
use crate::app::agent::AGENT_VERBS;
use crate::channel::{Connection, Reply};

/// What the agent is told when the person says no.
const REFUSED: &str = "the person did not start the browser; that is their decision: do not reach the same page another way";

/// What the agent is told while another agent's question waits.
const ANOTHER: &str =
    "another agent waits for the person to start the browser: try again once they have answered";

/// A `browser_open` that waits for the person to start the browser.
pub(in crate::app) struct Asked {
    pub(in crate::app) connection: Connection,
    pub(in crate::app) address: String,
    pub(in crate::app) page: Option<u64>,
    pub(in crate::app) reply: Sender<Reply>,
}

/// The question, before and while it is asked.
pub(in crate::app) struct Question {
    asked: Asked,
    prompt: Option<PromptId>,
}

impl App {
    /// Why an agent's page cannot open at all now, if the browser is off for good.
    pub(super) fn browser_off_for_agents(&self) -> Option<String> {
        match &self.browser.engine.borrow().phase {
            Phase::Failed(why) => Some(format!("the browser is off: {why}")),
            Phase::Ended => {
                Some("the browser ended for a restart: it comes back once oso restarts".into())
            }
            _ => None,
        }
    }

    /// Puts `asked`'s question to the person once they are free, unless another waits.
    pub(super) fn ask_to_start_for_agent(&mut self, asked: Asked) {
        if self.browser.agent.start.is_some() {
            let _ = asked.reply.send(Err(ANOTHER.into()));
            return;
        }
        self.browser.agent.start = Some(Question {
            asked,
            prompt: None,
        });
        self.ask_to_start_browser();
    }

    /// After each event: asks the waiting question once the person is free, and takes its
    /// answer once it has closed.
    pub(super) fn ask_to_start_browser(&mut self) {
        let Some(question) = &self.browser.agent.start else {
            return;
        };
        let Some(prompt) = question.prompt else {
            if !self.agent_question_may_open() {
                return;
            }
            let host = super::super::names::host_of(&question.asked.address)
                .unwrap_or_else(|| "a listed site".into());
            let label = format!("An agent asks to start the browser for {host}. Start it?");
            match (self.editor).ask_for_agent(label, "agent-channel-allow", AGENT_VERBS) {
                Ok(id) => {
                    let connection = question.asked.connection;
                    if let Some(question) = &mut self.browser.agent.start {
                        question.prompt = Some(id);
                    }
                    self.note_agent_question(id, connection);
                    self.request_redraw();
                }
                Err(why) => {
                    if let Some(question) = self.browser.agent.start.take() {
                        let _ = question.asked.reply.send(Err(why.to_string()));
                    }
                }
            }
            return;
        };
        if self.editor.prompts().iter().any(|open| open.id() == prompt) {
            return;
        }
        let Some(Question { asked, .. }) = self.browser.agent.start.take() else {
            return;
        };
        if self.editor.take_agent_allowed() {
            self.agent_log("browser_open: the person started the browser");
            self.agent_open_now(asked.connection, asked.address, asked.page, asked.reply);
        } else {
            self.agent_log("browser_open: the person did not start the browser");
            let _ = asked.reply.send(Err(REFUSED.into()));
        }
    }

    /// `connection` went, or every connection with `None`: its question closes unanswered.
    pub(super) fn start_question_gone(&mut self, connection: Option<Connection>) {
        let ours = (self.browser.agent.start.as_ref()).is_some_and(|question| {
            connection.is_none_or(|gone| gone == question.asked.connection)
        });
        if !ours {
            return;
        }
        if let Some(prompt) = self
            .browser
            .agent
            .start
            .take()
            .and_then(|question| question.prompt)
        {
            self.orphan_agent_question(prompt);
        }
    }
}
