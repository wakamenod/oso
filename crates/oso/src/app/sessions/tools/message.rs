//! An agent's `session_message` to a worker (ADR 0370): the message is put where it waits, and goes at once if
//! nothing holds it; and who a session is to one that it would write to, as the app knows them now.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - The rules are `sessions::tools::message`'s and `sessions::native::letters`'s: this gives them the facts and carries out
//!   what they allow.
//! - The call is admitted, and counted, only once it is the caller's to make, as a rename's is.
//! - Only the session that wrote a message is told of it.

use std::time::Instant;

use serde_json::{Value, json};

use super::Caller;
use super::space::Role;
use crate::app::App;
use crate::channel::Reply;
use crate::sessions::hosted::{Hosted, Run};
use crate::sessions::native::letters::{Letter, Outcome, Told};
use crate::sessions::tools::message::{Writable, held_by, outcome_said, sendable, writable};
use crate::sessions::tools::{Tool, quoted};
use crate::sessions::worker::SessionKey;

/// What a sender that no wake reaches is told of how to learn more.
const LOOK: &str =
    "oso does not wake you about it: session_state says what became of it when you need to know";

impl App {
    /// `session_message` of `text` to `session` from `caller`, in the place of its own that waits if `replace`.
    pub(super) fn tool_session_message(
        &mut self,
        tool: &Tool,
        caller: &Caller,
        session: &str,
        (text, replace): (String, bool),
    ) -> Reply {
        let found = self.find_session(Some(caller), session)?;
        let sender = (self.hosting.table().get(caller.key)).ok_or("your session is gone")?;
        writable(self.writable_by(sender, found))?;
        sendable(&text)?;
        let (key, id, name) = (found.key, found.id.clone(), found.name.clone());
        self.admit_tool(tool, caller, id.as_str())?;
        let letter = Letter {
            from: caller.id.clone(),
            text,
        };
        let replaced = self.put_letter(key, letter, replace)?;
        let said = format!("{} writes to {}", quoted(&caller.name), quoted(&name));
        self.say_of_agent(&said, false);
        self.agent_log("session_message: kept");
        let mut reply = (self.message_of(caller, key)).ok_or("that session is gone")?;
        // It could not be written at all: that is no message that waits or went.
        if reply["state"] == "not_sent" {
            return Err(reply["why"]
                .as_str()
                .unwrap_or("it was not sent")
                .to_owned());
        }
        (reply["id"], reply["name"]) = (json!(id.as_str()), json!(name));
        if replaced {
            reply["replaced"] = json!(true);
        }
        if !caller.orchestrator() {
            reply["note"] = json!(LOOK);
        }
        Ok(reply)
    }

    /// What became of `caller`'s own message to session `key`, the newest there: nothing of another's, not even that there is
    /// one, and never its text.
    pub(super) fn message_of(&self, caller: &Caller, key: SessionKey) -> Option<Value> {
        let said = |state: &str, why: &str| json!({ "state": state, "why": why });
        Some(
            match self.letter_said_to(key, &caller.id, Instant::now())? {
                (Told::Waits, why) => said("waits", held_by(why)),
                (Told::Goes | Told::Over(Outcome::Sent), _) => json!({ "state": "sent" }),
                (Told::Over(outcome @ Outcome::Unconfirmed), _) => {
                    said("unconfirmed", outcome_said(outcome))
                }
                (Told::Over(outcome), _) => said("not_sent", outcome_said(outcome)),
            },
        )
    }

    /// What `sessions::tools::message::writable` judges of `sender` writing to `session`.
    pub(in crate::app::sessions) fn writable_by(
        &self,
        sender: &Hosted,
        session: &Hosted,
    ) -> Writable {
        let caller = self.caller_of(sender);
        Writable {
            own: sender.id == session.id,
            worker: session.parent.is_some(),
            senders_child: session.parent.as_ref() == Some(&sender.id),
            senders_worker: caller.orchestrator()
                && (self.workers_space(session))
                    .is_some_and(|space| caller.own_space() == Some(&space)),
            sender_former: (caller.space.as_ref()).is_some_and(|space| space.role == Role::Former),
            from: sender.driver,
            to: session.driver,
            native: session.native,
            runs: matches!(session.run, Run::Starting | Run::Running { .. }),
        }
    }
}
