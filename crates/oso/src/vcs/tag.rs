//! Tags from a git status (ADR 0127, step 3c, part 3): deleting a local tag, pushing one to a
//! remote and deleting one from a remote, each after a question; what each reads, runs and
//! says.
//!
//! Must not depend on: `app`, `dispatch`, git or the file system; these are pure functions of
//! names, ids and a child's output, which is untrusted.
//!
//! - A tag's name passes the branch's filter ([`super::remote::check_branch`]) before git sees
//!   it, and goes to git in full, `refs/tags/NAME`, so that no branch of the same name stands
//!   in for it.
//! - Each acts on the id its question named: a local delete gives git that id as the ref's old
//!   value, so that git refuses atomically once the tag moved; a push is refused once the local
//!   tag moved; a remote's delete leases the remote's id, read with `ls-remote` for the
//!   question, so that git refuses once the remote's tag moved.
//! - A push never forces: a remote that has the tag on another object keeps it.

use oso_core::editor::row_text;

/// What a tag's head does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TagAct {
    /// Delete a local tag (`t k`).
    Delete,
    /// Push a tag to a remote (`t p`).
    Push,
    /// Delete a tag from a remote (`t K`).
    DeleteRemote,
}

impl TagAct {
    /// The keys that ask again, as the echo area names them.
    fn keys(self) -> &'static str {
        match self {
            Self::Delete => "t k",
            Self::Push => "t p",
            Self::DeleteRemote => "t K",
        }
    }

    /// Whether it needs a remote.
    pub(crate) fn remote(self) -> bool {
        self != Self::Delete
    }
}

/// What the run thread reads for a tag's head, with a read's git; a remote's delete's plan asks
/// the remote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TagRead {
    /// The local tags, for a prompt.
    List,
    /// The remotes, for a push's or a remote's delete's prompt.
    Remotes,
    /// What `act` on `name`, at `remote` if it needs one, comes to, for its question.
    Plan {
        name: String,
        act: TagAct,
        remote: Option<String>,
    },
}

/// What the run thread found for a tag's head.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TagReport {
    /// The local tags, or why they could not be read.
    Listed(Result<Vec<String>, String>),
    /// The remotes, or why they could not be read.
    Remotes(Result<Vec<String>, String>),
    /// A plan for the question, or why it is refused.
    Planned(Result<TagPlan, String>),
}

/// A tag's act, planned for its question and run after its `y`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TagPlan {
    pub(crate) name: String,
    pub(crate) act: TagAct,
    /// The id the act is about: the local tag's for a delete or a push, the remote's for a
    /// remote's delete, as hex.
    pub(crate) id: String,
    /// The remote, for a push or a remote's delete.
    pub(crate) remote: Option<String>,
}

impl TagPlan {
    /// The tag's full ref.
    pub(crate) fn full(name: &str) -> String {
        format!("refs/tags/{name}")
    }

    fn remote(&self) -> &str {
        self.remote.as_deref().unwrap_or_default()
    }

    /// git's arguments: a remote and its refspec after `--`, so that neither reads as an
    /// option.
    pub(crate) fn args(&self) -> Vec<String> {
        let full = Self::full(&self.name);
        let words: Vec<String> = match self.act {
            TagAct::Delete => vec!["update-ref".into(), "-d".into(), full, self.id.clone()],
            TagAct::Push => vec![
                "push".into(),
                "--progress".into(),
                "--".into(),
                self.remote().to_owned(),
                format!("{full}:{full}"),
            ],
            TagAct::DeleteRemote => vec![
                "push".into(),
                "--progress".into(),
                format!("--force-with-lease={full}:{}", self.id),
                "--".into(),
                self.remote().to_owned(),
                format!(":{full}"),
            ],
        };
        words
    }

    /// What the log and the echo area call it.
    pub(crate) fn title(&self) -> String {
        let (name, remote) = (row_text(&self.name), row_text(self.remote()));
        match self.act {
            TagAct::Delete => format!("git update-ref -d refs/tags/{name}"),
            TagAct::Push => format!("git push {remote} tag {name}"),
            TagAct::DeleteRemote => format!("git push {remote} --delete tag {name}"),
        }
    }

    /// What the echo area says once it went well.
    pub(crate) fn done(&self) -> String {
        let (name, remote) = (row_text(&self.name), row_text(self.remote()));
        match self.act {
            TagAct::Delete => format!("Deleted the tag {name} (was {})", short(&self.id)),
            TagAct::Push => format!("Pushed the tag {name} to {remote}"),
            TagAct::DeleteRemote => format!("Deleted the tag {name} from {remote}"),
        }
    }

    /// The question before it runs, naming the tag, its id and the remote.
    pub(crate) fn question(&self) -> String {
        let (name, remote) = (row_text(&self.name), row_text(self.remote()));
        let id = short(&self.id);
        match self.act {
            TagAct::Delete => format!(
                "Delete the tag {name} ({id})? A remote it was pushed to keeps it: t K deletes it there"
            ),
            TagAct::Push => format!("Push the tag {name} ({id}) to {remote}?"),
            TagAct::DeleteRemote => {
                format!("Delete the tag {name} ({id}) from {remote}? Whoever fetched it keeps it")
            }
        }
    }

    /// What the echo area says when it failed with `output`: a tag that moved since the
    /// question, or a remote that has another, says so.
    pub(crate) fn failed(&self, output: &str) -> String {
        let (name, remote) = (row_text(&self.name), row_text(self.remote()));
        let again = self.act.keys();
        let moved = match self.act {
            TagAct::Delete => output.contains("cannot lock ref"),
            TagAct::DeleteRemote => output.contains("(stale info)"),
            TagAct::Push => false,
        };
        if moved && self.act == TagAct::Delete {
            return format!("The tag {name} moved since the question: {again} asks again");
        }
        if moved {
            return format!("{remote}'s tag {name} moved since the question: {again} asks again");
        }
        let taken = output.contains("already exists") || output.contains("(would clobber");
        if self.act == TagAct::Push && taken {
            return format!(
                "{remote} has a tag {name} on another object, which oso does not push over"
            );
        }
        super::remote::failed(&self.title(), output)
    }
}

/// The id `ls-remote` gave for `name`'s full ref in `out`, `ID<TAB>REF` lines, if it is whole.
pub(crate) fn remote_id(out: &[u8], name: &str) -> Option<String> {
    let full = TagPlan::full(name);
    String::from_utf8_lossy(out).lines().find_map(|line| {
        let (id, at) = line.split_once('\t')?;
        let whole = matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit());
        (whole && at == full).then(|| id.to_owned())
    })
}

/// `id`'s first seven characters, as git's short ids read.
fn short(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

#[cfg(test)]
mod tests;
