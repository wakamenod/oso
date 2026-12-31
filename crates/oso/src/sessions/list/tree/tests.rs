//! The tree: projects, their worktrees in order and their sessions, external sessions under
//! their worktree or in `Other projects`, worktrees with no session, the spinner, the blink of
//! a waiting session, and its cost.
//!
//! Must not depend on: `app` or `dispatch`; plain data in, text out.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use oso_core::syntax::Highlight;

use super::super::cells::cells;
use super::super::{Entry, Group, Key, Line, List};
use super::{Project, Tree, Worktree};
use crate::sessions::state::{Reason, State};

const ASK: State = State::NeedsInput(Reason::Permission);
const DAY: Duration = Duration::from_secs(86_400);

fn wall() -> SystemTime {
    UNIX_EPOCH + DAY * 20_000
}

pub(in crate::sessions::list) fn session(key: u64, name: &str, state: State, dir: &str) -> Entry {
    Entry {
        key: Key::Hosted(key),
        name: name.to_owned(),
        space: String::new(),
        space_id: None,
        no_space: false,
        branch: None,
        state,
        since: Instant::now(),
        recap: String::new(),
        title: String::new(),
        pinned: false,
        archived: false,
        remote: false,
        not_resumed: None,
        stale_screen: false,
        doing: None,
        parent: None,
        report: None,
        dir: Some(PathBuf::from(dir)),
        repo: None,
    }
}

fn external(pid: u32, name: &str, dir: &str, repo: Option<&str>) -> Entry {
    Entry {
        key: Key::External(pid),
        repo: repo.map(PathBuf::from),
        ..session(0, name, State::Idle, dir)
    }
}

fn worktree(path: &str, branch: &str, made_days_ago: Option<u64>) -> Worktree {
    Worktree {
        path: PathBuf::from(path),
        branch: Some(branch.to_owned()),
        commit: None,
        primary: false,
        made: made_days_ago.map(|days| wall() - DAY * u32::try_from(days).unwrap()),
        active: made_days_ago.map(|days| wall() - DAY * u32::try_from(days).unwrap()),
        pull: None,
    }
}

pub(in crate::sessions::list) fn tree() -> Tree {
    let main = Worktree {
        primary: true,
        ..worktree("/w/oso", "main", None)
    };
    Tree {
        spaces: Tree::of_projects(vec![Project {
            root: PathBuf::from("/w/oso"),
            name: "oso".to_owned(),
            worktrees: vec![
                worktree("/w/oso/.claude/worktrees/old-fix", "old-fix", Some(3)),
                main,
                worktree("/w/oso/.claude/worktrees/pane", "feature/pane", Some(1)),
                worktree("/w/oso/.claude/worktrees/stale", "stale", Some(30)),
            ],
        }])
        .spaces,
        front_space: Some(crate::sessions::spaces::SpaceId::from_random([0; 16])),
        wall: Some(wall()),
        ..Default::default()
    }
}

pub(super) fn shown(list: &List, entries: &[Entry], width: usize) -> Vec<String> {
    let rendered = list.render(entries, width, Instant::now());
    for line in rendered.text.lines() {
        assert!(cells(line) <= width, "{line:?}");
    }
    rendered.text.lines().map(str::to_owned).collect()
}

/// `name` at the left and `right` at the right edge of a row 44 cells wide, one cell free.
pub(super) fn edges(name: &str, right: &str) -> String {
    let between = 43 - cells(name) - cells(right);
    format!("{name}{}{right}", " ".repeat(between))
}

#[test]
fn a_space_holds_its_worktrees_main_first_then_newest_and_their_sessions() {
    let mut list = List::default();
    list.set_tree(tree());
    let entries = [
        session(1, "oso-bb", State::Working, "/w/oso"),
        session(2, "pane-c3", ASK, "/w/oso/.claude/worktrees/pane/src"),
        external(9, "oso-2", "/w/oso", Some("/w/oso")),
    ];
    let rendered = list.render(&entries, 44, Instant::now());
    let text: Vec<&str> = rendered.text.lines().collect();
    let expected = [
        String::new(),
        " ▾ oso".to_owned(),
        // Two sessions in the main checkout: its heading, then oso's own first.
        "   ▾ main".to_owned(),
        edges("     ▶  oso-bb", "now"),
        edges("     ○  oso-2  outside", "now"),
        // One in a worktree: one row, called by the worktree, saying neither the session's own
        // name nor the branch (ADR 0140, as amended).
        edges("   ⚠  pane", "now"),
        "      approval".to_owned(),
        // Those with no session, folded away.
        "   ▸  2 other worktrees".to_owned(),
    ];
    assert_eq!(text, expected);
    // The one row is the session's, and noted as the worktree's too.
    let (id, pane) = (&list.tree().spaces[0].id, "/w/oso/.claude/worktrees/pane");
    assert_eq!(rendered.lines[5], Line::Session(Key::Hosted(2)));
    assert_eq!(rendered.merged, [(5, id.clone(), PathBuf::from(pane))]);
    list.fold(&rendered.lines[7]);
    let text = shown(&list, &entries, 44);
    assert_eq!(text[7], "   ▾  2 other worktrees");
    assert_eq!(text[8], edges("     \u{2800}  old-fix", "3d"));
    assert_eq!(text[9], edges("     \u{2800}  stale", "30d"));
    // The keys stop on a worktree no session marks.
    let read = crate::commands::agent_sessions::row_mark(text[8].chars());
    assert_eq!(read, Some((5, '\u{2800}')));
}

