//! The plan of deleting closed spaces (ADR 0275, section 7, step 8a), shown in `*delete:
//! spaces*` before the person's one question: each space with its issue, how long it has been
//! closed, whether `handoff.md` is there, its instructions, and where its directory goes or why
//! it is kept. `disk` does what the plan says, on a thread apart.
//!
//! Must not depend on: threads, the UI or `app`; these are values and their words.
//!
//! - A space is refused before any plan while it is open, while its record holds a worktree,
//!   or while one of its sessions is not archived.
//! - "Closed for" counts from the record's last change (the orchestrator's Q8-5 (a)): an edit
//!   of a closed space only makes it look newer.

pub mod disk;

use std::fmt::Write as _;
use std::path::Path;

use disk::{Looked, Moved, Place};

use super::SpaceId;
use crate::sessions::recap::clean;

/// A day, in ms.
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// One space of the plan.
#[derive(Clone, Debug)]
pub struct Row {
    pub id: SpaceId,
    /// What the person sees it called, and its issue as kept.
    pub label: String,
    pub issue: String,
    /// When its record last changed, in ms since the epoch.
    pub changed: u64,
    /// What the disk showed, once read.
    pub looked: Option<Looked>,
    /// What its deletion did, once done: where its directory went, or why it was kept.
    pub done: Option<Result<Moved, String>>,
}

impl Row {
    /// Whether the plan deletes it: read, and its directory may go.
    pub fn deletes(&self) -> bool {
        (self.looked.as_ref()).is_some_and(|looked| !matches!(looked.place, Place::Kept(_)))
    }
}

/// Why closed space `label` may not be deleted, if it may not: `worktrees` its record holds,
/// and `unarchived` of its sessions.
pub fn refusal(label: &str, open: bool, worktrees: usize, unarchived: usize) -> Option<String> {
    let label = clean(label);
    if open {
        return Some(format!(
            "Space \"{label}\" is open: close or finish it first"
        ));
    }
    if worktrees > 0 {
        let some = if worktrees == 1 {
            "a worktree".to_owned()
        } else {
            format!("{worktrees} worktrees")
        };
        return Some(format!(
            "Space \"{label}\" still holds {some}: finish it, or remove them first"
        ));
    }
    if unarchived > 0 {
        return Some(format!(
            "Space \"{label}\" has a session not archived: archive it first"
        ));
    }
    None
}

/// The plan's text as of `now`, in ms since the epoch.
pub fn text(rows: &[Row], now: u64) -> String {
    let mut text = String::from("Delete closed spaces\n\n");
    for row in rows {
        let _ = writeln!(text, "  {}", clean(&row.label));
        let mut facts = Vec::new();
        if !row.issue.is_empty() {
            facts.push(format!("issue {}", clean(&row.issue)));
        }
        facts.push(closed_for(now.saturating_sub(row.changed)));
        if let Some(looked) = &row.looked {
            facts.extend(said(looked));
        }
        let _ = writeln!(text, "    {}", facts.join(" \u{b7} "));
        let _ = writeln!(text, "    {}", fate(row));
    }
    let deleting = rows.iter().filter(|row| row.deletes()).count();
    let ended = rows.iter().all(|row| row.done.is_some());
    if rows.iter().any(|row| row.looked.is_none()) {
        text.push_str("\nReading their directories\u{2026}\n");
    } else if !ended && deleting > 0 {
        text.push_str(
            "\ny or x asks once, then deletes: each space's record and its archived\n\
             sessions' are forgotten, and its directory moves aside. Nothing in\n\
             .deleted is ever removed. q leaves with nothing done.\n",
        );
    } else if !ended {
        text.push_str("\nNothing here can be deleted. q leaves.\n");
    }
    text
}

/// The person's one question for `rows`, if any is deleted.
pub fn question(rows: &[Row]) -> Option<String> {
    let deleted: Vec<&Row> = rows.iter().filter(|row| row.deletes()).collect();
    match deleted[..] {
        [] => None,
        [one] => Some(format!(
            "Delete space \"{}\"? Its directory moves to .deleted beside it",
            clean(&one.label)
        )),
        _ => Some(format!(
            "Delete {} closed spaces? Their directories move to .deleted beside them",
            deleted.len()
        )),
    }
}

/// "closed today", "closed 1 day ago", "closed 40 days ago".
fn closed_for(ms: u64) -> String {
    match ms / DAY_MS {
        0 => "closed today".to_owned(),
        1 => "closed 1 day ago".to_owned(),
        days => format!("closed {days} days ago"),
    }
}

/// What the plan says of a space's disk.
fn said(looked: &Looked) -> Vec<String> {
    let mut said = Vec::new();
    if matches!(looked.place, Place::Aside(_)) {
        said.push(
            if looked.handoff {
                "handoff.md there"
            } else {
                "no handoff.md"
            }
            .to_owned(),
        );
    }
    match &looked.instructions {
        Ok(0) => {}
        Ok(1) => said.push("instructions: 1 line".to_owned()),
        Ok(lines) => said.push(format!("instructions: {lines} lines")),
        Err(why) => said.push(format!("instructions unread: {}", clean(why))),
    }
    said
}

/// Where a space's directory goes, or went, or why it is kept.
fn fate(row: &Row) -> String {
    match (&row.done, &row.looked) {
        (Some(Ok(moved)), _) => {
            let mut done = match &moved.to {
                Some(to) => format!("deleted: its directory is at {}", shown(to)),
                None => "deleted".to_owned(),
            };
            match &moved.instructions {
                Ok(true) => done.push_str(", its instructions in instructions.md there"),
                Ok(false) => {}
                Err(why) => {
                    let _ = write!(done, "; its instructions stay in oso: {}", clean(why));
                }
            }
            done
        }
        (Some(Err(why)), _) => format!("kept: {}", clean(why)),
        (None, None) => "reading\u{2026}".to_owned(),
        (None, Some(looked)) => match &looked.place {
            Place::None => "it has no directory: only its record goes".to_owned(),
            Place::Missing => "its directory is gone already: only its record goes".to_owned(),
            Place::Aside(to) => format!("its directory moves to {}", shown(to)),
            Place::Kept(why) => format!("kept: {}", clean(why)),
        },
    }
}

/// `path` as the plan shows it.
fn shown(path: &Path) -> String {
    clean(&path.display().to_string())
}

#[cfg(test)]
mod tests;
