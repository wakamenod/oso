//! The tests of the task list's state: which list it opens on, and how its keys move through
//! the lists (ADR 0191, E3).
//!
//! Must not depend on: the editor or processes; the lists are written by hand.

use super::super::api::{Id, Project, Task};
use super::{Chosen, Lists, TABS, Tab, View};

pub(crate) fn task(n: u64) -> Task {
    Task {
        id: Id::of(n).unwrap(),
        title: format!("task {n}"),
        note: String::new(),
        url: String::new(),
        state: String::new(),
        project: None,
        project_title: String::new(),
        context_id: None,
        context: String::new(),
        waiting_for: String::new(),
        scheduled_on: String::new(),
        created_at: String::new(),
        recurrence: String::new(),
        recurrence_ends_on: String::new(),
        area: String::new(),
        version: 1,
        working: false,
    }
}

pub(crate) fn project(n: u64) -> Project {
    Project {
        id: Id::of(n).unwrap(),
        title: format!("project {n}"),
        url: String::new(),
        status: "active".into(),
        area: String::new(),
        version: 1,
        next_count: 1,
        review_on: String::new(),
    }
}

/// Lists of `counts[i]` tasks each, ids from `100 * (i + 1)`, and `projects` projects.
pub(crate) fn lists(counts: [u64; 6], projects: u64) -> Lists {
    let mut lists = Lists::default();
    let states = ["inbox", "next", "waiting", "scheduled", "later", "someday"];
    for (i, count) in counts.into_iter().enumerate() {
        let base = 100 * (i as u64 + 1);
        let task = |n| Task {
            state: states[i].into(),
            ..task(base + n)
        };
        lists.tasks[i] = (1..=count).map(task).collect();
    }
    lists.projects = (1..=projects).map(project).collect();
    lists
}

fn chosen_id(view: &View, lists: &Lists) -> Option<u64> {
    view.chosen(lists).map(|chosen| match chosen {
        Chosen::Task(task) => task.id.get(),
        Chosen::Project(project) => project.id.get(),
    })
}

#[test]
fn the_tabs_go_as_enghi_el_s() {
    let labels: Vec<&str> = TABS.iter().map(|tab| tab.label()).collect();
    assert_eq!(
        labels,
        [
            "Inbox",
            "Next",
            "Waiting",
            "Scheduled",
            "Later",
            "Someday",
            "Projects"
        ]
    );
    assert_eq!(TABS[6], Tab::Projects);
}

#[test]
fn it_opens_on_the_inbox_or_on_next_when_the_inbox_is_empty() {
    let full = lists([2, 3, 0, 0, 0, 0], 0);
    let view = View::new(&full);
    assert_eq!(view.tab, 0);
    assert_eq!(chosen_id(&view, &full), Some(101));
    let empty = lists([0, 3, 0, 0, 0, 0], 0);
    let view = View::new(&empty);
    assert_eq!(view.tab, 1);
    assert_eq!(chosen_id(&view, &empty), Some(201));
    assert_eq!(view.last, None);
}

#[test]
fn j_and_k_stop_at_the_ends() {
    let lists = lists([3, 0, 0, 0, 0, 0], 0);
    let mut view = View::new(&lists);
    view.up(&lists);
    assert_eq!(view.index(&lists), 0);
    for _ in 0..5 {
        view.down(&lists);
    }
    assert_eq!(view.index(&lists), 2);
    assert_eq!(chosen_id(&view, &lists), Some(103));
    view.up(&lists);
    assert_eq!(chosen_id(&view, &lists), Some(102));
}

#[test]
fn each_list_keeps_its_row_and_tab_wraps_both_ways() {
    let lists = lists([3, 4, 0, 0, 0, 0], 2);
    let mut view = View::new(&lists);
    view.down(&lists);
    view.turn(&lists, false);
    assert_eq!(view.tab, 1);
    view.down(&lists);
    view.down(&lists);
    assert_eq!(chosen_id(&view, &lists), Some(203));
    view.turn(&lists, true);
    assert_eq!(chosen_id(&view, &lists), Some(102));
    view.turn(&lists, true);
    assert_eq!(view.tab, 6);
    assert_eq!(chosen_id(&view, &lists), Some(1));
    view.turn(&lists, false);
    assert_eq!(view.tab, 0);
    // An empty list chooses nothing, and moving in it does nothing.
    view.turn(&lists, false);
    view.turn(&lists, false);
    assert_eq!(view.tab, 2);
    view.down(&lists);
    assert_eq!(view.chosen(&lists), None);
    assert_eq!(view.index(&lists), 0);
}

#[test]
fn a_reload_keeps_the_row_or_the_last_one() {
    let before = lists([5, 0, 0, 0, 0, 0], 0);
    let mut view = View::new(&before);
    view.down(&before);
    view.down(&before);
    assert_eq!(chosen_id(&view, &before), Some(103));
    // The chosen task moved away: the one after it takes its row.
    let mut after = before.clone();
    after.tasks[0].remove(2);
    assert_eq!(chosen_id(&view, &after), Some(104));
    // A list that grew shorter than the row chooses its last.
    let shorter = lists([2, 0, 0, 0, 0, 0], 0);
    assert_eq!(view.index(&shorter), 1);
    assert_eq!(chosen_id(&view, &shorter), Some(102));
    // Moving from there goes from the row it shows.
    view.up(&shorter);
    assert_eq!(chosen_id(&view, &shorter), Some(101));
}

#[test]
fn the_inbox_is_put_oldest_first() {
    let mut lists = lists([3, 0, 0, 0, 0, 0], 0);
    lists.tasks[0][0].created_at = "2026-11-29 10:00:00".into();
    lists.tasks[0][1].created_at = "2026-11-01 10:00:00".into();
    lists.tasks[0][2].created_at = "2026-11-15 10:00:00".into();
    lists.sort_inbox();
    let ids: Vec<u64> = lists.tasks[0].iter().map(|t| t.id.get()).collect();
    assert_eq!(ids, [102, 103, 101]);
}

#[test]
fn a_reload_keeps_the_chosen_task_where_it_went() {
    let before = lists([4, 3, 0, 0, 0, 0], 2);
    let mut view = View::new(&before);
    view.down(&before);
    view.down(&before);
    view.turn(&before, false);
    view.down(&before);
    view.turn(&before, true);
    assert_eq!(chosen_id(&view, &before), Some(103));
    // A row above went: the chosen task is still the one chosen, a row up.
    let mut after = before.clone();
    after.tasks[0].remove(1);
    after.tasks[1].remove(0);
    view.carry(&before, &after);
    assert_eq!(chosen_id(&view, &after), Some(103));
    assert_eq!(view.index(&after), 1);
    view.turn(&after, false);
    assert_eq!(chosen_id(&view, &after), Some(202));
    view.turn(&after, true);
    // The chosen task went: the row that took its place is chosen.
    let mut gone = after.clone();
    gone.tasks[0].remove(1);
    view.carry(&after, &gone);
    assert_eq!(chosen_id(&view, &gone), Some(104));
    // A project too.
    view.turn(&gone, true);
    view.down(&gone);
    let mut fewer = gone.clone();
    fewer.projects.remove(0);
    view.carry(&gone, &fewer);
    assert_eq!(chosen_id(&view, &fewer), Some(2));
}
