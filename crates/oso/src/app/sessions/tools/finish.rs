//! `space_finish` (ADR 0275, step 6b): any hosted session asks the person to finish an open
//! space, its own or another, as their `space-finish` does. The plan is the request (Q6-2 (B)):
//! it is shown to the person, who may mark it, then says `y` or `n` to its one question; `q`,
//! killing the plan or showing another buffer in its place refuses it. What is done is `space-finish`'s,
//! in `spaces::finish`; this only admits the call.
//!
//! Must not depend on: key presses or how a frame is drawn.

use super::{Caller, Pending};
use crate::app::App;
use crate::sessions::spaces::edit::NotNamed;
use crate::sessions::tools::{Tool, quoted};

impl App {
    /// `caller`'s `space_finish` of the open space called `space`.
    pub(super) fn tool_space_finish(
        &mut self,
        pending: Pending,
        tool: &Tool,
        caller: &Caller,
        space: &str,
    ) {
        match self.admit_finish(tool, caller, space) {
            Ok(at) => {
                let own = self.in_space(caller.key, at);
                self.agent_finish(at, pending, (caller.key, &caller.name), own);
            }
            Err(why) => pending.answer(Err(why)),
        }
    }

    /// The open space `caller`'s finish names, counted toward its rate; or why it is refused.
    fn admit_finish(&mut self, tool: &Tool, caller: &Caller, space: &str) -> Result<usize, String> {
        self.admit_tool(tool, caller, space)?;
        let at = match self.watch.spaces().open_named(space) {
            Ok(at) => at,
            Err(NotNamed::Nothing) => {
                return Err(format!("no open space is called {}", quoted(space)));
            }
            Err(NotNamed::Several) => {
                return Err(format!(
                    "two open spaces are called {}: only the person finishes one of them",
                    quoted(space)
                ));
            }
        };
        if let Some(why) = self.permanent_refusal(at) {
            return Err(why);
        }
        if let Some(why) = self.finish_busy() {
            return Err(why);
        }
        // The plan takes the person's window: only once they are free, as a question waits.
        if !self.agent_question_may_open() {
            return Err("the person is busy; try again in a moment".to_owned());
        }
        Ok(at)
    }
}
