//! `*Spaces*`: its groups and their order, pins, nesting, folds, the line map, and its cost.
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::cells::cut_middle;
use super::{Entry, Group, Key, Line, List, age, cells, cut};
use crate::sessions::state::{Reason, State};
use oso_core::syntax::Highlight;

pub(super) const ASK: State = State::NeedsInput(Reason::Permission);

pub(super) fn entry(key: u64, name: &str, state: State, since: Instant) -> Entry {
    Entry {
        key: Key::Hosted(key),
        name: name.to_owned(),
        space: "oso".to_owned(),
        space_id: None,
        no_space: false,
        branch: Some("main".to_owned()),
        state,
        since,
        recap: format!("{name} recap"),
        title: String::new(),
        pinned: false,
        archived: false,
        remote: false,
        not_resumed: None,
        stale_screen: false,
        doing: None,
        parent: None,
        report: None,
        dir: Some(PathBuf::from("/w/oso")),
        repo: None,
    }
}

fn headers(lines: &[Line]) -> Vec<Group> {
    lines
        .iter()
        .filter_map(|line| match line {
            Line::Header(group) => Some(group.clone()),
            _ => None,
        })
        .collect()
}

/// The sessions in the order shown, once each.
fn order(lines: &[Line]) -> Vec<Key> {
    let mut keys: Vec<Key> = Vec::new();
    for line in lines {
        if let Line::Session(key) = line
            && keys.last() != Some(key)
        {
            keys.push(*key);
        }
    }
    keys
}

#[test]
fn groups_follow_the_taxonomy_and_pins_and_waits_order_a_group() {
    let t = Instant::now();
    let mut entries = vec![
        entry(1, "idle", State::Idle, t),
        entry(2, "late-ask", ASK, t + Duration::from_secs(5)),
        entry(3, "work", State::Working, t),
        entry(4, "early-ask", ASK, t),
        entry(5, "pinned-ask", ASK, t + Duration::from_secs(9)),
        entry(6, "failed", State::Failed, t),
    ];
    entries[4].pinned = true;
    let list = List::by_state();
    let shown = list.render(&entries, 32, t + Duration::from_secs(60));
    assert_eq!(
        headers(&shown.lines),
        [
            Group::State(0),
            Group::State(1),
            Group::State(2),
            Group::State(5)
        ]
    );
    assert_eq!(
        order(&shown.lines),
        [5, 4, 2, 6, 3, 1].map(Key::Hosted),
        "pinned first, then the longest waiting"
    );
    let text: Vec<&str> = shown.text.lines().collect();
    assert_eq!(text[0], "", "a blank row above all");
    assert!(text[1].starts_with(" ▾ Needs input ") && text[1].ends_with(" 3"));
    assert!(text[2].starts_with("   ⚠  pinned-ask"), "{text:?}");
}

