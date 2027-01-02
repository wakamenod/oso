//! An agent's `tell_person` (ADR 0393): what the person asked a session to tell them, in front of them.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - The rules are `sessions::tells`': this gives them the facts and carries out what they allow.
//! - **It waits for nothing the person does.** It opens nothing, takes no key and moves no window, so it is not held
//!   back while they type, as other calls are (ADR 0085): they are told while they write.
//! - Its words go to the screen alone: never to the log, `*Messages*` or another agent.

use std::time::Instant;

use serde_json::json;

use super::Caller;
use crate::app::App;
use crate::channel::Reply;
use crate::sessions::tells::{News, may_tell, words};
use crate::sessions::tools::Tool;

impl App {
    /// `tell_person` of `text`, a failure if `failed`, from `caller`.
    pub(super) fn tool_tell(
        &mut self,
        tool: &Tool,
        caller: &Caller,
        (text, failed): (&str, bool),
    ) -> Reply {
        may_tell(self.teller(caller.key).ok_or("your session is gone")?)?;
        let words = words(text)?;
        let now = Instant::now();
        (self.hosting.tools.guard)
            .admit(&caller.id, tool.name, "", now)
            .map_err(|refusal| refusal.why())?;
        self.count_notice(&caller.id, now)?;
        self.tell_the_person(caller.key, words, News::Told { failed }, now);
        Ok(json!({ "shown": true }))
    }
}
