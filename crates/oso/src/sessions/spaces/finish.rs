//! A space's finish (ADR 0275, section 4): the plan `*finish: SPACE*` shows, a row for each of
//! its worktrees, marked `x` when a removal would take it with no question and kept with its
//! reason otherwise, then its sessions and their buffers, and the one question the person's `y`
//! answers. Pure: the app gathers what the worktree jobs read and what the UI thread holds.
//!
//! Must not depend on: `app`, the worktree jobs or anything that runs git; it judges what they
//! read.
//!
//! The author's answer to the busy sessions (Q-b of step 5): a busy session of the space is
//! named in the plan and in the question, and the person's `y` stops it with the rest; one that
//! holds the person's draft, or runs a background shell, is never stopped, and keeps its
//! worktree and the space open.

use std::path::PathBuf;

use crate::git::printable;
use crate::sessions::tools::quoted;
use crate::sessions::worktree::checks::{self, Check, Held, Looked, Removal};
use crate::sessions::worktree::merged::Merged;

/// What the finish does with a worktree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Removed, with no question beyond the finish's own.
    Remove,
    /// Kept, and why. `markable` when the only reason is that its branch has not landed or
    /// holds commits on no remote, which the person may still remove (step 5b).
    Kept { why: String, markable: bool },
}

/// A row of the plan: a worktree of the space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    pub branch: Option<String>,
    /// How its branch merged, or why it is not known to have.
    pub state: String,
    pub verdict: Verdict,
    /// What git ignores there, which its removal deletes.
    pub ignored: Vec<PathBuf>,
    /// What it holds on this machine only, in `*Worktrees*`' words.
    pub left: Option<String>,
    /// The sessions there that are not of the space, with where they are: the removal stops and
    /// archives them too.
    pub others: Vec<String>,
    /// The person's `m`: `Some(true)` removes a markable kept row, `Some(false)` keeps a row
    /// marked `x` (the author's answer to Q-c of step 5).
    pub marked: Option<bool>,
}

impl Row {
    /// Whether the finish removes it.
    pub fn removes(&self) -> bool {
        self.marked.unwrap_or(self.verdict == Verdict::Remove)
    }

    /// Whether the person may mark it: a row marked `x`, or kept only as its branch has not
    /// landed or holds commits on no remote.
    pub fn markable(&self) -> bool {
        matches!(
            self.verdict,
            Verdict::Remove | Verdict::Kept { markable: true, .. }
        )
    }

    /// The person's `m`: a markable row removed is kept, one kept is removed. Whether it was
    /// markable.
    pub fn mark(&mut self) -> bool {
        if !self.markable() {
            return false;
        }
        let removes = !self.removes();
        self.marked = (removes != (self.verdict == Verdict::Remove)).then_some(removes);
        true
    }
}

/// The row for a worktree the space's record holds that no listing found, or whose repository
/// could not be listed, and why.
pub fn unread(path: PathBuf, why: &str) -> Row {
    Row {
        path,
        branch: None,
        state: String::new(),
        verdict: Verdict::Kept {
            why: why.to_owned(),
            markable: false,
        },
        ignored: Vec::new(),
        left: None,
        others: Vec::new(),
        marked: None,
    }
}

/// The row for a worktree a listing `looked` at, with `held` what the UI thread holds there,
/// `drafts` the sessions there that hold the person's draft, and `stopping` the busy sessions
/// of the space the finish stops first, which keep no worktree.
pub fn row(looked: &Looked, held: &Held, drafts: &[String], stopping: &[String]) -> Row {
    let left = (looked.leftovers.as_ref()).and_then(|left| left.words(&[]));
    Row {
        path: looked.listed.path.clone(),
        branch: looked.listed.branch.clone(),
        state: looked.merged.as_ref().map(Merged::how).unwrap_or_default(),
        verdict: judge(looked, held, drafts, stopping),
        ignored: looked.ignored.clone(),
        left,
        others: Vec::new(),
        marked: None,
    }
}