#[test]
fn every_other_external_session_goes_in_other_projects_by_directory() {
    let mut list = List::default();
    list.set_tree(tree());
    let entries = [
        external(9, "c", "/y/scripts", None),
        external(7, "posts", "/x/blog/posts", Some("/x/blog")),
        external(8, "blog", "/x/blog", Some("/x/blog")),
    ];
    let rendered = list.render(&entries, 44, Instant::now());
    let text: Vec<&str> = rendered.text.lines().collect();
    let other = text.len() - 1;
    assert_eq!(text[other], edges(" ▸ Other projects", "3"));
    assert_eq!(rendered.rooms, [other - 1], "{text:?}");
    assert_eq!(rendered.lines[other], Line::Header(Group::Other));
    list.fold(&Line::Header(Group::Other));
    let text = shown(&list, &entries, 44);
    let expected = [
        edges(" ▾ Other projects", "3"),
        edges("   ○  posts  blog", "now"),
        edges("   ○  blog", "now"),
        edges("   ○  c  scripts", "now"),
    ];
    assert_eq!(text[other..], expected);
}

/// What `rendered` draws the first `needle` of its text as.
pub(super) fn face_of(rendered: &super::super::Rendered, needle: &str) -> Option<Highlight> {
    let at = rendered.text.find(needle);
    let at = at.unwrap_or_else(|| panic!("{needle:?} in\n{}", rendered.text));
    (rendered.highlights.iter())
        .find(|(range, _)| range.start <= at && at < range.end)
        .map(|(_, face)| *face)
}

#[test]
fn names_are_bold_or_plain_or_quiet_and_only_idle_and_stopped_marks_have_no_colour() {
    let mut list = List::default();
    list.set_tree(tree());
    list.set_spin(Some(1));
    let at = |n: u64, name: &str, state| session(n, name, state, "/w/oso");
    let entries = [
        at(1, "waits", ASK),
        at(2, "broke", State::Failed),
        at(3, "works", State::Working),
        at(4, "ended", State::Done),
        at(5, "rests", State::Idle),
        session(6, "pane", State::Working, "/w/oso/.claude/worktrees/pane"),
    ];
    let rendered = list.render(&entries, 44, Instant::now());
    let face = |needle: &str| face_of(&rendered, needle);
    assert_eq!(face("oso"), Some(Highlight::SessionFront));
    assert_eq!(face("main"), None);
    let quiet = Some(Highlight::SessionQuiet);
    let expected = [
        ("⚠", Some(Highlight::SessionAlert), "waits", None),
        ("✗", Some(Highlight::SessionFailed), "broke", None),
        ("⠙", Some(Highlight::SessionWorking), "works", None),
        ("●", Some(Highlight::SessionDone), "ended", None),
        ("○", quiet, "rests", quiet),
    ];
    for (mark, mark_face, name, name_face) in expected {
        assert_eq!((face(mark), face(name)), (mark_face, name_face), "{name}");
    }
    assert_eq!(face("2 other"), quiet);
    // Each working session's mark spins, and no heading's does.
    let rows: Vec<&str> = rendered.text.lines().collect();
    let spinning: Vec<&str> = rendered.spinning.iter().map(|&at| rows[at]).collect();
    assert_eq!(spinning.len(), 2, "{rows:?}");
    assert!(spinning.iter().all(|row| row.contains('⠙')), "{spinning:?}");
}

