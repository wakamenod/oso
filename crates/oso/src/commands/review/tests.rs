//! The review's commands on an editor with a review in it: moving by its rows, opening a scope
//! only in a trusted project, from a review buffer too, refreshing, burying, listing the keys
//! and killing the review asked about; and a review that holds comments, with their rows, for
//! the comments' tests here and in `dispatch`.
//!
//! Must not depend on: `bindings`, `dispatch`, `app` or winit; these run commands through the
//! registry.

use std::path::PathBuf;
use std::sync::Arc;

use oso_core::buffer::{Baseline, Buffer};
use oso_core::command::{Args, Ctx, Invocation};
use oso_core::editor::{Editor, ReviewChoice, ReviewId, ReviewRequest, ScopeKind};
use oso_core::load::decode_all;
use oso_core::project::{DirIdentity, Found, ProjectId, RootIdentity, TrustList};
use oso_core::review::{
    Anchor, Author, Base, CommentId, Hunk, RowKind, Rows, Section, Shape, Side,
};
use oso_core::rope::Rope;
use oso_core::selection::{Selection, SelectionSet};
use oso_core::syntax::Highlights;
use oso_core::window::{Scroll, ViewSize};

use super::super::tests::{cursor, run};

/// An editor showing a file of the project `/home/me/src/oso`, trusted if `trusted`.
pub(crate) fn in_project(trusted: bool) -> (Editor, ProjectId) {
    let mut buffer = Buffer::visiting(PathBuf::from("/home/me/src/oso/a.rs"));
    buffer.set_baseline(Baseline {
        location: PathBuf::from("/home/me/src/oso/a.rs"),
        file: None,
    });
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(24, 120));
    editor.set_home(Some(PathBuf::from("/home/me")));
    let id = editor.tiled().0.buffer();
    editor.request_project(id);
    let request = editor.take_project_requests().pop().unwrap();
    let (device, inode) = (1, 7);
    let found = Found {
        root: RootIdentity {
            path: PathBuf::from("/home/me/src/oso"),
            identity: cfg!(unix).then_some(DirIdentity::Device { device, inode }),
        },
        worktree_of: None,
        checked_main: None,
    };
    editor.project_found(&request, Some(found));
    let record = if cfg!(unix) {
        "/home/me/src/oso\tdev=1 ino=7\n"
    } else {
        "/home/me/src/oso\n"
    };
    editor.set_trust_list(Some(TrustList::parse(if trusted { record } else { "" }).0));
    let project = editor.current().1.project().unwrap();
    (editor, project)
}

/// The text of two files' sections, as the view thread lays them out, and their rows.
const TEXT: &str = "Review\nmodified  a  +2 \u{2212}1\n@@ -1 +1,2 @@\n-x\n+y\n+z\nadded  b  +1 \u{2212}0\n@@ -0,0 +1 @@\n+w\n";

fn rows() -> Rows {
    let mut title = Section::new(Box::default());
    title.push(RowKind::Note, 1);
    let mut a = Section::new(b"a".as_slice().into());
    a.push(RowKind::File, 1);
    a.push(RowKind::Hunk { hunk: 0 }, 1);
    let lines = |side, first| RowKind::Lines {
        hunk: 0,
        side,
        first,
        paired: false,
    };
    a.push(lines(Side::Old, 1), 1);
    a.push(lines(Side::New, 1), 2);
    let mut b = Section::new(b"b".as_slice().into());
    b.push(RowKind::File, 1);
    b.push(RowKind::Hunk { hunk: 0 }, 1);
    b.push(lines(Side::New, 1), 1);
    Rows::new(vec![Arc::new(title), Arc::new(a), Arc::new(b)])
}

/// A review of `project` shown in the selected window, holding [`TEXT`].
pub(crate) fn with_review(editor: &mut Editor, project: ProjectId) -> ReviewId {
    let (review, buffer) = editor.add_review(project, "*review: uncommitted oso*".into());
    let window = editor.window().id();
    editor.show_in(window, buffer);
    let text = decode_all(TEXT.as_bytes(), Default::default()).compared_with(&Rope::new());
    let _ = editor.set_review_text(
        review,
        text,
        rows(),
        Highlights::new(TEXT.len()),
        &|_, _, number| Some(number),
    );
    review
}

