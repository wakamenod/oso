//! Pull requests added to a space's record by hand, and forgotten (ADR 0275, step 6a): the
//! person's `+` and `D` in `*pulls: SPACE*`, and a space's orchestrator's `space_pull_add`,
//! which `tools` admits and hands here.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! Nothing here waits on `gh`: the one `gh pr view` of an add runs on the worktree jobs'
//! threads, in the trusted repository, and its answer comes back as a report.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::app::App;
use crate::app::sessions::tools::Pending;
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::named::{Named, Typed, at_once, parse_added, which};
use crate::sessions::spaces::pulls::view::NotAdded;
use crate::sessions::spaces::pulls::{AddRate, Added, for_agent};
use crate::sessions::spaces::stored::now_ms;
use crate::sessions::worktree::jobs::Trust;
use crate::vcs::pr::status::PullStatus;

/// The adds whose repository is looked for and those whose `gh pr view` runs, by the job's
/// token, and the agents' rate.
#[derive(Debug, Default)]
pub(in crate::app) struct PullAdds {
    naming: HashMap<u64, Naming>,
    waiting: HashMap<u64, Adding>,
    rate: AddRate,
}

/// One add whose read runs.
#[derive(Debug)]
struct Adding {
    space: SpaceId,
    root: PathBuf,
    number: u64,
    asker: Asker,
}

/// Who asked for an add.
#[derive(Debug)]
pub(in crate::app) enum Asker {
    /// The person's `+`, with what they typed.
    Person(String),
    /// An agent's call, which waits for it.
    Agent(Pending),
}

/// One `+` that waits for what its repositories' remotes name.
#[derive(Debug)]
struct Naming {
    space: SpaceId,
    typed: String,
    wanted: Typed,
    /// The space's repositories, by their names in it and their roots.
    members: Vec<(String, PathBuf)>,
}

impl App {
    /// `+` in a list: the pull request `typed` names, by its number, `REPO#NUMBER` or its
    /// address, read to be added to the list's space. Why it was not stands in the list.
    pub(in crate::app) fn add_space_pull(&mut self, typed: &str) {
        let Some(at) = self.list_here() else {
            return self.editor.message("Not in a *pulls* buffer");
        };
        let Some(space) = self.watch.pulls_lists[at].space.clone() else {
            return (self.editor).message("This list is every space's: + adds in one space's list");
        };
        self.watch.pulls_lists[at].not_added = None;
        if let Err(why) = self.start_add(&space, typed) {
            self.say_not_added(&space, typed, why);
        }
        self.lay_out_pulls_lists();
    }

    /// Reads the pull request `typed` names in `space`, at once where the space's own names say
    /// in which repository it is, else once git said what their remotes name.
    fn start_add(&mut self, space: &SpaceId, typed: &str) -> Result<(), Vec<String>> {
        let wanted = parse_added(typed).ok_or_else(|| {
            vec!["type a number, REPO#NUMBER or the pull request's address".to_owned()]
        })?;
        let spot = self.watch.spaces.find(space);
        let spot = spot.ok_or_else(|| vec!["that space is gone".to_owned()])?;
        let members = self.watch.spaces.member_names(spot);
        let names: Vec<String> = members.iter().map(|(name, _)| name.clone()).collect();
        if let Some(at) = at_once(wanted.repo.as_ref(), &names) {
            return self.add_from(space, typed, (&members[at].1, wanted.number));
        }
        let ids = [space.clone()];
        let trusted: Vec<(PathBuf, Trust)> = (members.iter())
            .filter_map(|(_, root)| Some((root.clone(), self.trust_to_read(&ids, root)?)))
            .collect();
        let naming = Naming {
            space: space.clone(),
            typed: typed.to_owned(),
            wanted,
            members,
        };
        if naming.wanted.repo.is_none() || trusted.is_empty() {
            return self.add_named(&naming, &[]);
        }
        let token = self.worktree_token();
        self.watch.pull_adds.naming.insert(token, naming);
        self.worktree_jobs().remotes_named(token, trusted);
        self.editor
            .message("Reading what the repositories' remotes name\u{2026}");
        Ok(())
    }