#[test]
fn the_session_shown_is_marked_by_its_lines_alone() {
    let mut list = List::default();
    list.set_tree(tree());
    let entries = [
        session(1, "oso-bb", State::Working, "/w/oso"),
        session(2, "pane-c3", ASK, "/w/oso/.claude/worktrees/pane"),
    ];
    let none = list.render(&entries, 44, Instant::now());
    assert!(none.bands.shown.is_empty());
    list.set_shown(Some(Key::Hosted(2)), &entries);
    let rendered = list.render(&entries, 44, Instant::now());
    let its: Vec<usize> = (0..rendered.lines.len())
        .filter(|&at| rendered.lines[at] == Line::Session(Key::Hosted(2)))
        .collect();
    assert_eq!(its.len(), 2, "what it waits for too: {}", rendered.text);
    assert_eq!(rendered.bands.shown, its);
    assert_eq!(
        (&rendered.text, &rendered.highlights),
        (&none.text, &none.highlights)
    );
    // The by-state list marks it too.
    list.regroup();
    let by_state = list.render(&entries, 44, Instant::now());
    assert_eq!(by_state.bands.shown.len(), 2);
}

#[test]
fn a_waiting_session_s_mark_blinks_and_so_does_that_of_the_space_folded_over_it() {
    let mut list = List::default();
    list.set_tree(tree());
    let entries = [
        session(1, "oso-bb", State::Working, "/w/oso"),
        session(2, "pane", ASK, "/w/oso/.claude/worktrees/pane"),
        external(9, "oso-2", "/w/oso", Some("/w/oso")),
    ];
    let now = Instant::now();
    let inverse = |rendered: &super::super::Rendered| -> Vec<String> {
        (rendered.highlights.iter())
            .filter(|(_, face)| *face == Highlight::SessionAlertLit)
            .map(|(range, _)| rendered.text[range.clone()].to_owned())
            .collect()
    };
    list.set_blink(Some(true), None);
    let lit = list.render(&entries, 44, now);
    // Its row alone: its mark, and not its name; no heading over it, as it is in sight.
    assert_eq!(lit.blinking, [5], "{}", lit.text);
    assert_eq!(lit.bands.lit, [(5, 3..5)]);
    assert_eq!(inverse(&lit), ["⚠ "]);
    // The other beat: the same text, the mark in its own face, nothing filled.
    list.set_blink(Some(false), None);
    let unlit = list.render(&entries, 44, now);
    assert_eq!((&unlit.text, &unlit.blinking), (&lit.text, &lit.blinking));
    assert!(unlit.bands.lit.is_empty() && inverse(&unlit).is_empty());
    assert_eq!(face_of(&unlit, "⚠"), Some(Highlight::SessionAlert));
    // Folded, its space's does, at the right edge, the count beside it in its own face.
    list.fold(&lit.lines[1]);
    list.set_blink(Some(true), None);
    let folded = list.render(&entries, 44, now);
    let rows: Vec<&str> = folded.text.lines().collect();
    assert_eq!(rows, ["", &edges(" ▸ oso", "⚠  1   ▶  1")]);
    assert_eq!(folded.blinking, [1]);
    assert_eq!(folded.bands.lit, [(1, 32..34)]);
    assert_eq!(inverse(&folded), ["⚠ "]);
    assert_eq!(face_of(&folded, "1   ▶"), Some(Highlight::SessionAlert));
    assert_eq!(face_of(&folded, "▶"), Some(Highlight::SessionWorking));
    // On the other beat it still counts as blinking, so that the clock goes on.
    list.set_blink(Some(false), None);
    let folded = list.render(&entries, 44, now);
    assert_eq!(folded.blinking, [1]);
    assert!(folded.bands.lit.is_empty());
}

#[test]
fn a_worktree_whose_sessions_all_stopped_is_folded_with_their_count() {
    let mut list = List::default();
    list.set_tree(tree());
    let pane = "/w/oso/.claude/worktrees/pane";
    let entries = [
        session(2, "pane-c3", State::Stopped, pane),
        session(3, "pane-c4", State::Stopped, pane),
    ];
    let rendered = list.render(&entries, 44, Instant::now());
    let heading = Line::Worktree(list.tree().spaces[0].id.clone(), PathBuf::from(pane));
    let at = rendered.lines.iter().position(|line| *line == heading);
    let at = at.unwrap_or_else(|| panic!("{}", rendered.text));
    let row = rendered.text.lines().nth(at).unwrap();
    assert_eq!(row, edges("   ▸ pane", "2"));
    assert!(!rendered.text.contains("pane-c3"), "{}", rendered.text);
    list.fold(&heading);
    let text = shown(&list, &entries, 44);
    assert!(text[at + 1].starts_with("     ■  pane-c3"), "{text:?}");
}