/// What the finish does with the worktree `looked` at: removed when every check of a removal
/// holds, once the busy sessions in `stopping` are stopped, and nothing there is on this
/// machine only; kept otherwise, with why.
pub fn judge(looked: &Looked, held: &Held, drafts: &[String], stopping: &[String]) -> Verdict {
    let kept = |why: String, markable| Verdict::Kept { why, markable };
    if !drafts.is_empty() {
        let named: Vec<String> = drafts.iter().map(|name| quoted(name)).collect();
        return kept(format!("draft in session {}", named.join(", ")), false);
    }
    let stopped = |name: &String| !stopping.iter().any(|s| is_named(name, s));
    let mut looked = looked.clone();
    looked.busy.retain(stopped);
    let mut held = held.clone();
    held.busy.retain(stopped);
    match checks::removable(&looked, &held) {
        Err(check @ Check::NotMerged(_)) => kept(format!("not landed: {}", check.why()), false),
        Err(check) => kept(check.why(), false),
        Ok(Removal::Unmerged(unmerged)) => kept(format!("not landed: {}", unmerged.words), true),
        Ok(Removal::Merged) => {
            let left = looked.leftovers.clone().unwrap_or_default();
            // A pull request that landed it keeps its commits on the host (ADR 0275, step 5).
            let by_pull = (looked.merged.as_ref()).is_some_and(|merged| merged.pull().is_some());
            if left.no_remote {
                return kept("its repository has no remote".to_owned(), true);
            }
            match left.unpushed {
                Some(n @ 1..) if !by_pull => {
                    let commits = if n == 1 { "commit" } else { "commits" };
                    kept(format!("{n} {commits} on no remote"), true)
                }
                _ => Verdict::Remove,
            }
        }
    }
}

/// Whether `shown`, a session's name as check 4 gives it, perhaps with why its state may be
/// old, names session `name`.
fn is_named(shown: &str, name: &str) -> bool {
    shown == name
        || shown
            .strip_prefix(name)
            .is_some_and(|rest| rest.starts_with(" ("))
}

/// A running session of the space, as the plan names it: its state, and why the finish keeps
/// it running, if it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    pub name: String,
    /// "working", "needs input": what keeps it busy.
    pub state: String,
    /// "holds a draft", "runs a background shell": why it is not stopped.
    pub kept: Option<String>,
}

/// The space's sessions and their buffers, as the plan gives them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sessions {
    /// Every session the finish archives, by name.
    pub archived: Vec<String>,
    /// How many of them are stopped already.
    pub stopped: usize,
    /// How many of them run settled, and are stopped first.
    pub idle: usize,
    /// Those of them that are busy, stopped first as the person's `y` allows.
    pub busy: Vec<Running>,
    /// The running sessions it keeps running, which keep the space open.
    pub kept: Vec<Running>,
    /// The session buffers that close.
    pub buffers: usize,
    /// The session buffers kept, each with why.
    pub kept_buffers: Vec<(String, String)>,
}

/// The plan: the space's name, its worktrees' rows, and its sessions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub name: String,
    pub rows: Vec<Row>,
    pub sessions: Sessions,
}

impl Plan {
    /// How many worktrees it removes.
    pub fn removes(&self) -> usize {
        self.rows.iter().filter(|row| row.removes()).count()
    }

    /// The row whose lines in [`Self::text`] hold line `line`, counted from 0.
    pub fn row_at(&self, line: usize) -> Option<usize> {
        // The heading, a blank line and "Worktrees" come first.
        let mut start = 3;
        for (at, row) in self.rows.iter().enumerate() {
            let end = start + row_text(row).lines().count();
            if (start..end).contains(&line) {
                return Some(at);
            }
            start = end;
        }
        None
    }

    /// Whether the space stays open once it is carried out: a session it keeps still runs.
    pub fn keeps_open(&self) -> bool {
        !self.sessions.kept.is_empty()
    }

    /// The text of `*finish: SPACE*`.
    pub fn text(&self) -> String {
        let mut text = format!("Finish space {}\n\nWorktrees\n", printable(&self.name, 80));
        if self.rows.is_empty() {
            text.push_str("  (none)\n");
        }
        for row in &self.rows {
            text.push_str(&row_text(row));
        }
        let sessions = &self.sessions;
        text.push_str("Sessions (archived, buffers closed)\n");
        if sessions.archived.is_empty() {
            text.push_str("  (none)\n");
        } else {
            let names: Vec<String> = (sessions.archived.iter())
                .map(|name| printable(name, 60))
                .collect();
            text.push_str(&format!(
                "  x  {}  {}\n",
                names.join(", "),
                counts(sessions)
            ));
        }
        for kept in &sessions.kept {
            text.push_str(&format!(
                "  -  {}  kept running: {}, {}\n",
                printable(&kept.name, 60),
                kept.state,
                kept.kept.as_deref().unwrap_or_default()
            ));
        }
        text.push_str("Buffers\n");
        let mut buffers = format!("  x  {}", counted(sessions.buffers, "session buffer"));
        if !sessions.kept_buffers.is_empty() {
            let kept: Vec<String> = (sessions.kept_buffers.iter())
                .map(|(name, why)| format!("{} ({why})", printable(name, 60)))
                .collect();
            buffers.push_str(&format!(";  kept: {}", kept.join(", ")));
        }
        text.push_str(&buffers);
        text.push('\n');
        if self.keeps_open() {
            text.push_str("Then the space stays open: a session it keeps runs.\n");
        } else {
            text.push_str("Then the space is closed.\n");
        }
        text.push_str(
            "\nx or y finishes it, asking once;  m marks or unmarks a worktree;  g reads it again;  \
             q leaves it.\n",
        );
        text
    }