/// Gives the review `review` an unsent comment of the person's.
pub(crate) fn comment_in(editor: &mut Editor, review: ReviewId) {
    let shape = Arc::new(
        Shape::new(
            Base::Unknown,
            vec![Hunk {
                old_start: 1,
                new_start: 1,
                removed: vec![b"x\n".as_slice().into()],
                added: vec![b"y\n".as_slice().into()],
            }],
        )
        .unwrap(),
    );
    let model = editor.review_mut(review).unwrap();
    let carried = model.carry(b"a", shape).run(|_, _| None, |_, _| Vec::new());
    model.apply(carried);
    let anchor = Anchor::Line {
        side: Side::New,
        number: 1,
    };
    model
        .add_comment(Author::Person, b"a", anchor, "fix this".into())
        .unwrap();
}

/// The comments [`with_comments`] gives its review.
pub(crate) struct Comments {
    /// The person's, on line 1 of `a`'s new side.
    pub(crate) mine: CommentId,
    /// The agent's reply to it.
    pub(crate) agents_reply: CommentId,
    /// The person's reply to that.
    pub(crate) my_reply: CommentId,
    /// The agent's, on `a`'s hunk.
    pub(crate) agents: CommentId,
}

/// The text of [`with_comments`]'s review: `a`'s lines and its comments, then `b`.
pub(crate) const COMMENTED: &str = "Review\nmodified  a  +2 \u{2212}1\n@@ -1 +1,2 @@\n-x\n+y\n+z\nYou\nfix this\nYou\nok\nAgent\nwhy\nadded  b  +1 \u{2212}0\n@@ -0,0 +1 @@\n+w\n";

/// The lines of [`COMMENTED`]: the title, `a`'s header, its hunk's, its old line, its first
/// new line, the person's label and card, the person's reply's label, the agent's label, and
/// `b`'s header and line.
pub(crate) mod lines {
    pub(crate) const TITLE: usize = 0;
    pub(crate) const FILE: usize = 1;
    pub(crate) const HUNK: usize = 2;
    pub(crate) const OLD: usize = 3;
    pub(crate) const NEW_2: usize = 5;
    pub(crate) const MINE: usize = 6;
    pub(crate) const MINE_CARD: usize = 7;
    pub(crate) const MY_REPLY: usize = 8;
    pub(crate) const AGENTS: usize = 10;
    pub(crate) const AGENTS_CARD: usize = 11;
    pub(crate) const B_LINE: usize = 14;
}