#[test]
fn names_from_git_are_cleaned() {
    let mut tree = tree();
    // The main checkout, called by its branch.
    let worktree = &mut tree.spaces[0].projects[0].worktrees[1];
    worktree.branch = Some("evil\u{202E}\nbranch".to_owned());
    worktree.pull = Some("PR #12 open\u{202e}".into());
    let mut list = List::default();
    list.set_tree(tree);
    let text = shown(&list, &[], 60);
    // One with a pull request keeps its row with no session: what it is called, then the rest.
    let row = text.iter().find(|row| row.contains("PR #12"));
    let row = row.unwrap_or_else(|| panic!("{text:?}"));
    assert!(
        row.starts_with("   \u{2800}  evil branch  PR #12 open  primary"),
        "{row:?}"
    );
}

#[test]
fn archived_sessions_say_where_they_ran_and_stand_still() {
    let mut list = List::default();
    list.set_tree(tree());
    list.set_spin(Some(0));
    list.set_blink(Some(true), None);
    let archived = |n, name: &str, state| Entry {
        archived: true,
        space: "oso".to_owned(),
        ..session(n, name, state, "/w/oso")
    };
    let entries = [
        archived(9, "gone", State::Stopped),
        archived(8, "asks", ASK),
        archived(7, "works", State::Working),
    ];
    list.fold(&Line::Header(Group::Archived));
    let rendered = list.render(&entries, 44, Instant::now());
    let text: Vec<&str> = rendered.text.lines().collect();
    let at = text.iter().position(|row| row.starts_with(" ▾ Archived"));
    let at = at.unwrap_or_else(|| panic!("{text:#?}"));
    assert_eq!(text[at], edges(" ▾ Archived", "3"));
    assert!(text[at + 1].starts_with("   ⚠  asks  oso"), "{text:#?}");
    assert!(text[at + 3].starts_with("   ▶  works  oso"), "{text:#?}");
    assert!(text[at + 4].starts_with("   ■  gone  oso"), "{text:#?}");
    assert!(rendered.spinning.is_empty() && rendered.blinking.is_empty());
}

/// What is drawn inverse is just its fill, at any width, for a row's mark and for a roll-up's:
/// never off it, where it would draw unseen in the background's colour, and over all of it, the
/// mark and the space after it, or the mark alone where its row ends with it. So a mark's image
/// spills into that space as on the other beat, rather than keep to its own cell at the fill's
/// left (ADR 0231).
#[test]
fn whatever_is_drawn_inverse_is_just_its_fill_at_any_width() {
    let mut list = List::default();
    list.set_tree(tree());
    let entries = [
        session(
            2,
            "pane-c3-with-a-long-name",
            ASK,
            "/w/oso/.claude/worktrees/pane",
        ),
        session(3, "main-asks", ASK, "/w/oso"),
    ];
    list.set_blink(Some(true), None);
    for folded in [false, true] {
        if folded {
            list.fold(&list.render(&entries, 44, Instant::now()).lines[1]);
        }
        let mut lit_somewhere = false;
        for width in 1..60 {
            let rendered = list.render(&entries, width, Instant::now());
            let starts: Vec<usize> = std::iter::once(0)
                .chain(rendered.text.match_indices('\n').map(|(at, _)| at + 1))
                .collect();
            let mut inverse = Vec::new();
            for (range, highlight) in &rendered.highlights {
                if *highlight != Highlight::SessionAlertLit {
                    continue;
                }
                let line = starts.iter().rposition(|&at| at <= range.start).unwrap();
                assert!(
                    rendered.text.is_char_boundary(range.end)
                        && rendered.text.is_char_boundary(range.start),
                    "{width} {range:?} {:?}",
                    rendered.text
                );
                let from = cells(&rendered.text[starts[line]..range.start]);
                let to = from + cells(&rendered.text[range.clone()]);
                inverse.push((line, from..to));
            }
            assert_eq!(inverse, rendered.bands.lit, "{width}:\n{}", rendered.text);
            lit_somewhere |= !inverse.is_empty();
        }
        assert!(lit_somewhere, "folded: {folded}");
    }
}