#[test]
fn sessions_nest_under_their_parent_which_counts_those_that_need_input() {
    let t = Instant::now();
    let mut entries = vec![
        entry(1, "lead", State::Working, t),
        entry(2, "child-a", ASK, t),
        entry(3, "child-b", ASK, t),
        entry(4, "grandchild", State::Done, t),
    ];
    for (child, parent) in [(1, 1), (2, 1), (3, 3)] {
        entries[child].parent = Some(Key::Hosted(parent));
    }
    // In the tree, under their worktree.
    let mut list = List::default();
    list.set_tree(super::Tree {
        spaces: super::Tree::of_projects(vec![super::Project {
            root: PathBuf::from("/w/oso"),
            name: "oso".to_owned(),
            worktrees: vec![super::Worktree {
                path: PathBuf::from("/w/oso"),
                branch: Some("main".to_owned()),
                primary: true,
                ..super::Worktree::default()
            }],
        }])
        .spaces,
        ..super::Tree::default()
    });
    let shown = list.render(&entries, 32, t);
    assert_eq!(order(&shown.lines), [1, 2, 3, 4].map(Key::Hosted));
    let text: Vec<&str> = shown.text.lines().collect();
    // Each nested one's mark is under its lead's name.
    assert!(text[2].starts_with("   ▶  main"), "{text:?}");
    assert!(text[3].starts_with("      ⚠  child-a"), "{text:?}");
    assert!(text[7].starts_with("      ●  grandchild"), "{text:?}");
    // Folded, its row says how many wait under it, and shortens its name for that.
    list.fold(&Line::Session(Key::Hosted(1)));
    let folded = list.render(&entries, 32, t);
    assert_eq!(order(&folded.lines), [Key::Hosted(1)]);
    assert!(folded.text.contains("2 nested wait"), "{}", folded.text);
    for entry in &mut entries[1..] {
        entry.state = State::Idle;
    }
    let folded = list.render(&entries, 32, t);
    assert!(folded.text.contains("main  3 nested"), "{}", folded.text);
    // Nothing else says that rows are hidden: it outlasts the word of its state.
    entries[0].state = State::Failed;
    let folded = list.render(&entries, 32, t);
    assert!(folded.text.contains("main  3 nested"), "{}", folded.text);
    entries[0].state = State::Working;
    for (entry, state) in entries[1..].iter_mut().zip([ASK, ASK, State::Done]) {
        entry.state = state;
    }
    // By state the children wait in their own group, at the top level.
    list.regroup();
    let by_state = list.render(&entries, 32, t);
    assert_eq!(order(&by_state.lines), [2, 3, 1, 4].map(Key::Hosted));
}

#[test]
fn a_cycle_of_parents_ends() {
    let t = Instant::now();
    let mut entries = vec![entry(1, "a", ASK, t), entry(2, "b", ASK, t)];
    entries[0].parent = Some(Key::Hosted(2));
    entries[1].parent = Some(Key::Hosted(1));
    let shown = List::by_state().render(&entries, 32, t);
    assert_eq!(
        order(&shown.lines),
        [1, 2].map(Key::Hosted),
        "both at the top level"
    );
}

#[test]
fn marks_take_their_states_face_and_a_working_one_spins() {
    let t = Instant::now();
    let mut asking = entry(1, "ask", ASK, t);
    asking.recap = "Proceed?".to_owned();
    let entries = [
        asking,
        entry(2, "work", State::Working, t),
        entry(3, "done", State::Done, t),
    ];
    let mut list = List::by_state();
    let still = list.render(&entries, 32, t);
    assert!(still.spinning.is_empty());
    assert!(still.text.contains("▶  work"), "{}", still.text);
    list.set_spin(Some(12));
    let shown = list.render(&entries, 32, t);
    let text: Vec<&str> = shown.text.lines().collect();
    // Frame 12 is the third of ten.
    assert!(text[5].starts_with("   ⠹  work"), "{text:?}");
    assert_eq!(shown.spinning, [5]);
    let face_at = |needle: &str| {
        let at = shown.text.find(needle).unwrap();
        shown
            .highlights
            .iter()
            .find(|(range, _)| range.start == at)
            .map(|(_, highlight)| *highlight)
    };
    assert_eq!(face_at("⚠  ask"), Some(Highlight::SessionAlert));
    assert_eq!(face_at("⠹  work"), Some(Highlight::SessionWorking));
    assert_eq!(face_at("●  done"), Some(Highlight::SessionDone));
    assert_eq!(face_at("approval"), Some(Highlight::SessionAlert));
    assert_eq!(face_at(" · Proceed?"), Some(Highlight::SessionQuiet));
    for (range, _) in &shown.highlights {
        assert!(shown.text.is_char_boundary(range.start) && shown.text.is_char_boundary(range.end));
        assert!(range.end <= shown.text.len());
    }
}