/// A review of `project` shown in the selected window, holding [`COMMENTED`]: `a` has a
/// reading, and its comments rows; `b` has no reading, so a comment on it has no target.
pub(crate) fn with_comments(editor: &mut Editor, project: ProjectId) -> (ReviewId, Comments) {
    let (review, buffer) = editor.add_review(project, "*review: uncommitted oso*".into());
    let window = editor.window().id();
    editor.show_in(window, buffer);
    let shape = Arc::new(
        Shape::new(
            Base::Unknown,
            vec![Hunk {
                old_start: 1,
                new_start: 1,
                removed: vec![b"x\n".as_slice().into()],
                added: vec![b"y\n".as_slice().into(), b"z\n".as_slice().into()],
            }],
        )
        .unwrap(),
    );
    let model = editor.review_mut(review).unwrap();
    let carried = model.carry(b"a", shape).run(|_, _| None, |_, _| Vec::new());
    model.apply(carried);
    let line = Anchor::Line {
        side: Side::New,
        number: 1,
    };
    let mine = model
        .add_comment(Author::Person, b"a", line, "fix this".into())
        .unwrap();
    let agents_reply = model.reply(Author::Agent, mine, "done".into()).unwrap();
    let my_reply = model
        .reply(Author::Person, agents_reply, "ok".into())
        .unwrap();
    let hunk = Anchor::Hunk { index: 0 };
    let agents = model
        .add_comment(Author::Agent, b"a", hunk, "why".into())
        .unwrap();
    let mut title = Section::new(Box::default());
    title.push(RowKind::Note, 1);
    let lines = |side, first| RowKind::Lines {
        hunk: 0,
        side,
        first,
        paired: false,
    };
    let mut a = Section::new(b"a".as_slice().into());
    a.push(RowKind::File, 1);
    a.push(RowKind::Hunk { hunk: 0 }, 1);
    a.push(lines(Side::Old, 1), 1);
    a.push(lines(Side::New, 1), 2);
    for comment in [mine, my_reply, agents] {
        a.push(RowKind::Label { comment }, 1);
        a.push(RowKind::Card { comment }, 1);
    }
    let mut b = Section::new(b"b".as_slice().into());
    b.push(RowKind::File, 1);
    b.push(RowKind::Hunk { hunk: 0 }, 1);
    b.push(lines(Side::New, 1), 1);
    let rows = Rows::new(vec![Arc::new(title), Arc::new(a), Arc::new(b)]);
    let text = decode_all(COMMENTED.as_bytes(), Default::default()).compared_with(&Rope::new());
    let _ = editor.set_review_text(
        review,
        text,
        rows,
        Highlights::new(COMMENTED.len()),
        &|_, _, number| Some(number),
    );
    let comments = Comments {
        mine,
        agents_reply,
        my_reply,
        agents,
    };
    (review, comments)
}

/// Puts the selected window's cursors at the starts of `lines`, the first primary.
pub(crate) fn put_at(editor: &mut Editor, lines: &[usize]) {
    let text = editor.current().1.text().clone();
    let selections = lines
        .iter()
        .map(|line| Selection::at(text.line_start(*line)))
        .collect();
    let set = SelectionSet::from_parts(selections, 0).unwrap();
    editor.restore_positions(set, Scroll::default());
}

/// The line of each cursor of the selected window.
pub(crate) fn lines_of(editor: &Editor) -> Vec<usize> {
    let (window, buffer) = editor.current();
    window
        .selections
        .iter()
        .map(|selection| buffer.text().offset_to_point(selection.cursor).row)
        .collect()
}

fn line(editor: &Editor) -> usize {
    editor
        .current()
        .1
        .text()
        .offset_to_point(cursor(editor))
        .row
}

#[test]
fn n_p_and_shifted_move_by_hunk_and_file_by_the_rows() {
    let (mut editor, project) = in_project(true);
    with_review(&mut editor, project);
    assert_eq!(run(&mut editor, "review-next-hunk", Args::NONE).0, Ok(()));
    assert_eq!(line(&editor), 2);
    assert_eq!(run(&mut editor, "review-next-hunk", Args::NONE).0, Ok(()));
    assert_eq!(line(&editor), 7);
    let (result, effects) = run(&mut editor, "review-next-hunk", Args::NONE);
    assert_eq!(result, Err("No next hunk".into()));
    assert!(!effects.redraw);
    assert_eq!(
        run(&mut editor, "review-previous-file", Args::NONE).0,
        Ok(())
    );
    assert_eq!(line(&editor), 6);
    assert_eq!(
        run(&mut editor, "review-previous-file", Args::NONE).0,
        Ok(())
    );
    assert_eq!(line(&editor), 1);
    assert_eq!(
        run(&mut editor, "review-next-file", Args::numeric(5)).0,
        Err("No next file".into())
    );
    assert_eq!(line(&editor), 6, "as far as it goes");
    assert_eq!(
        run(&mut editor, "review-previous-hunk", Args::numeric(-1)).0,
        Ok(())
    );
    assert_eq!(line(&editor), 7);
}

#[test]
fn motions_refuse_outside_a_review() {
    let (mut editor, _) = in_project(true);
    assert_eq!(
        run(&mut editor, "review-next-hunk", Args::NONE).0,
        Err("Not in a review".into())
    );
}

