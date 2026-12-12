//! Pull requests added to a space's record by hand, and forgotten (ADR 0275, step 6a): the
//! person's `+` and `D` in `*pulls: SPACE*`, and a space's orchestrator's `space_pull_add`,
//! which `tools` admits and hands here.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! Nothing here waits on `gh`: the one `gh pr view` of an add runs on the worktree jobs'
//! threads, in the trusted repository, and its answer comes back as a report.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::app::App;
use crate::app::sessions::tools::Pending;
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::{AddRate, Added, for_agent, parse_added};
use crate::sessions::spaces::stored::now_ms;
use crate::sessions::worktree::jobs::Trust;
use crate::vcs::pr::status::PullStatus;

/// The adds whose `gh pr view` runs, by the job's token, and the agents' rate.
#[derive(Debug, Default)]
pub(in crate::app) struct PullAdds {
    waiting: HashMap<u64, Adding>,
    rate: AddRate,
}

/// One add whose read runs.
#[derive(Debug)]
struct Adding {
    space: SpaceId,
    root: PathBuf,
    number: u64,
    /// The agent's call that waits for it; `None` for the person's `+`.
    call: Option<Pending>,
}

impl App {
    /// `+` in a list: the pull request `typed` names, `NUMBER` or `REPO#NUMBER`, read to be
    /// added to the list's space.
    pub(in crate::app) fn add_space_pull(&mut self, typed: &str) {
        let Some(at) = self.list_here() else {
            return self.editor.message("Not in a *pulls* buffer");
        };
        let Some(space) = self.watch.pulls_lists[at].space.clone() else {
            return (self.editor).message("This list is every space's: + adds in one space's list");
        };
        let Some((repo, number)) = parse_added(typed) else {
            return self.editor.message("Type a number, or REPO#NUMBER");
        };
        let Some(spot) = self.watch.spaces.find(&space) else {
            return self.editor.message("That space is gone");
        };
        let members = self.watch.spaces.member_names(spot);
        let root = match (repo, members.as_slice()) {
            (None, [(_, root)]) => root.clone(),
            (None, _) => {
                let names: Vec<&str> = members.iter().map(|(name, _)| name.as_str()).collect();
                return self.editor.message(format!(
                    "The space has {} repositories: type REPO#NUMBER, REPO one of {}",
                    names.len(),
                    names.join(", ")
                ));
            }
            (Some(repo), _) => match members.iter().find(|(name, _)| name == repo) {
                Some((_, root)) => root.clone(),
                None => {
                    return self.editor.message(format!(
                        "No repository of the space is called {}",
                        crate::git::printable(repo, 60)
                    ));
                }
            },
        };
        let Some(trust) = self.trusted_project(&root) else {
            return self.editor.message(format!(
                "Not added: no trusted project of {} is open, and gh runs only in one",
                root.display()
            ));
        };
        self.editor.message(format!("Reading PR #{number}\u{2026}"));
        self.read_pull_to_add(space, (root, trust), number, None);
    }

    /// Reads pull request `number` of the repository at `root`, under `trust`, to add it to
    /// `space`'s record; `call`, an agent's, is answered once it is.
    pub(in crate::app) fn read_pull_to_add(
        &mut self,
        space: SpaceId,
        (root, trust): (PathBuf, Trust),
        number: u64,
        call: Option<Pending>,
    ) {
        // One the space keeps already is said so from the record, with no `gh`.
        let kept = (self.watch.pulls.of_space(&space))
            .find(|pull| pull.root == root && pull.number == number);
        if let Some(pull) = kept {
            match call {
                Some(call) => {
                    let mut reply = for_agent(pull);
                    reply["added"] = serde_json::json!(false);
                    call.answer(Ok(reply));
                }
                None => (self.editor).message(format!("PR #{number} is the space's already")),
            }
            return;
        }
        let token = self.worktree_token();
        let adding = Adding {
            space,
            root,
            number,
            call,
        };
        self.watch.pull_adds.waiting.insert(token, adding);
        self.worktree_jobs().pull_view(token, trust, number);
    }

    /// What `gh pr view` said of an add's pull request: added, or why not, said to whoever
    /// asked.
    pub(in crate::app) fn pull_viewed(
        &mut self,
        token: u64,
        read: Result<(String, PullStatus), String>,
    ) {
        let Some(adding) = self.watch.pull_adds.waiting.remove(&token) else {
            return;
        };
        let number = adding.number;
        let added = read
            .map_err(|why| format!("PR #{number} was not read: {why}"))
            .and_then(|(repo, status)| {
                let at = (repo.as_str(), adding.root.as_path());
                let added = (self.watch.pulls).add_by_hand(&adding.space, at, &status, now_ms())?;
                Ok((repo, added))
            });
        let kept = (added.as_ref().ok()).and_then(|(repo, _)| {
            self.watch
                .pulls
                .of_space_numbered(&adding.space, repo, number)
        });
        let reply = match (&added, kept) {
            (Ok((_, added)), Some(pull)) => {
                let mut reply = for_agent(pull);
                reply["added"] = serde_json::json!(*added == Added::New);
                Ok(reply)
            }
            (Err(why), _) => Err(why.clone()),
            (Ok(_), None) => Err(format!("PR #{number} was not kept")),
        };
        if let Some(call) = adding.call {
            call.answer(reply);
        } else {
            let said = match &added {
                Ok((_, Added::New)) => format!("Added PR #{number}: the space waits on it too"),
                Ok((_, Added::Already)) => format!("PR #{number} is the space's already"),
                Err(why) => why.clone(),
            };
            self.editor.message(said);
        }
        self.lay_out_pulls_lists();
        self.watch.stale = true;
        self.request_redraw();
    }

    /// How long `session` waits before its next `space_pull_add` at `now`, if it must.
    pub(in crate::app) fn watch_pull_add_wait(
        &self,
        session: &SessionId,
        now: Instant,
    ) -> Option<Duration> {
        self.watch.pull_adds.rate.wait(session, now)
    }

    /// `session`'s `space_pull_add` went ahead at `now`, for its rate.
    pub(in crate::app) fn watch_pull_added(&mut self, session: &SessionId, now: Instant) {
        self.watch.pull_adds.rate.added(session, now);
    }

    /// `D` in a list: the pull request at point forgotten, in its space's record.
    pub(super) fn forget_space_pull(&mut self, repo: &str, number: u64) {
        let Some(space) = self.watch.pulls.space_of(repo, number) else {
            return self.editor.message(format!("PR #{number} is not kept"));
        };
        let Some(gone) = self.watch.pulls.forget(&space, repo, number) else {
            return self.editor.message(format!("PR #{number} is not kept"));
        };
        self.editor.message(if gone.by_hand {
            format!("Forgot PR #{number}")
        } else {
            format!(
                "Forgot PR #{number}: one a worktree's branch opened comes back at a read while \
                 the worktree is there"
            )
        });
        self.lay_out_pulls_lists();
        self.watch.stale = true;
    }
}