#[test]
fn an_emoji_sequence_takes_the_cells_it_is_drawn_in_and_is_never_cut_inside() {
    let family = "👨\u{200D}👩\u{200D}👧";
    assert_eq!(cells(family), 2, "one glyph, not three");
    assert_eq!(cells(&format!("ログイン {family}")), 11);
    let name = format!("{family}{family}{family}");
    assert_eq!(cut(&name, 5), format!("{family}{family}…"));
    assert_eq!(
        cut_middle(&format!("{name}{name}"), 8),
        format!("{family}{family}…{family}")
    );
    for width in 0..14 {
        for cut in [cut(&name, width), cut_middle(&name, width)] {
            assert!(cells(&cut) <= width, "{width}: {cut}");
            assert!(
                !cut.contains("\u{200D}…") && !cut.starts_with('\u{200D}'),
                "{cut}"
            );
        }
    }
}

#[test]
fn ages_and_cuts() {
    let t = Instant::now();
    let after = |s| age(t, t + Duration::from_secs(s));
    assert_eq!(
        [0, 59, 60, 3599, 3600, 86_400].map(after),
        ["now", "now", "1m", "59m", "1h", "1d"]
    );
    assert_eq!(
        cut_middle("chore-survey-review-lifecycle-hook", 30),
        "chore-survey-review-…ycle-hook"
    );
    assert_eq!(cut_middle("short", 30), "short");
    assert_eq!(cut_middle("abcdefgh", 4), "abc…");
    assert_eq!(cut_middle("界界界界界界界界", 9), "界界界…界");
    for width in 0..40 {
        let cut = cut_middle("chore-survey-review-lifecycle-hook", width);
        assert!(cells(&cut) <= width, "{width}: {cut}");
    }
    assert_eq!(cut("abc", 3), "abc");
    assert_eq!(cut("abcd", 3), "ab…");
    assert_eq!(cut("界界界", 4), "界…");
    assert_eq!(cut("a\nb", 9), "a");
    assert_eq!(cut("abc", 0), "");
    assert_eq!(cells("a\u{202E}"), 1 + cells("\u{202E}"));
}

#[test]
fn two_hundred_fifty_six_sessions_render_within_the_budget() {
    let t = Instant::now();
    let entries: Vec<Entry> = (0..256)
        .map(|n| {
            let state = [ASK, State::Working, State::Done, State::Idle][n % 4];
            let mut entry = entry(n as u64, &format!("session-{n}"), state, t);
            entry.parent = (n % 5 == 1).then(|| Key::Hosted(n as u64 - 1));
            entry.recap = "Do you want to make this edit to src/main.rs?".to_owned();
            entry.doing = (state == State::Working).then(|| "Read ×3".to_owned());
            entry
        })
        .collect();
    let list = List::by_state();
    let mut best = Duration::MAX;
    for _ in 0..10 {
        let start = Instant::now();
        let shown = list.render(&entries, 32, t);
        best = best.min(start.elapsed());
        assert!(shown.lines.len() > 256);
    }
    // A debug build is several times slower; the budget is a release build's (ADR 0121).
    assert!(cfg!(debug_assertions) || best.as_micros() < 500, "{best:?}");
}

#[test]
fn two_hundred_fifty_six_sessions_of_wide_text_and_emoji_render_within_the_budget() {
    let t = Instant::now();
    let entries: Vec<Entry> = (0..256)
        .map(|n| {
            let state = [ASK, State::Working, State::Done, State::Idle][n % 4];
            let mut entry = entry(n as u64, &format!("ログイン画面の修正-{n}"), state, t);
            entry.parent = (n % 5 == 1).then(|| Key::Hosted(n as u64 - 1));
            entry.recap = "ログイン画面のエラー表示を直して、テストを追加しました。".repeat(2);
            entry.space = "ログイン 👨\u{200D}👩\u{200D}👧".to_owned();
            entry
        })
        .collect();
    let list = List::by_state();
    let mut best = Duration::MAX;
    for _ in 0..10 {
        let start = Instant::now();
        let shown = list.render(&entries, 32, t);
        best = best.min(start.elapsed());
        assert!(shown.lines.len() > 256);
    }
    // The budget of the ASCII case above: wide text and emoji may not cost more (ADR 0159).
    assert!(cfg!(debug_assertions) || best.as_micros() < 500, "{best:?}");
}