#[test]
fn opening_asks_the_host_only_in_a_trusted_project() {
    let (mut editor, project) = in_project(false);
    let (result, _) = run(&mut editor, "review-uncommitted", Args::NONE);
    assert_eq!(result, Err(super::RESTRICTED.into()));
    assert!(editor.take_review_requests().is_empty());
    // Unix only from here, as the trust tests elsewhere are: without a drive, the path is not
    // absolute on Windows, and a record of it trusts nothing there.
    if cfg!(not(unix)) {
        return;
    }
    let (mut editor, project_trusted) = in_project(true);
    assert_eq!(run(&mut editor, "review-staged", Args::NONE).0, Ok(()));
    assert_eq!(
        editor.take_review_requests(),
        [ReviewRequest::Open {
            project: project_trusted,
            scope: ScopeKind::Staged,
            revision: None
        }]
    );
    let _ = project;
    assert_eq!(
        run(&mut editor, "review-session", Args::NONE).0,
        Err("No baseline: B takes one".into())
    );
    // With no base known, the host is asked to find it first.
    assert_eq!(run(&mut editor, "review-branch", Args::NONE).0, Ok(()));
    assert_eq!(
        editor.take_review_requests(),
        [ReviewRequest::Open {
            project: project_trusted,
            scope: ScopeKind::Branch,
            revision: None
        }]
    );
    assert_eq!(
        run(&mut editor, "review-mark-baseline", Args::NONE).0,
        Ok(())
    );
    assert_eq!(
        editor.take_review_requests(),
        [ReviewRequest::Baseline {
            project: project_trusted
        }]
    );
}

#[test]
fn g_refreshes_q_buries_and_question_mark_lists_the_keys() {
    let (mut editor, project) = in_project(true);
    let review = with_review(&mut editor, project);
    assert_eq!(run(&mut editor, "review-refresh", Args::NONE).0, Ok(()));
    assert_eq!(
        editor.take_review_requests(),
        [ReviewRequest::Refresh(review)]
    );
    assert_eq!(run(&mut editor, "review-keys", Args::NONE).0, Ok(()));
    let (_, keys) = editor.current();
    assert_eq!(keys.name(), "*Review keys*");
    let text = keys.text().to_string();
    for (key, name) in super::KEYS {
        assert!(text.contains(&format!("{key:<8}{name}")), "{key} {name}");
    }
    assert!(text.contains("Move every cursor to the header of the Nth next hunk"));
    // A second `?` reuses the buffer.
    let before = editor.buffers().count();
    assert_eq!(run(&mut editor, "review-keys", Args::NONE).0, Ok(()));
    assert_eq!(editor.buffers().count(), before);
    let buffer = editor.review_buffer(review).unwrap();
    let window = editor.window().id();
    editor.show_in(window, buffer);
    assert_eq!(run(&mut editor, "review-quit", Args::NONE).0, Ok(()));
    assert_ne!(editor.window().buffer(), buffer);
    assert!(editor.review(review).is_some(), "only buried");
}

#[test]
fn killing_a_review_asks_only_while_it_holds_unsent_comments_of_yours() {
    let (mut editor, project) = in_project(true);
    let review = with_review(&mut editor, project);
    assert_eq!(run(&mut editor, "review-kill", Args::NONE).0, Ok(()));
    assert!(editor.review(review).is_none());
    assert_eq!(
        editor.take_review_requests(),
        [ReviewRequest::Close(review)]
    );

    let review = with_review(&mut editor, project);
    comment_in(&mut editor, review);
    assert_eq!(run(&mut editor, "review-kill", Args::NONE).0, Ok(()));
    let question = editor.prompt().map(|prompt| prompt.label().to_owned());
    assert!(question.is_some_and(|q| q.starts_with("1 comment of yours will be lost; kill?")));
    assert!(editor.review(review).is_some());
}

