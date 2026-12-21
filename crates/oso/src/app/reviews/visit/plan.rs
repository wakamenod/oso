//! What a jump from a review asks of the review's thread, and where its answer goes (ADR 0122,
//! step 3, part three; ADR 0321): the side asked for, or the file of the root, or of the worktree
//! tied to a pull request's branch where no worktree holds its head, which `RET` opens only where
//! it is the version under review (ADR 0321, "A tied worktree's file").
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here reads a file, diffs or
//! builds a text: the review's thread does.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use oso_core::editor::{Editor, VisitTo};
use oso_core::review::Side;

use super::{
    CHECKOUT, FromCommit, NO_TEXT, REVOKED, SideTo, To, UNDER_REVIEW, WITHHELD, secret_buffer,
    side_mode, side_name,
};
use crate::app::App;
use crate::commands::review::{MAX_NAME, open_buffer_of, place_of};
use crate::review::jump::{Ask, across};
use crate::review::pr::PrFound;
use crate::review::{Content, Reading, Status};

/// What a jump asks of the review's thread, and where its answer goes.
pub(super) struct Plan {
    pub(super) ask: Ask,
    pub(super) to: To,
    /// The files whose open buffers must hold no secrets.
    pub(super) guards: Vec<PathBuf>,
    /// The work tree read in place of the root's: a tied worktree's.
    pub(super) tree: Option<PathBuf>,
}

impl Plan {
    /// A jump that reads the root's work tree, if any.
    fn of(ask: Ask, to: To, guards: Vec<PathBuf>) -> Self {
        let tree = None;
        Self {
            ask,
            to,
            guards,
            tree,
        }
    }
}

/// The file of the worktree tied to a pull request's head branch, which `RET` compares in place
/// of the root's where no worktree holds the head (ADR 0321, "A tied worktree's file").
struct Tied {
    place: PathBuf,
    tree: PathBuf,
    /// What the echo area says once it opens.
    said: String,
}

impl Tied {
    /// The tied worktree's file at `path`, if `found` names a tied worktree.
    fn of(found: Option<&PrFound>, path: &[u8]) -> Option<Self> {
        let found = found?;
        let tree = found.tied.as_deref()?;
        Some(Self {
            place: place_of(tree, path)?,
            tree: tree.to_path_buf(),
            said: tied_said(tree, found.number),
        })
    }
}

impl App {
    /// What to ask the review's thread for the jump, and where its answer goes, or why there is
    /// nowhere to go.
    pub(super) fn plan_jump(
        &self,
        index: usize,
        path: &[u8],
        (side, number): (Side, u32),
        to: VisitTo,
    ) -> Result<Plan, String> {
        let running = &self.reviews.open[index];
        if running.revoked {
            return Err(REVOKED.into());
        }
        let reading = running
            .decisions
            .reading(path)
            .ok_or("This file is being read: try in a moment")?;
        let root = running.root.path();
        if matches!(reading.content, Content::Withheld) || reading.entry.verdict(root).is_withheld()
        {
            return Err(WITHHELD.into());
        }
        let place =
            place_of(root, path).ok_or("That file's name is not one this system can open")?;
        let checked_out = (running.pr.as_ref()).is_some_and(|found| found.head_checked_out);
        let work_tree = running.scope.new_side_is_work_tree(checked_out);
        let source = matches!(to, VisitTo::Source | VisitTo::Checkout);
        // `RET` where no worktree holds the head: the file of the one tied to its branch.
        let tied = (to == VisitTo::Source && !work_tree)
            .then(|| Tied::of(running.pr.as_ref(), path))
            .flatten();
        let guards = if source && work_tree {
            Vec::new()
        } else {
            let mut guards = guards_of(reading, root, &place);
            guards.extend(tied.as_ref().map(|tied| tied.place.clone()));
            guards
        };
        if secret_buffer(&self.editor, &guards) {
            return Err(WITHHELD.into());
        }
        let Content::Text {
            shape, old, new, ..
        } = &reading.content
        else {
            let (ask, to) = not_text(reading, place, to, work_tree)?;
            return Ok(Plan::of(ask, to, guards));
        };
        // The reading the rows were laid out from: one read again since waits for its text.
        let shown = (self.editor.review(running.id)).and_then(|model| model.file(path));
        if !shown.is_some_and(|shown| Arc::ptr_eq(shown, shape)) {
            return Err("This file is being read again: try in a moment".into());
        }
        let want = match to {
            VisitTo::Source | VisitTo::Checkout => Side::New,
            VisitTo::Side => side,
            VisitTo::OldSide => Side::Old,
        };
        let line = if side == want {
            number
        } else {
            across(shape.hunks(), side, number)
        };
        if let Some(why) = no_side(reading.entry.status, want, old) {
            return Err(why.into());
        }
        let side_to = || SideTo {
            name: side_name(path, want, &running.scope),
            mode: side_mode(path, reading.entry.old_path.as_deref(), want),
            path: path.into(),
            side: want,
            line,
        };
        if !source {
            let bytes = Arc::clone(if want == Side::Old { old } else { new });
            return Ok(Plan::of(Ask::Side { bytes }, To::Side(side_to()), guards));
        }
        let (place, tree, same) = match tied {
            Some(tied) => (tied.place, Some(tied.tree), Some(tied.said)),
            None => (place, None, None),
        };
        let now = open_text(&self.editor, &place);
        let side = (!work_tree).then(|| (side_to(), to, same));
        let (ask, to) = file_jump(place, (path, line), (new, now), side);
        Ok(Plan {
            ask,
            to,
            guards,
            tree,
        })
    }
}

