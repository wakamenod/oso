//! `space_pull_add` (ADR 0275, step 6a): a space's current orchestrator records a pull request
//! its space waits on, of a trusted repository of the space named as `space_status` names it.
//! It asks no one and changes only oso's record; the read and the add are the person's `+`'s,
//! in `watch`.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - Only the current orchestrator: a worker tells it, and a former one reaches no repository
//!   of the space by name (Q6-1).
//! - Past the calls' own rate (ADR 0178), a session adds at most
//!   [`ADDS_AN_HOUR`](crate::sessions::spaces::pulls::hand) an hour.

use std::path::PathBuf;
use std::time::Instant;

use super::{Caller, Pending};
use crate::app::App;
use crate::app::sessions::watch::PullAsker;
use crate::sessions::spaces::SpaceId;
use crate::sessions::tools::Tool;
use crate::sessions::worktree::jobs::Trust;

/// What an admitted add acts on: its space, and the repository's root with its trust.
type Admitted = (SpaceId, (PathBuf, Trust));

impl App {
    /// `caller`'s `space_pull_add` of pull request `number` of its space's repository `repo`.
    pub(super) fn tool_space_pull_add(
        &mut self,
        pending: Pending,
        tool: &Tool,
        caller: &Caller,
        (repo, number): (&str, u64),
    ) {
        match self.admit_pull_add(tool, caller, (repo, number)) {
            Ok((space, at)) => self.read_pull_to_add(space, at, number, PullAsker::Agent(pending)),
            Err(why) => pending.answer(Err(why)),
        }
    }

    /// The space and the repository, with its trust, that `caller`'s add acts on, counted
    /// toward its rates; or why it is refused.
    fn admit_pull_add(
        &mut self,
        tool: &Tool,
        caller: &Caller,
        (repo, number): (&str, u64),
    ) -> Result<Admitted, String> {
        if !caller.orchestrator() {
            return Err(
                "space_pull_add is for your space's orchestrator: tell it, or the person, which \
                 pull request the space waits on"
                    .to_owned(),
            );
        }
        let acting = self.scoped_caller(caller.clone(), Some(repo))?;
        let space = (acting.own_space().cloned()).ok_or("your session is in no issue space")?;
        let root = (acting.acting_at.clone()).ok_or("that repository is not trusted in oso")?;
        let now = Instant::now();
        if let Some(wait) = self.watch_pull_add_wait(&caller.id, now) {
            return Err(format!(
                "this session added {} pull requests in the last hour; wait {} min",
                crate::sessions::spaces::pulls::ADDS_AN_HOUR,
                wait.as_secs() / 60 + 1
            ));
        }
        self.admit_tool(tool, caller, &format!("{repo}#{number}"))?;
        self.watch_pull_added(&caller.id, now);
        let trust = Trust {
            root,
            trusted: self.trusted_list(),
        };
        Ok((space, (acting.directory, trust)))
    }
}
