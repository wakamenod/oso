//! A space's duplicates (ADR 0275, section 8, step 7b): another space oso keeps, open or
//! closed, with the same issue as the space keeps it, or an open one whose slug differs from
//! this one's only by a `-N` suffix. Plain data: the question, the refusal and the marks are
//! the app's.
//!
//! Must not depend on: the app, threads or processes.

use super::issue::Issue;
use super::{SpaceId, Spaces};

/// Why a space is another's duplicate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It has the same issue.
    Issue,
    /// Its slug differs only by a `-N` suffix.
    Slug,
}

/// The space a new one would duplicate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Duplicate {
    pub id: SpaceId,
    /// What the person sees it called.
    pub label: String,
    pub open: bool,
    pub why: Why,
}

impl Duplicate {
    /// `open` or `closed`, as its question and refusal say.
    pub fn state(&self) -> &'static str {
        if self.open { "open" } else { "closed" }
    }
}

/// What an agent's `space_new` is told of `twin`, without `duplicate`.
pub fn refusal(twin: &Duplicate) -> String {
    let name = super::super::tools::quoted(&twin.label);
    match twin.why {
        Why::Issue => format!(
            "space {name} ({}) already has this issue: use it, or ask the person with duplicate: true",
            twin.state()
        ),
        Why::Slug => format!(
            "an open space {name} already has this name: use it, or ask the person with duplicate: true"
        ),
    }
}

/// What an agent's question adds for `twin`, asked with `duplicate`.
pub fn in_question(twin: &Duplicate) -> String {
    let name = super::super::tools::quoted(&twin.label);
    format!("; a duplicate of space {name} ({})", twin.state())
}

/// The person's question for a `space-new` that duplicates `twin`: `y` makes another, `n`
/// enters it (ADR 0275, the author's (1a)).
pub fn question(twin: &Duplicate) -> String {
    let name = super::super::tools::quoted(&twin.label);
    match twin.why {
        Why::Issue => format!(
            "Space {name} already has this issue ({}): y makes another, n enters it",
            twin.state()
        ),
        Why::Slug => format!(
            "Space {name} ({}) has this name but for its number: y makes another, n enters it",
            twin.state()
        ),
    }
}

impl Spaces {
    /// The space a new one with issue `issue`, as [`Issue::stored`] gives it, and slug base
    /// `slug` would duplicate, but for the space at `except`: one with the same issue first,
    /// the open before the closed, else an open one whose slug differs only by a `-N`.
    pub fn duplicate_of(
        &self,
        issue: &str,
        slug: &str,
        except: Option<usize>,
    ) -> Option<Duplicate> {
        let others = || {
            (self.spaces.iter().enumerate())
                .filter(move |(at, _)| Some(*at) != except)
                .map(|(_, space)| space)
        };
        let issue = key(issue);
        let found = |space: &super::Space, why| Duplicate {
            id: space.id().clone(),
            label: space.label().to_owned(),
            open: space.is_open(),
            why,
        };
        if !issue.is_empty() {
            let same = |space: &&super::Space| key(&space.stored.issue) == issue;
            let first = (others().filter(same).find(|space| space.is_open()))
                .or_else(|| others().find(same));
            if let Some(space) = first {
                return Some(found(space, Why::Issue));
            }
        }
        let base = unsuffixed(slug);
        (others())
            .filter(|space| space.is_open())
            .find(|space| unsuffixed(&space.stored.name) == base)
            .map(|space| found(space, Why::Slug))
    }

    /// The other spaces kept that share the issue of the space at `at`, by what the person sees
    /// them called: what `*Spaces*` marks its row with (`⧉ also in NAME`).
    pub fn sharing_issue(&self, at: usize) -> Vec<String> {
        let Some(issue) = self.spaces.get(at).map(|s| key(&s.stored.issue)) else {
            return Vec::new();
        };
        if issue.is_empty() {
            return Vec::new();
        }
        (self.spaces.iter().enumerate())
            .filter(|(other, space)| *other != at && key(&space.stored.issue) == issue)
            .map(|(_, space)| space.label().to_owned())
            .collect()
    }
}

/// What two issues are compared by: as kept, `OWNER/REPO#N` read as on `github.com`, as its
/// address would be, until its remote is read.
fn key(issue: &str) -> String {
    Issue::parse(issue).resolved(None).stored()
}

/// `slug` without a `-N` suffix that `unique` adds, `N` from 2.
pub fn unsuffixed(slug: &str) -> &str {
    match slug.rsplit_once('-') {
        Some((base, n))
            if !base.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
                && n.parse::<u32>().is_ok_and(|n| n >= 2) =>
        {
            base
        }
        _ => slug,
    }
}

#[cfg(test)]
mod tests;
