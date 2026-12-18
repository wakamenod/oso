//! What a start in a space lists (ADR 0322): the space's pull requests and the worktrees of its
//! trusted repositories, each labelled with its repository, the repository a typed number
//! goes to, and what a typed answer names.
//!
//! Must not depend on: the app, threads or the disk: pure functions over what the host holds.

use std::path::{Path, PathBuf};

use oso_core::project::same_place;

use crate::commands::review::pull_number;
use crate::git::printable;
use crate::sessions::spaces::pulls::{SpacePull, shown_order};

/// The most characters of a row's branch.
const MAX_BRANCH: usize = 60;
/// The most characters of a row's title.
const MAX_TITLE: usize = 120;

/// A pull request `p` lists: its row's text and annotation, its repository by its index in the
/// start's, and its number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PullRow {
    pub(super) text: String,
    pub(super) annotation: String,
    pub(super) member: usize,
    pub(super) number: u64,
}

/// A worktree `w` lists, and its repository by its index in the start's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WorktreeRow {
    pub(super) path: PathBuf,
    pub(super) member: usize,
}

/// What an answer to `p`'s prompt names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Named {
    /// Pull request `number` of the repository at index `member`.
    Pull { member: usize, number: u64 },
    /// A number with no repository to go to.
    NoRepository(u64),
    /// Nothing a pull request is named by.
    Nothing,
}

/// The rows of `pulls`, a space's record, for the repositories `members` (name and root): those
/// of one of them alone, each once, in the order `*pulls*` shows them, open ones first. Its text
/// is `NAME #N`; its annotation the state, the head branch and the title, escaped.
pub(super) fn pull_rows<'a>(
    pulls: impl IntoIterator<Item = &'a SpacePull>,
    members: &[(String, PathBuf)],
) -> Vec<PullRow> {
    let mut kept: Vec<(&SpacePull, usize)> = (pulls.into_iter())
        .filter_map(|pull| {
            let member = (members.iter()).position(|(_, root)| same_place(root, &pull.root))?;
            Some((pull, member))
        })
        .collect();
    kept.sort_by_key(|(pull, _)| shown_order(pull));
    let mut rows: Vec<PullRow> = Vec::new();
    for (pull, member) in kept {
        let (number, name) = (pull.number, &members[member].0);
        if rows
            .iter()
            .any(|row| (row.member, row.number) == (member, number))
        {
            continue;
        }
        rows.push(PullRow {
            text: format!("{name} #{number}"),
            annotation: format!(
                "{} \u{b7} {} \u{b7} {}",
                pull.word(),
                printable(&pull.branch, MAX_BRANCH),
                printable(&pull.title, MAX_TITLE)
            ),
            member,
            number,
        });
    }
    rows
}

/// The worktrees of the repositories `members` (name and root), each its repository's
/// `worktrees` gives, once, those whose path is not plain text left out.
pub(super) fn worktree_rows(
    members: &[(String, PathBuf)],
    worktrees: impl Fn(&Path) -> Vec<PathBuf>,
    plain: impl Fn(&str) -> bool,
) -> Vec<WorktreeRow> {
    let mut rows: Vec<WorktreeRow> = Vec::new();
    for (member, (_, root)) in members.iter().enumerate() {
        for path in worktrees(root) {
            let shown = path.to_str().is_some_and(&plain);
            if shown && !rows.iter().any(|row| same_place(&row.path, &path)) {
                rows.push(WorktreeRow { path, member });
            }
        }
    }
    rows
}

/// What `text`, answered to `p`'s prompt, names: a row of `rows`; `N` or `#N`, pull request N
/// of the repository at index `default`; or `NAME #N` and `NAME#N`, of the repository `NAME`
/// of `names`.
pub(super) fn named_pull(
    text: &str,
    rows: &[PullRow],
    names: &[String],
    default: Option<usize>,
) -> Named {
    let text = text.trim();
    if let Some(row) = rows.iter().find(|row| row.text == text) {
        return Named::Pull {
            member: row.member,
            number: row.number,
        };
    }
    let number = |text: &str| {
        let text = text.trim();
        pull_number(text.strip_prefix('#').unwrap_or(text))
    };
    if let Some(number) = number(text) {
        return match default {
            Some(member) => Named::Pull { member, number },
            None => Named::NoRepository(number),
        };
    }
    let named = text.rsplit_once('#').and_then(|(name, digits)| {
        let member = names.iter().position(|known| known == name.trim())?;
        Some(Named::Pull {
            member,
            number: number(digits)?,
        })
    });
    named.unwrap_or(Named::Nothing)
}

/// The repository a typed number goes to, of `trusted` by name: the one the selected buffer is
/// in, as its root or a worktree git listed under it, else the one `space-use-repo` chose, else
/// the only one.
pub(super) fn default_repository(
    trusted: &[(String, PathBuf)],
    selected: Option<&Path>,
    used: Option<&Path>,
    listed_under: impl Fn(&Path) -> Option<PathBuf>,
) -> Option<usize> {
    let named = |root: &Path| (trusted.iter()).position(|(_, member)| same_place(member, root));
    let from_selected = selected.and_then(|selected| {
        named(selected).or_else(|| listed_under(selected).and_then(|repo| named(&repo)))
    });
    (from_selected.or_else(|| used.and_then(named))).or((trusted.len() == 1).then_some(0))
}

/// The worktrees of the repository at `root`: the main checkout first, then those git listed,
/// then those held in it, each once.
pub(super) fn worktrees_of(root: &Path, listed: &[PathBuf], held: &[PathBuf]) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = vec![root.to_path_buf()];
    for path in listed.iter().chain(held) {
        if !all.iter().any(|seen| same_place(seen, path)) {
            all.push(path.clone());
        }
    }
    all
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