#[test]
fn nothing_blinks_in_front_of_the_person_outside_oso_or_while_still() {
    let mut list = List::default();
    list.set_tree(tree());
    let mut entries = vec![session(2, "pane-c3", ASK, "/w/oso/.claude/worktrees/pane")];
    let now = Instant::now();
    // The session in front of the person does not blink.
    list.set_blink(Some(true), Some(Key::Hosted(2)));
    let rendered = list.render(&entries, 44, now);
    assert!(rendered.blinking.is_empty() && rendered.bands.lit.is_empty());
    // Another program's session that needs input stays quiet.
    entries[0] = Entry {
        key: Key::External(9),
        ..entries[0].clone()
    };
    list.set_blink(Some(true), None);
    let rendered = list.render(&entries, 44, now);
    assert!(rendered.blinking.is_empty(), "{}", rendered.text);
    // Failed, done and idle never blink; nor anything with the blink off.
    for state in [State::Failed, State::Done, State::Idle] {
        let entries = [session(
            2,
            "pane-c3",
            state,
            "/w/oso/.claude/worktrees/pane",
        )];
        assert!(
            list.render(&entries, 44, now).blinking.is_empty(),
            "{state}"
        );
    }
    list.set_blink(None, None);
    let entries = [session(2, "pane-c3", ASK, "/w/oso/.claude/worktrees/pane")];
    assert!(list.render(&entries, 44, now).blinking.is_empty());
}

#[test]
fn in_the_tree_a_blinks_beat_costs_no_more_than_a_spinners_tick() {
    let rows = |state: State| -> Vec<Entry> {
        (0..40)
            .map(|n| {
                let state = if n < 20 { state } else { State::Idle };
                let name = format!("m4-session-number-{n}");
                session(n, &name, state, "/w/oso/.claude/worktrees/pane")
            })
            .collect()
    };
    let mut list = List::default();
    list.set_tree(tree());
    let (tick, beat) = super::super::tests::tick_and_beat(list, &rows(ASK), &rows(State::Working));
    // Each waiting row takes a second line, as by state.
    assert!(
        cfg!(debug_assertions) || beat <= tick * 3 / 2,
        "{beat:?} against {tick:?}"
    );
}

#[test]
fn twenty_worktrees_forty_sessions_and_three_hundred_folded_externals_render_in_budget() {
    let t = Instant::now();
    let mut worktrees: Vec<Worktree> = (0..20)
        .map(|n| worktree(&format!("/w/oso/.claude/worktrees/wt-{n}"), "b", Some(n)))
        .collect();
    worktrees[0].primary = true;
    worktrees[0].path = PathBuf::from("/w/oso");
    let tree = Tree {
        spaces: Tree::of_projects(vec![Project {
            root: PathBuf::from("/w/oso"),
            name: "oso".to_owned(),
            worktrees,
        }])
        .spaces,
        wall: Some(wall()),
        ..Default::default()
    };
    let front_space = tree.spaces[0].id.clone();
    let tree = Tree {
        front_space: Some(front_space),
        ..tree
    };
    // Half named after their worktree, so their titles label them; every fifth nested: every
    // path of a row is taken.
    let mut entries: Vec<Entry> = (0..40)
        .map(|n| {
            let dir = format!("/w/oso/.claude/worktrees/wt-{}", n % 20);
            let name = if n % 2 == 0 {
                format!("wt-{}", n % 20)
            } else {
                format!("session-{n}")
            };
            let mut entry = session(
                n,
                &name,
                [ASK, State::Working, State::Idle][n as usize % 3],
                &dir,
            );
            entry.title = "t".repeat(80);
            entry.parent = (n % 5 == 4 && n >= 20).then(|| Key::Hosted(n - 20));
            entry
        })
        .collect();
    entries.extend((0..300).map(|n| external(10_000 + n, "x", &format!("/x/p{}", n % 30), None)));
    let mut list = List::default();
    list.set_tree(tree);
    list.set_spin(Some(0));
    let mut best = Duration::MAX;
    for _ in 0..10 {
        let start = Instant::now();
        let rendered = list.render(&entries, 44, t);
        best = best.min(start.elapsed());
        assert!(rendered.lines.len() > 60);
    }
    // A debug build is several times slower; the budget is a release build's (ADR 0131).
    assert!(cfg!(debug_assertions) || best.as_micros() < 500, "{best:?}");
}

#[test]
fn a_directory_is_held_by_its_deepest_worktree_and_a_project_found_by_its_root() {
    let tree = tree();
    let held = |dir: &str| {
        tree.holding(std::path::Path::new(dir))
            .map(|(project, worktree)| (project.name.as_str(), worktree.path.clone()))
    };
    assert_eq!(
        held("/w/oso/.claude/worktrees/pane/crates"),
        Some(("oso", PathBuf::from("/w/oso/.claude/worktrees/pane")))
    );
    assert_eq!(held("/w/oso/src"), Some(("oso", PathBuf::from("/w/oso"))));
    // A sibling whose name only starts the same is not inside.
    assert_eq!(held("/w/oso-other"), None);
    assert!(tree.project(std::path::Path::new("/w/oso")).is_some());
    assert!(tree.project(std::path::Path::new("/w/oso/src")).is_none());
}

pub(in crate::sessions::list) mod spaces;