/// What `RET` says as it opens the file of `tree`, the worktree tied to pull request
/// `number`'s branch, as the version under review: which worktree, by its directory's name,
/// escaped (ADR 0321, "A tied worktree's file").
pub(super) fn tied_said(tree: &Path, number: u64) -> String {
    let name = tree.file_name().map(|name| name.to_string_lossy());
    let name = crate::vcs::agent::one_line(name.as_deref().unwrap_or("?"), MAX_NAME);
    format!(
        "#{number}'s version, in {name}: the worktree of its branch, which does not hold its head"
    )
}

/// The text of the open buffer of the file at `place`, an O(1) copy.
fn open_text(editor: &Editor, place: &Path) -> Option<oso_core::rope::Rope> {
    let buffer = editor.buffer(open_buffer_of(editor, place)?)?;
    Some(buffer.text().clone())
}

/// The places of the file at `place` and of the one it came from, whose old side may show.
fn guards_of(reading: &Reading, root: &Path, place: &Path) -> Vec<PathBuf> {
    let before = (reading.entry.old_path.as_deref()).and_then(|old| place_of(root, old));
    before.into_iter().chain([place.to_path_buf()]).collect()
}

/// Why a file of `status`, whose old side is `old`, has no side `want`, if it has none.
fn no_side(status: Status, want: Side, old: &[u8]) -> Option<&'static str> {
    match status {
        Status::Deleted if want == Side::New => {
            Some("Deleted in this review: C-u RET shows the old side")
        }
        Status::Added | Status::Copied if want == Side::Old && old.is_empty() => {
            Some("Added in this review: it has no old side")
        }
        _ => None,
    }
}

/// The jump to line `line` of the checkout's file at `place`, of the review's `path`, whose new
/// side is `new` and whose open buffer's text is `now`. With `side`, a review whose new side is
/// not the work tree: the side to show where the file is not that version or none, what was
/// asked, as `RET` lands in the file only where it is that version (ADR 0321), and what the
/// echo area says where it is.
fn file_jump(
    place: PathBuf,
    (path, line): (&[u8], u32),
    (new, now): (&Arc<[u8]>, Option<oso_core::rope::Rope>),
    side: Option<(SideTo, VisitTo, Option<String>)>,
) -> (Ask, To) {
    let only_same = side
        .as_ref()
        .is_some_and(|(_, to, _)| *to == VisitTo::Source);
    let commit = side.map(|(side, _, same)| FromCommit {
        said: CHECKOUT,
        same,
        or_side: Some((
            side,
            if only_same {
                UNDER_REVIEW
            } else {
                "Not in this checkout now: the side as the review read it, read-only"
            },
        )),
    });
    let ask = Ask::Carry {
        path: path.into(),
        new: Arc::clone(new),
        line,
        now,
        or_side: commit.is_some(),
        only_same,
    };
    let to = To::File {
        place,
        line,
        commit,
    };
    (ask, to)
}

/// Where a jump `to` a file the review shows no text of goes: the checkout's file, as "too
/// large to show: `RET` opens it" says, once the review's thread looked at it as a carry reads
/// one; nowhere for a side the review did not read, nor for `RET` where the review's new side is
/// not the `work_tree`, as no version under review shows (ADR 0321).
fn not_text(
    reading: &Reading,
    place: PathBuf,
    to: VisitTo,
    work_tree: bool,
) -> Result<(Ask, To), String> {
    match to {
        VisitTo::Side | VisitTo::OldSide => {
            return Err("The review read no text of this file to show".into());
        }
        VisitTo::Source if !work_tree => return Err(NO_TEXT.into()),
        VisitTo::Source | VisitTo::Checkout => {}
    }
    let said = (!work_tree).then_some(CHECKOUT);
    match reading.content {
        Content::Submodule => Err("A submodule: nothing to open".into()),
        _ if reading.entry.status == Status::Deleted => {
            Err("Deleted in this review: nothing to open".into())
        }
        _ => {
            let path = reading.entry.path.clone();
            let to = To::File {
                place,
                line: 1,
                commit: said.map(|said| FromCommit {
                    said,
                    same: None,
                    or_side: None,
                }),
            };
            Ok((Ask::Look { path }, to))
        }
    }
}