    /// The person's one question, naming the busy sessions it stops and those it keeps.
    pub fn question(&self) -> String {
        let sessions = &self.sessions;
        let mut parts = Vec::new();
        if !sessions.busy.is_empty() {
            let busy: Vec<String> = (sessions.busy.iter())
                .map(|running| format!("{} ({})", quoted(&running.name), running.state))
                .collect();
            parts.push(format!("stop busy sessions {}", busy.join(", ")));
        }
        let marked = (self.rows.iter())
            .filter(|row| row.marked == Some(true))
            .count();
        let marked = match marked {
            0 => String::new(),
            n => format!(" ({n} marked by you)"),
        };
        parts.push(format!(
            "remove {}{marked}",
            counted(self.removes(), "worktree")
        ));
        parts.push(format!(
            "archive {}",
            counted(sessions.archived.len(), "session")
        ));
        parts.push(format!("close {}", counted(sessions.buffers, "buffer")));
        if self.keeps_open() {
            let kept: Vec<String> = (sessions.kept.iter())
                .map(|running| {
                    let why = running.kept.as_deref().unwrap_or_default();
                    format!("{} ({}, {why})", quoted(&running.name), running.state)
                })
                .collect();
            parts.push(format!(
                "and keep the space open, as {} {} running",
                kept.join(", "),
                if kept.len() == 1 { "keeps" } else { "keep" }
            ));
        } else {
            parts.push("close the space".to_owned());
        }
        format!("Finish space {}: {}?", quoted(&self.name), parts.join(", "))
    }
}

/// A row's lines: its mark, worktree, branch and state or why it is kept, then what git
/// ignores there and what it holds on this machine only.
fn row_text(row: &Row) -> String {
    let path = printable(&row.path.display().to_string(), 120);
    let branch =
        (row.branch.as_deref()).map_or_else(String::new, |b| format!("  {}", printable(b, 60)));
    let state = printable(&row.state, 120);
    let mut text = match (&row.verdict, row.removes()) {
        (Verdict::Remove, true) => format!("  x  {path}{branch}  {state}\n"),
        (Verdict::Remove, false) => {
            format!("  -  {path}{branch}  kept: unmarked by you ({state})\n")
        }
        (Verdict::Kept { why, .. }, true) => {
            format!(
                "  x  {path}{branch}  marked by you: {}\n",
                printable(why, 160)
            )
        }
        (Verdict::Kept { why, markable }, false) => {
            let mark = if *markable { ";  m marks it" } else { "" };
            format!("  -  {path}{branch}  kept: {}{mark}\n", printable(why, 160))
        }
    };
    if row.removes() && !row.ignored.is_empty() {
        let names: Vec<String> = (row.ignored.iter().take(IGNORED_SHOWN))
            .map(|name| printable(&name.display().to_string(), 60))
            .collect();
        let more = row.ignored.len().saturating_sub(IGNORED_SHOWN);
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        text.push_str(&format!(
            "       deletes what git ignores: {}{more}\n",
            names.join(", ")
        ));
    }
    if row.removes() && !row.others.is_empty() {
        let names: Vec<String> = (row.others.iter())
            .map(|name| printable(name, 120))
            .collect();
        text.push_str(&format!(
            "       stops and archives, not of this space: {}\n",
            names.join(", ")
        ));
    }
    if let Some(left) = &row.left {
        text.push_str(&format!("       on this machine only: {left}\n"));
    }
    text
}

/// The most ignored names a row shows.
const IGNORED_SHOWN: usize = 3;

/// What the sessions' line says of them: how many are stopped, and which it stops first.
fn counts(sessions: &Sessions) -> String {
    let mut parts = Vec::new();
    if sessions.stopped > 0 {
        parts.push(format!("{} stopped", sessions.stopped));
    }
    if sessions.idle > 0 {
        parts.push(format!("{} idle (stopped first)", sessions.idle));
    }
    if !sessions.busy.is_empty() {
        let busy: Vec<String> = (sessions.busy.iter())
            .map(|running| format!("{} ({})", printable(&running.name, 60), running.state))
            .collect();
        parts.push(format!(
            "{} busy (stopped first): {}",
            sessions.busy.len(),
            busy.join(", ")
        ));
    }
    parts.join(", ")
}

/// `count` of `thing`, in words: "1 worktree", "3 worktrees".
fn counted(count: usize, thing: &str) -> String {
    if count == 1 {
        format!("1 {thing}")
    } else {
        format!("{count} {thing}s")
    }
}

#[cfg(test)]
mod tests;
