//! What a review buffer's modeline says (ADR 0122): its agent comments unread, how far a reading
//! is, which commit of its pull request it is (ADR 0167) and how far the person is.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads.

use crate::buffer::BufferId;
use crate::editor::Editor;
use crate::review::{Author, Decision};

use super::commits;

impl Editor {
    /// What a review buffer's modeline says after its mode, `Review`, into `out`: how many agent
    /// comments are unread and how far a reading is, each after a gap, as the fields after the
    /// state are, then `diff 3/8 accepted · 1 to send · 2 done · 1 viewed`, a part that is none left
    /// out. Nothing for another buffer. Costs a look at each comment.
    pub(in crate::editor) fn review_status_into(&self, buffer: BufferId, out: &mut String) {
        use std::fmt::Write as _;
        let Some(open) = self.reviews.holding(buffer) else {
            return;
        };
        let unread = open
            .review
            .comments()
            .filter(|comment| comment.author() != Author::Person && !comment.is_read())
            .count();
        if unread > 0 {
            let _ = write!(out, "  {unread} unread");
        }
        if let Some((read, listed)) = open.reading {
            let _ = write!(out, "  reading {read}/{listed}");
        }
        // Which commit of its pull request it is, or how many commits the pull request has
        // (ADR 0167).
        if let Some((pull, link)) = self.review_pull_index(open.id)
            && let Some(commits) = self.review_commits(pull)
        {
            match link {
                commits::Link::Commit(index) => {
                    let _ = write!(
                        out,
                        "  #{} {}/{}",
                        commits.number,
                        index + 1,
                        commits.entries.len()
                    );
                }
                // What changed since the last review (step 2).
                commits::Link::Since => {
                    let _ = write!(out, "  #{} since last review", commits.number);
                }
            }
        } else if let Some(commits) = open.walk.commits.as_ref() {
            let total = commits.entries.len();
            let noun = if total == 1 { "commit" } else { "commits" };
            let _ = write!(out, "  #{} all {total} {noun}", commits.number);
        }
        // The hunk the person is on among those shown, as ediff counts its differences, then what
        // waits and how far they are, by need, as a narrow header cuts what comes last
        // (ADR 0122, step 5; ADR 0201).
        let mut gap = "  ";
        let mut part = |text: std::fmt::Arguments<'_>| {
            let _ = write!(out, "{gap}{text}");
            gap = " \u{b7} ";
        };
        if let Some(current) = open.current.as_ref()
            && let Some((at, total)) = open.rows.hunk_number(&current.path, current.hunk)
        {
            // What was decided of it, which no hunk header says in the two panes (ADR 0201).
            let (path, hunk) = (&current.path, current.hunk);
            let word = match open.review.decision(path, hunk) {
                Some(Decision::Accepted) => " accepted",
                Some(Decision::Rejected) => " rejected",
                None if open.review.viewed(path, hunk) => " viewed",
                None => "",
            };
            part(format_args!("diff {at}/{total}{word}"));
        }
        let waiting = open.review.waiting();
        if waiting > 0 {
            part(format_args!("{waiting} to send"));
        }
        let (decided, viewed, _) = open.review.progress();
        if decided > 0 {
            part(format_args!("{decided} done"));
        }
        if viewed > 0 {
            part(format_args!("{viewed} viewed"));
        }
    }
}