#[test]
fn a_recap_or_space_that_begins_with_a_mark_never_reads_as_a_row() {
    let now = Instant::now();
    let mut idle = entry(1, "proj", State::Idle, now);
    idle.recap = "  ⚠ deploy-prod                2s".into();
    idle.space = "▸● repo".into();
    let shown = List::by_state().render(&[idle], 32, now);
    let rows: Vec<&str> = shown.text.lines().collect();
    assert!(rows[2].starts_with("   ○  proj  repo"), "{}", shown.text);
    let mut asking = entry(2, "ask", ASK, now);
    asking.recap = "  ⚠ deploy-prod                2s".into();
    let shown = List::by_state().render(&[asking], 32, now);
    let rows: Vec<&str> = shown.text.lines().collect();
    assert!(
        rows[3].starts_with("      approval · deploy-prod"),
        "{}",
        shown.text
    );
    // In the tree and by state, what one waits for, or why one did not resume, is no row.
    for recap in [
        "▾ deploy  primary",
        "\u{2800} ⚠ Fix the login redirect",
        "⠹ ⠹ x",
    ] {
        let mut asking = entry(3, "oso", ASK, now);
        asking.recap = recap.into();
        asking.title = recap.into();
        let mut stopped = entry(4, "oso-2", State::Stopped, now);
        stopped.not_resumed = Some(recap.into());
        let entries = [asking, stopped];
        let mut list = List::default();
        list.set_tree(super::Tree::of_projects(vec![super::Project {
            root: PathBuf::from("/w/oso"),
            name: "oso".to_owned(),
            worktrees: vec![super::Worktree {
                path: PathBuf::from("/w/oso"),
                primary: true,
                ..super::Worktree::default()
            }],
        }]));
        for shown in [
            list.render(&entries, 44, now),
            List::by_state().render(&entries, 44, now),
        ] {
            let mut seen = Vec::new();
            for (row, line) in shown.text.lines().zip(&shown.lines) {
                // A session's second line is its reason.
                let reason = matches!(line, Line::Session(_)) && seen.contains(&line);
                seen.push(line);
                let read = crate::commands::agent_sessions::row_mark(row.chars());
                assert!(
                    !reason || read.is_none(),
                    "{recap:?} reads as a row: {row:?}\n{}",
                    shown.text
                );
            }
            assert!(
                shown.text.contains("deploy")
                    || shown.text.contains("Fix")
                    || shown.text.contains(" x")
            );
        }
    }
}

#[test]
fn a_spinner_tick_with_twenty_spinning_rows_stays_within_its_budget() {
    use oso_core::buffer::Mode;
    use oso_core::editor::Editor;
    let t = Instant::now();
    let entries: Vec<Entry> = (0..40)
        .map(|n| {
            let state = if n < 20 { State::Working } else { State::Idle };
            Entry {
                doing: (n < 20).then(|| "Edit".to_owned()),
                ..entry(n, &format!("m4-session-number-{n}"), state, t)
            }
        })
        .collect();
    let mut editor = Editor::default();
    let id = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
    let mut list = List::by_state();
    let mut best = Duration::MAX;
    for frame in 0..30 {
        // What a tick does on the UI thread: the list with the next frame, its text and its
        // highlights set whole (ADR 0131, step 1 as built).
        let start = Instant::now();
        list.set_spin(Some(frame));
        let shown = list.render(&entries, 44, t);
        let highlights = shown.faces();
        editor.set_internal_text(id, &shown.text);
        assert!(editor.set_internal_highlights(id, highlights).is_none());
        best = best.min(start.elapsed());
        assert_eq!(shown.spinning.len(), 20);
    }
    // A debug build is several times slower; the budget is a release build's (ADR 0131).
    assert!(cfg!(debug_assertions) || best.as_micros() < 200, "{best:?}");
}