    /// What the remotes of an add's repositories name on GitHub came, by their roots.
    pub(in crate::app) fn remotes_named(
        &mut self,
        token: u64,
        found: &[(PathBuf, Option<String>)],
    ) {
        let Some(naming) = self.watch.pull_adds.naming.remove(&token) else {
            return;
        };
        if let Err(why) = self.add_named(&naming, found) {
            self.say_not_added(&naming.space, &naming.typed, why);
        }
        self.lay_out_pulls_lists();
        self.request_redraw();
    }

    /// Reads `naming`'s pull request in the repository it means, as `found` names them.
    fn add_named(
        &mut self,
        naming: &Naming,
        found: &[(PathBuf, Option<String>)],
    ) -> Result<(), Vec<String>> {
        let repos: Vec<Named> = (naming.members.iter())
            .map(|(name, root)| Named {
                name: name.clone(),
                github: (found.iter().find(|(at, _)| at == root)).and_then(|(_, g)| g.clone()),
            })
            .collect();
        let at = which(naming.wanted.repo.as_ref(), &repos)?;
        let root = &naming.members[at].1;
        self.add_from(&naming.space, &naming.typed, (root, naming.wanted.number))
    }

    /// Reads pull request `number` of `space`'s repository at `root`, which `typed` named.
    fn add_from(
        &mut self,
        space: &SpaceId,
        typed: &str,
        (root, number): (&Path, u64),
    ) -> Result<(), Vec<String>> {
        let trust = self.trust_to_read(std::slice::from_ref(space), root);
        let trust = trust.ok_or_else(|| {
            let root = root.display();
            vec![format!(
                "oso does not trust {root}, and gh runs only in a trusted repository"
            )]
        })?;
        self.editor.message(format!("Reading PR #{number}\u{2026}"));
        let asker = Asker::Person(typed.to_owned());
        self.read_pull_to_add(space.clone(), (root.to_owned(), trust), number, asker);
        Ok(())
    }

    /// Says why `typed` was not added to `space`, in the echo area and in the space's list,
    /// where it stands until the next `+`, `g` or opening.
    fn say_not_added(&mut self, space: &SpaceId, typed: &str, why: Vec<String>) {
        let not_added = NotAdded {
            typed: typed.trim().to_owned(),
            why,
        };
        self.editor.message(not_added.said());
        let mut lists = self.watch.pulls_lists.iter_mut();
        if let Some(list) = lists.find(|list| list.space.as_ref() == Some(space)) {
            list.not_added = Some(not_added);
        }
    }

    /// Reads pull request `number` of the repository at `root`, under `trust`, to add it to
    /// `space`'s record; `asker` is told once it is, or why not.
    pub(in crate::app) fn read_pull_to_add(
        &mut self,
        space: SpaceId,
        (root, trust): (PathBuf, Trust),
        number: u64,
        asker: Asker,
    ) {
        // One the space keeps already is said so from the record, with no `gh`.
        let kept = (self.watch.pulls.of_space(&space))
            .find(|pull| pull.root == root && pull.number == number);
        if let Some(pull) = kept {
            match asker {
                Asker::Agent(call) => {
                    let mut reply = for_agent(pull);
                    reply["added"] = serde_json::json!(false);
                    call.answer(Ok(reply));
                }
                Asker::Person(_) => {
                    (self.editor).message(format!("PR #{number} is the space's already"));
                }
            }
            return;
        }
        let token = self.worktree_token();
        let adding = Adding {
            space,
            root,
            number,
            asker,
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
        match (adding.asker, added) {
            (Asker::Agent(call), _) => call.answer(reply),
            (Asker::Person(_), Ok((_, Added::New))) => {
                (self.editor).message(format!("Added PR #{number}: the space waits on it too"))
            }
            (Asker::Person(_), Ok((_, Added::Already))) => {
                (self.editor).message(format!("PR #{number} is the space's already"));
            }
            (Asker::Person(typed), Err(why)) => {
                self.say_not_added(&adding.space, &typed, vec![why]);
            }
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
