//! A local merge of another branch from a git status (ADR 0127, step 3c, part 2): what a
//! merge's plan holds, the question before it, git's arguments and what it says.
//!
//! Must not depend on: `app`, `dispatch`, git or the file system; these are pure functions of
//! names, ids and a child's output, which is untrusted.
//!
//! - The branch is merged by the commit its question named, not by its name, so that a branch
//!   that moved since cannot bring in what the person did not see, and no tag of the same short
//!   name stands in for it. The message is oso's own, written as git's default would name the
//!   branch: "Merge branch 'NAME'", or "Merge remote-tracking branch 'REMOTE/NAME'", with
//!   " into BRANCH" unless that is `main` or `master`.
//! - `--no-ff` makes the merge commit at once with that message (`--no-edit`), as a pull's
//!   `- m` does; `--squash` never commits: it leaves the changes staged for the person's own
//!   `c c`.

use oso_core::editor::row_text;

use super::commit::Head;

/// A merge, planned on the run thread for its question: what is merged, where `HEAD` was, and
/// how many commits it brings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MergePlan {
    /// The branch's name as the prompt listed it: `NAME`, or `REMOTE/NAME` for a remote's.
    pub(crate) name: String,
    /// Whether it is a remote's branch.
    pub(crate) remote: bool,
    /// Its commit when planned, as hex, which is what git merges.
    pub(crate) tip: String,
    /// `HEAD` when planned, which it must still be as git starts.
    pub(crate) head: Head,
    /// The commits it holds that `HEAD` does not: at least one.
    pub(crate) commits: usize,
    /// Whether it squashes, staging the changes without a commit, or merges with `--no-ff`.
    pub(crate) squash: bool,
}

impl MergePlan {
    /// The branch's full ref, which the plan reads its tip from.
    pub(crate) fn full(name: &str, remote: bool) -> String {
        if remote {
            format!("refs/remotes/{name}")
        } else {
            format!("refs/heads/{name}")
        }
    }

    /// The commit's message: as git's default names the branch merged and, but into `main`
    /// or `master`, the one merged into.
    pub(crate) fn message(&self) -> String {
        let kind = if self.remote {
            "remote-tracking branch"
        } else {
            "branch"
        };
        let into = (self.head.branch.as_deref())
            .map(String::from_utf8_lossy)
            .filter(|branch| branch != "main" && branch != "master")
            .map(|branch| format!(" into {branch}"))
            .unwrap_or_default();
        format!("Merge {kind} '{}'{into}", self.name)
    }

    /// git's arguments: the tip after `--`, so that nothing reads as an option.
    pub(crate) fn args(&self) -> Vec<String> {
        let mut words: Vec<String> = if self.squash {
            vec!["merge".into(), "--squash".into()]
        } else {
            vec![
                "merge".into(),
                "--no-ff".into(),
                "--no-edit".into(),
                "--no-log".into(),
                format!("--message={}", self.message()),
            ]
        };
        words.extend(["--".to_owned(), self.tip.clone()]);
        words
    }

    /// What the log and the echo area call it.
    pub(crate) fn title(&self) -> String {
        let how = if self.squash { "--squash" } else { "--no-ff" };
        format!("git merge {how} {}", self.name)
    }

    /// What the echo area says once it went well.
    pub(crate) fn done(&self) -> String {
        let name = row_text(&self.name);
        if self.squash {
            format!("Squashed {name} into the index: c c commits it")
        } else {
            format!("Merged {name}")
        }
    }

    /// The question before it runs: what it merges, into what, and how.
    pub(crate) fn question(&self) -> String {
        let name = row_text(&self.name);
        let into = on(&self.head);
        let commits = match self.commits {
            1 => "1 commit".to_owned(),
            n => format!("{n} commits"),
        };
        let tip = short(&self.tip);
        if self.squash {
            format!(
                "Squash {name} ({tip}, {commits}) into the index on {into}? \
                 Nothing is committed: c c commits it"
            )
        } else {
            format!("Merge {name} ({tip}, {commits}) into {into} with a merge commit?")
        }
    }

    /// Why it may not run with `HEAD` at `now` and the branch at `tip`, if it may not.
    pub(crate) fn moved(&self, now: &Head, tip: Option<&str>) -> Option<String> {
        if *now != self.head {
            return Some(format!(
                "HEAD moved since the question (was {}, now {}): m asks again",
                on(&self.head),
                on(now)
            ));
        }
        (tip != Some(self.tip.as_str())).then(|| {
            format!(
                "{} moved since the question: m asks again",
                row_text(&self.name)
            )
        })
    }

    /// What the echo area says when it failed with `output`, `stopped` if git left a merge to
    /// go on with.
    pub(crate) fn failed(&self, output: &str, stopped: bool) -> String {
        let title = self.title();
        let conflict = (output.lines().map(str::trim_start)).any(|l| l.starts_with("CONFLICT ("));
        if self.squash && conflict {
            return format!(
                "{title} stopped on a conflict: resolve each file, s stages it, and c c commits; \
                 a squash leaves no merge to abort"
            );
        }
        super::sequence::failed(&title, output, stopped)
    }

    /// What the echo area says when the merge commit failed as `HEAD` moved from `began` to
    /// `now` while its hooks ran.
    pub(crate) fn moved_while_hooks_ran(began: &Head, now: &Head) -> String {
        format!(
            "HEAD moved while the hooks ran (was {}, now {}); nothing was merged: m asks again",
            on(began),
            on(now)
        )
    }
}

/// Where `head` is, as a question names it: its branch and short id, or the id alone when
/// detached.
fn on(head: &Head) -> String {
    let id = head.id.as_deref().map_or("no commit", short);
    match head.branch.as_deref() {
        Some(branch) => format!("{} ({id})", row_text(&String::from_utf8_lossy(branch))),
        None => format!("a detached HEAD ({id})"),
    }
}

/// `id`'s first seven characters, as git's short ids read.
fn short(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

#[cfg(test)]
mod tests;