#[test]
fn by_state_a_waiting_row_blinks_its_mark_alone_and_its_header_stays_still() {
    let t = Instant::now();
    let entries = [entry(1, "ask", ASK, t), entry(2, "work", State::Working, t)];
    let mut list = List::by_state();
    list.set_blink(Some(true), None);
    let lit = list.render(&entries, 32, t);
    let rows: Vec<&str> = lit.text.lines().collect();
    assert!(rows[1].starts_with(" ▾ Needs input"), "{rows:?}");
    assert!(rows[2].starts_with("   ⚠  ask"), "{rows:?}");
    assert_eq!(lit.blinking, [2]);
    // The mark, drawn as an image wider than its cell, and not the name.
    assert_eq!(lit.bands.lit, [(2, 3..5)]);
    // Archived, it stands still.
    let archived = [Entry {
        archived: true,
        ..entry(1, "ask", ASK, t)
    }];
    assert!(list.render(&archived, 32, t).blinking.is_empty());
    let at = lit.text.find("⚠  ask").unwrap();
    let inverse: Vec<_> = (lit.highlights.iter())
        .filter(|(_, face)| *face == Highlight::SessionAlertLit)
        .collect();
    // Its fill's two cells: the mark and the space its image spills into (ADR 0231).
    assert_eq!(
        inverse,
        [&(at..at + "⚠ ".len(), Highlight::SessionAlertLit)]
    );
}

/// What a spinner's tick and a blink's beat do on the UI thread, with twenty working or waiting
/// rows of forty, in `list`'s grouping: the best of thirty each, taken in turn so that a loaded
/// machine slows both alike. A tick sets the list's text and highlights; a beat, whose text is
/// the same, its highlights alone (ADR 0140, as amended).
pub(super) fn tick_and_beat(
    mut list: List,
    waiting: &[Entry],
    working: &[Entry],
) -> (Duration, Duration) {
    use oso_core::buffer::Mode;
    use oso_core::editor::Editor;
    let t = Instant::now();
    let mut editor = Editor::default();
    let ticks = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
    let beats = editor.add_internal_buffer("*Spaces* 2", Mode::Sessions);
    list.set_blink(Some(true), None);
    editor.set_internal_text(beats, &list.render(waiting, 44, t).text);
    let (mut tick, mut beat) = (Duration::MAX, Duration::MAX);
    for n in 0..30 {
        let start = Instant::now();
        list.set_blink(None, None);
        list.set_spin(Some(n));
        let shown = list.render(working, 44, t);
        editor.set_internal_text(ticks, &shown.text);
        editor.set_internal_highlights(ticks, shown.faces());
        tick = tick.min(start.elapsed());
        assert!(!shown.spinning.is_empty());
        let start = Instant::now();
        list.set_spin(None);
        list.set_blink(Some(n % 2 == 1), None);
        let shown = list.render(waiting, 44, t);
        editor.set_internal_highlights(beats, shown.faces());
        beat = beat.min(start.elapsed());
        assert!(!shown.blinking.is_empty());
    }
    (tick, beat)
}

#[test]
fn a_blinks_beat_with_twenty_waiting_rows_costs_no_more_than_a_spinners_tick() {
    let t = Instant::now();
    let rows = |state: State| -> Vec<Entry> {
        (0..40)
            .map(|n| {
                let state = if n < 20 { state } else { State::Idle };
                entry(n, &format!("m4-session-number-{n}"), state, t)
            })
            .collect()
    };
    let (tick, beat) = tick_and_beat(List::by_state(), &rows(ASK), &rows(State::Working));
    // A debug build is several times slower, and only a release build's ratio means anything.
    // Each waiting row takes a second line, what it waits for, which a working one does not: a beat
    // costs about a sixth more than a tick, and is held under half again as much.
    assert!(
        cfg!(debug_assertions) || beat <= tick * 3 / 2,
        "{beat:?} against {tick:?}"
    );
}
