//! Who a session is to one that it would write to (ADR 0370, section 1), as the app knows them now.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! The rule is `sessions::tools::message`'s.

use super::space::Role;
use crate::app::App;
use crate::sessions::hosted::{Hosted, Run};
use crate::sessions::tools::message::Writable;

impl App {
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
            runs: matches!(session.run, Run::Starting | Run::Running { .. }),
        }
    }
}