#[test]
fn the_question_about_a_review_not_shown_shows_it_so_that_y_kills_that_one() {
    let (mut editor, project) = in_project(true);
    let asked = with_review(&mut editor, project);
    comment_in(&mut editor, asked);
    let shown = with_review(&mut editor, project);
    assert_eq!(editor.review_of(editor.window().buffer()), Some(shown));
    // As `C-x k` naming the review not shown does.
    assert_eq!(super::kill(&mut Ctx::new(&mut editor), asked), Ok(()));
    assert!(editor.prompt().is_some());
    assert_eq!(editor.review_of(editor.tiled().0.buffer()), Some(asked));
    editor.answer_question(true).unwrap();
    let yes = Invocation {
        confirmed: true,
        ..Invocation::default()
    };
    let registry = crate::commands::registry();
    let kill = registry.lookup("review-kill").unwrap();
    let mut ctx = Ctx::invoked(&mut editor, yes);
    assert!(registry.execute(kill, &mut ctx, Args::NONE).is_ok());
    assert!(editor.review(asked).is_none());
    assert!(editor.review(shown).is_some());
}

// Unix only, as the trust tests elsewhere are: without a drive, the path is not absolute on
// Windows, and a record of it trusts nothing there.
#[cfg(unix)]
#[test]
fn reviews_start_from_the_shown_buffers_project_or_the_shown_reviews() {
    let (mut editor, project) = in_project(true);
    assert_eq!(super::review_project(&editor), Some(project));
    let (_, buffer) = editor.add_review(project, "*review*".into());
    let window = editor.tiled().0.id();
    editor.show_in(window, buffer);
    assert_eq!(editor.buffer(buffer).unwrap().project(), None);
    assert_eq!(super::review_project(&editor), Some(project));
    assert_eq!(run(&mut editor, "review-staged", Args::NONE).0, Ok(()));
    assert_eq!(super::review_project(&Editor::default()), None);
}

#[cfg(unix)]
#[test]
fn a_start_in_a_space_targets_its_project_until_cleared() {
    let (mut editor, project) = in_project(true);
    let other = editor.add_project(oso_core::project::Found {
        root: oso_core::project::RootIdentity {
            path: "/w/other".into(),
            identity: None,
        },
        worktree_of: None,
        checked_main: None,
    });
    editor.set_review_target(Some(other));
    assert_eq!(super::review_project(&editor), Some(other));
    assert_eq!(super::selected_project(&editor), Some(project));
    editor.set_review_target(None);
    assert_eq!(super::review_project(&editor), Some(project));
}

/// [`TEXT`] as two panes: b's new line beside a filler row, as is a's second.
pub(crate) fn put_panes(editor: &mut Editor, review: ReviewId) {
    let head = "Review\nmodified  a  +2 \u{2212}1\n@@ -1 +1,2 @@\n";
    let old = format!("{head}-x\n\nadded  b  +1 \u{2212}0\n@@ -0,0 +1 @@\n\n");
    let new = format!("{head}+y\n+z\nadded  b  +1 \u{2212}0\n@@ -0,0 +1 @@\n+w\n");
    let pane = |text: &str, side: Side| {
        let mut title = Section::new(Box::default());
        title.push(RowKind::Note, 1);
        let lines = |first| RowKind::Lines {
            hunk: 0,
            side,
            first,
            paired: false,
        };
        let (mut a, mut b) = (
            Section::new(b"a".as_slice().into()),
            Section::new(b"b".as_slice().into()),
        );
        a.push(RowKind::File, 1);
        a.push(RowKind::Hunk { hunk: 0 }, 1);
        b.push(RowKind::File, 1);
        b.push(RowKind::Hunk { hunk: 0 }, 1);
        if side == Side::Old {
            a.push(lines(1), 1);
            a.push(RowKind::Filler, 1);
            b.push(RowKind::Filler, 1);
        } else {
            a.push(lines(1), 2);
            b.push(lines(1), 1);
        }
        let rows = Rows::new(vec![Arc::new(title), Arc::new(a), Arc::new(b)]);
        let loaded = decode_all(text.as_bytes(), Default::default()).compared_with(&Rope::new());
        (loaded, rows, Highlights::new(text.len()))
    };
    let _ = editor.set_review_panes(
        review,
        pane(&old, Side::Old),
        pane(&new, Side::New),
        &|_, _, number| Some(number),
    );
}

