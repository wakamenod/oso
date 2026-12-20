//! The words of the person's question about an agent's removal (ADR 0220, ADR 0221, ADR 0248):
//! its label, the short form a frame would not cut, and what `?` shows.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::path::{Path, PathBuf};

use super::super::question::details;
use super::{NAMES, shown};
use crate::git::printable;
use crate::sessions::tools::remove::{Drafted, OTHERS_DETAILS, Other, drafts_details, drafts_said};
use crate::sessions::tools::{self as rules};
use crate::sessions::worktree::checks;
use crate::sessions::worktree::jobs::Checked;

/// The question of `caller`'s removal of the worktree at `path`, which `checked` found, with
/// the sessions of other spaces in it and its sessions' drafts: its label; what the frame
/// shows if it would cut a label that names sessions of other spaces or drafts, what goes
/// first and the names last, so that a cut loses names, never a consequence (ADR 0221; ADR
/// 0220's question alone already puts what `y` does before its names); and what `?` shows.
pub(super) fn asked_words(
    caller: &str,
    path: &Path,
    (others, drafted): (&[Other], &[Drafted]),
    checked: &Checked,
) -> (String, Option<String>, String) {
    let place = shown(path);
    let said = [
        rules::remove::others_said(others),
        drafts_said(drafted),
        (checked.unmerged.as_ref()).map_or_else(String::new, checks::Unmerged::said),
    ];
    let label = rules::remove_question(caller, &place, &said);
    let of_others = if others.is_empty() {
        ""
    } else {
        OTHERS_DETAILS
    };
    let of_drafts = drafts_details(drafted);
    let more = deleted_details(&checked.ignored);
    let details = details(
        caller,
        &label,
        &format!("{}{of_others}{of_drafts}{more}", rules::REMOVE_DETAILS),
    );
    let short = (!others.is_empty() || !drafted.is_empty()).then(|| {
        rules::remove::remove_question_short(
            caller,
            &place,
            (others, drafted.len()),
            (checked.unmerged.as_ref()).map(|u| (&*u.words, u.review.len())),
        )
    });
    (label, short, details)
}

/// What `?` adds of what git ignores in the worktree, which goes with it.
fn deleted_details(ignored: &[PathBuf]) -> String {
    if ignored.is_empty() {
        return String::new();
    }
    let names: Vec<String> = (ignored.iter())
        .take(NAMES)
        .map(|name| printable(&name.display().to_string(), 80))
        .collect();
    let more = ignored.len().saturating_sub(NAMES);
    let more = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    format!(
        "\n\nWhat git ignores there is deleted with it: {}{more}.",
        names.join(", ")
    )
}
