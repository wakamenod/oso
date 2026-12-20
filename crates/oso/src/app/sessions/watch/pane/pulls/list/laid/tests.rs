//! The list's text from what the app keeps: whose worktree is gone, what its repositories gave or
//! why they gave nothing, and where an add that failed is said.
//!
//! Must not depend on: the window, the jobs or `gh`; the state is made here.

use std::path::{Path, PathBuf};

use oso_core::buffer::Buffer;
use oso_core::editor::{Editor, Status};
use oso_core::frame::FrameSize;

use super::PullsList;
use crate::app::sessions::watch::Watch;
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::{PullState, SpacePull, SpacePulls};
use crate::sessions::spaces::stored::{Member, Stored};
use crate::sessions::worktree::git::OpenPull;
use crate::vcs::pr::Counts;

/// 2026-12-06 14:02 UTC, in ms.
const NOW: u64 = 1_796_565_720_000;

fn id() -> SpaceId {
    SpaceId::from_random([7; 16])
}

/// A space `repo` of `roots`, which holds `worktrees`, and an editor.
fn space_of(roots: &[&str], worktrees: &[&str]) -> (Watch, Editor) {
    let mut watch = Watch::default();
    let first = Member::at(Path::new(roots[0]));
    let mut stored = Stored::of_repository(id(), "repo".to_owned(), first, 1);
    stored.members = (roots.iter())
        .map(|root| Member::at(Path::new(root)))
        .collect();
    stored.worktrees = worktrees.iter().map(PathBuf::from).collect();
    watch.spaces.recall(vec![stored], Vec::new(), false);
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "abc"));
    editor.set_frame_size(FrameSize {
        rows: 42,
        columns: 200,
    });
    (watch, editor)
}

/// Pull request `number` of `side` at `/src/r`, its session `side-work`.
fn recorded(number: u64, state: PullState, side: &str) -> SpacePull {
    let session = SessionId::parse("0000000a-0000-4000-8000-000000000000").unwrap();
    SpacePull {
        space: id(),
        repo: "github.com/o/r".to_owned(),
        root: PathBuf::from("/src/r"),
        number,
        branch: format!("{side}-v2"),
        title: format!("Title {number}"),
        state,
        created: None,
        ended: Some(1_796_550_000),
        worktree: PathBuf::from(format!("/src/r/.claude/worktrees/{side}")),
        sessions: vec![(session, format!("{side}-work"))],
        read: NOW,
        base: None,
        head: None,
        merge: None,
        landed: None,
        judged: None,
        by_hand: false,
    }
}

fn open(number: u64) -> OpenPull {
    OpenPull {
        number,
        branch: "b".into(),
        head: None,
        title: "t".into(),
        draft: false,
        review: None,
        counts: Counts::default(),
    }
}

/// What the echo area says.
fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

/// The text of the space's list.
fn text(watch: &Watch, list: &PullsList) -> String {
    watch.laid_list(list, (NOW, 0)).text
}

/// The session whose worktree the space no longer holds is said to be gone, and one found by
/// its tie has the branch it was pushed to.
#[test]
fn a_worktree_the_space_no_longer_holds_is_gone() {
    let (mut watch, mut editor) = space_of(&["/src/r"], &["/src/r/.claude/worktrees/side"]);
    watch.pulls = SpacePulls::recalled(vec![
        recorded(7, PullState::Open, "side"),
        recorded(5, PullState::Merged, "old"),
    ]);
    let pane = &mut watch.view.pane;
    let root = PathBuf::from("/src/r");
    pane.pulls_said.insert(root, (NOW - 60_000, None));
    let mut list = PullsList::new(&mut editor, "repo", Some(id()));
    list.columns = 100;
    assert_eq!(
        text(&watch, &list),
        "\
repo   1 open, 1 done   read 14:01

Open
  #7  Title 7                      side-work        side-v2

Merged, landed or closed
  #5  Title 5  merged 12-06 09:40  old-work (gone)  old-v2
"
    );
}

/// The open ones of the repositories that were read are counted, and the one `gh` may not run
/// in is named.
#[test]
fn what_its_repositories_gave_and_the_untrusted_one_are_said() {
    let roots = ["/src/api", "/src/docs", "/src/site", "/src/tools"];
    let (mut watch, mut editor) = space_of(&roots, &[]);
    let list = PullsList::new(&mut editor, "repo", Some(id()));
    assert_eq!(
        text(&watch, &list),
        "repo   not read yet\n\n  No pull request known yet\n"
    );
    watch.view.pane.pulls_reading.insert(roots[0].into());
    assert!(text(&watch, &list).starts_with("repo   not read yet, reading\u{2026}\n"));
    watch.view.pane.pulls_reading.clear();
    for (at, root) in roots[..3].iter().enumerate() {
        let pane = &mut watch.view.pane;
        pane.pulls_said.insert(root.into(), (NOW, None));
        pane.pulls
            .insert(root.into(), vec![open(u64::try_from(at).unwrap() + 1)]);
    }
    watch.pulls_untrusted(Path::new(roots[3]), NOW);
    assert_eq!(
        text(&watch, &list),
        "\
repo   read 14:02
\u{2717} tools not read: oso does not trust it

  No pull request of this space's worktrees
  3 are open in the repositories read: + adds one by number
"
    );
    // Every space's list, where `+` adds none.
    let every = PullsList::new(&mut editor, "every space", None);
    assert!(
        text(&watch, &every).ends_with("  3 are open in the repositories read\n"),
        "{}",
        text(&watch, &every)
    );
}

/// Why one was not added stands in its space's list while that is open, in place of what was
/// under way, until it is taken away; with the list closed the echo area says it.
#[test]
fn a_failed_add_is_said_in_its_list_or_once_that_is_closed_in_the_echo_area() {
    let (mut watch, mut editor) = space_of(&["/src/r"], &[]);
    let under_way = ["Reading PR #30".to_owned()];
    let why = || vec!["no repository is called wbe".to_owned()];
    let mut list = PullsList::new(&mut editor, "repo", Some(id()));
    list.columns = 100;
    list.open(&mut editor).unwrap();
    watch.pulls_list = Some(list);
    editor.message(under_way[0].as_str());
    watch.say_not_added(&mut editor, (&id(), " wbe#30 ", why()), &under_way);
    assert_eq!(echo(&editor), "");
    let said = "\u{2717} wbe#30 not added: no repository is called wbe\n";
    assert!(text(&watch, watch.pulls_list.as_ref().unwrap()).contains(said));

    // The next one takes its place, and the next `+` or `g` takes that away.
    watch.say_not_added(&mut editor, (&id(), "tools#30", why()), &under_way);
    let mut list = watch.pulls_list.take().unwrap();
    let shown = text(&watch, &list);
    assert!(
        shown.contains("tools#30 not added: ") && !shown.contains("wbe#30"),
        "{shown}"
    );
    list.ask_again();
    assert!(!text(&watch, &list).contains("not added"));

    // Every space's list is not its space's.
    let mut every = PullsList::new(&mut editor, "every space", None);
    every.open(&mut editor).unwrap();
    watch.pulls_list = Some(every);
    watch.say_not_added(&mut editor, (&id(), "wbe#30", why()), &under_way);
    let said = "wbe#30 not added: no repository is called wbe";
    assert_eq!(echo(&editor), said);

    watch.pulls_list = Some(list);
    editor.clear_echo();
    watch.say_not_added(&mut editor, (&id(), "wbe#30", why()), &under_way);
    assert_eq!(echo(&editor), said);
    assert!(watch.pulls_list.unwrap().not_added.is_none());
}