#[test]
fn bar_asks_for_two_panes_or_one_stream_and_a_filler_row_takes_no_comment() {
    let (mut editor, project) = in_project(true);
    editor.set_frame_size(oso_core::frame::FrameSize {
        rows: 30,
        columns: 200,
    });
    let review = with_review(&mut editor, project);
    assert_eq!(editor.review_choice(review), ReviewChoice::Auto);
    assert_eq!(
        run(&mut editor, "review-toggle-panes", Args::NONE).0,
        Ok(())
    );
    assert_eq!(editor.review_choice(review), ReviewChoice::Panes);
    // As the host does once the panes' texts come.
    put_panes(&mut editor, review);
    let window = editor.window().id();
    editor
        .show_review_panes(window, oso_core::frame::Way::Across)
        .unwrap();
    editor.select_window(window);
    // On a's filler row in the old pane, as no motion leaves a cursor.
    put_at(&mut editor, &[4]);
    assert_eq!(
        run(&mut editor, "review-comment", Args::NONE).0,
        Err("Nothing to comment on here".to_owned())
    );
    assert_eq!(
        run(&mut editor, "review-toggle-panes", Args::NONE).0,
        Ok(())
    );
    assert_eq!(editor.review_choice(review), ReviewChoice::Unified);
    // Chosen, `|` turns the choice wherever it is pressed, as in an area too small for panes.
    assert_eq!(
        run(&mut editor, "review-toggle-panes", Args::NONE).0,
        Ok(())
    );
    assert_eq!(editor.review_choice(review), ReviewChoice::Panes);
    // `C-u |`: as the width has it again, whatever was chosen.
    let universal = Args::with_prefix(Some(oso_core::command::Prefix::universal(None)));
    assert_eq!(run(&mut editor, "review-toggle-panes", universal).0, Ok(()));
    assert_eq!(editor.review_choice(review), ReviewChoice::Auto);
    // `q` in a pane buries the pair: one window, back to what it showed before.
    assert_eq!(run(&mut editor, "review-quit", Args::NONE).0, Ok(()));
    assert_eq!(editor.pair_of(window), None);
    assert_eq!(editor.review_of(editor.window().buffer()), None);
}

#[test]
fn the_decision_keys_ask_for_the_hunk_at_point_and_refuse_elsewhere() {
    let (mut editor, project) = in_project(true);
    let review = with_review(&mut editor, project);
    // The first hunk's header, then its added line.
    for line in [2, 4] {
        put_at(&mut editor, &[line]);
        assert_eq!(run(&mut editor, "review-accept", Args::NONE).0, Ok(()));
        assert_eq!(run(&mut editor, "review-reject", Args::NONE).0, Ok(()));
        assert_eq!(run(&mut editor, "review-viewed", Args::NONE).0, Ok(()));
        let asked = |kind: fn(ReviewId, Box<[u8]>, Vec<usize>) -> ReviewRequest| {
            kind(review, b"a".as_slice().into(), vec![0])
        };
        assert_eq!(
            editor.take_review_requests(),
            [
                asked(|review, path, hunks| ReviewRequest::Accept {
                    review,
                    path,
                    hunks
                }),
                asked(|review, path, hunks| ReviewRequest::Reject {
                    review,
                    path,
                    hunks
                }),
                asked(|review, path, hunks| ReviewRequest::Viewed {
                    review,
                    path,
                    hunks
                }),
            ]
        );
    }
    // The title is no hunk; a file header with no reading in the model has none to decide on.
    put_at(&mut editor, &[0]);
    assert_eq!(
        run(&mut editor, "review-accept", Args::NONE).0,
        Err("Not on a hunk".to_owned())
    );
    put_at(&mut editor, &[1]);
    assert_eq!(
        run(&mut editor, "review-viewed", Args::NONE).0,
        Err("No hunk to decide on".to_owned())
    );
    assert_eq!(run(&mut editor, "review-undo", Args::NONE).0, Ok(()));
    assert_eq!(editor.take_review_requests(), [ReviewRequest::Undo(review)]);
}

#[path = "motion_tests.rs"]
mod motion;
