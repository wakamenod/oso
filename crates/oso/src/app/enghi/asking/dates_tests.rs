//! The tests of the task list's questions that read a date (ADR 0191, E5): `s` on a task, its
//! repeat and its end, and a project's `m` with its review date.
//!
//! Must not depend on: the editor or processes; the rows are written by hand.

use oso_core::date::Date;
use oso_core::editor::TaskListAct;

use super::super::super::api::{Id, Project, Task};
use super::super::super::changes::{Change, Read};
use super::super::super::list::Chosen;
use super::super::super::list::tests::{project, task};
use super::super::{Ask, Asking, Next, asks};
use super::{NO_REPEAT, presets};

const TODAY: &str = "2026-11-29";

fn id(n: u64) -> Id {
    Id::of(n).unwrap()
}

fn day(year: i64, month: u8, day: u8) -> Date {
    Date::new(year, month, day).unwrap()
}

fn read(n: u64, version: u64, title: &str) -> Read {
    Read {
        id: id(n),
        version,
        title: title.into(),
    }
}

/// Task 4, "Call", at version 6.
fn call() -> Task {
    Task {
        title: "Call".into(),
        version: 6,
        state: "next".into(),
        ..task(4)
    }
}

/// Project 8, "House", at version 2.
fn house() -> Project {
    Project {
        title: "House".into(),
        version: 2,
        ..project(8)
    }
}

fn start(act: TaskListAct, chosen: Chosen<'_>) -> (Option<Asking>, Next) {
    Asking::start(act, chosen, &[], TODAY)
}

fn date_prompt(next: &Next) -> (&'static str, Option<Date>) {
    match next {
        Next::Ask(Ask::Date { label, default }) => (label, *default),
        other => panic!("not a date prompt: {other:?}"),
    }
}

/// A pick's items, each with its note.
fn picked(next: &Next) -> Vec<(&str, &str)> {
    let Next::Ask(Ask::Pick {
        label,
        items,
        notes,
        takes_input,
        ..
    }) = next
    else {
        panic!("not a pick: {next:?}");
    };
    assert_eq!(*label, "Repeat: ");
    assert!(takes_input, "any rule may be typed, as enghi.el's");
    assert_eq!(items.len(), notes.len());
    (items.iter().map(String::as_str))
        .zip(notes.iter().map(String::as_str))
        .collect()
}

#[test]
fn s_asks_and_a_project_s_m_asks_through_the_chain() {
    let (task, project) = (call(), house());
    assert!(asks(TaskListAct::Schedule, Chosen::Task(&task)));
    // A task's `m` changes it at once, as before; a project's asks.
    assert!(!asks(TaskListAct::Someday, Chosen::Task(&task)));
    assert!(asks(TaskListAct::Someday, Chosen::Project(&project)));
}

#[test]
fn the_presets_fit_the_day_as_enghi_el_s_do() {
    // 2026-12-04 is a Friday.
    let presets = presets(day(2026, 12, 4));
    let expected = [
        ("+1d", "every day"),
        ("+1w", "every week"),
        ("weekly:fri", "every Fri"),
        ("+1m", "every month"),
        ("monthly:4", "on day 4 of every month"),
        ("+1y", "every year"),
        ("yearly:12-04", "on this date every year"),
    ];
    let got: Vec<(&str, &str)> = (presets.iter())
        .map(|(rule, note)| (rule.as_str(), note.as_str()))
        .collect();
    assert_eq!(got, expected);
    let sunday = super::presets(day(2026, 11, 29));
    assert_eq!(sunday[2].0, "weekly:sun");
    assert_eq!(sunday[2].1, "every Sun");
}

#[test]
fn s_asks_the_date_on_the_task_s_own_then_today_then_the_repeat() {
    let task = Task {
        scheduled_on: "2026-12-04".into(),
        ..call()
    };
    let (asking, next) = start(TaskListAct::Schedule, Chosen::Task(&task));
    assert_eq!(date_prompt(&next), ("Date: ", Some(day(2026, 12, 4))));
    let mut asking = asking.unwrap();
    let next = asking.answered("2026-12-11");
    assert_eq!(
        picked(&next),
        [
            (NO_REPEAT, ""),
            ("+1d", "every day"),
            ("+1w", "every week"),
            ("weekly:fri", "every Fri"),
            ("+1m", "every month"),
            ("monthly:11", "on day 11 of every month"),
            ("+1y", "every year"),
            ("yearly:12-11", "on this date every year"),
        ]
    );
    // No repeat needs no end, and clears what it had.
    let expected = Change::Schedule {
        task: read(4, 6, "Call"),
        on: "2026-12-11".into(),
        rule: String::new(),
        ends: String::new(),
    };
    assert_eq!(asking.answered(NO_REPEAT), Next::Run(expected));
    // A task with no date, or one enghi gave that is none, is asked on today: the prompt's own.
    for scheduled_on in [
        "",
        "soon",
        "2026-02-30",
        "2026-12-4",
        "0000-01-01",
        "+002-01-01",
    ] {
        let task = Task {
            scheduled_on: scheduled_on.into(),
            ..call()
        };
        let (_, next) = start(TaskListAct::Schedule, Chosen::Task(&task));
        assert_eq!(date_prompt(&next), ("Date: ", None), "{scheduled_on}");
    }
}

#[test]
fn the_task_s_own_rule_comes_first_and_is_the_default() {
    // A rule of the presets keeps its note; another says it is the current one.
    for (rule, note) in [("+1w", "every week"), ("weekly:mon,thu", "current rule")] {
        let task = Task {
            recurrence: rule.into(),
            ..call()
        };
        let (asking, _) = start(TaskListAct::Schedule, Chosen::Task(&task));
        let next = asking.unwrap().answered("2026-12-04");
        let items = picked(&next);
        assert_eq!(items[0], (rule, note));
        assert_eq!(items[1], (NO_REPEAT, ""));
        assert_eq!(items.iter().filter(|(item, _)| *item == rule).count(), 1);
        assert_eq!(items.len(), if note == "current rule" { 9 } else { 8 });
    }
}

#[test]
fn a_rule_asks_whether_it_stops_then_the_last_date() {
    let task = Task {
        recurrence: "+1w".into(),
        recurrence_ends_on: "2027-03-01".into(),
        ..call()
    };
    let (asking, _) = start(TaskListAct::Schedule, Chosen::Task(&task));
    let mut asking = asking.unwrap();
    let _ = asking.answered("2026-12-04");
    let next = asking.answered("  weekly:fri ");
    assert_eq!(
        next,
        Next::Ask(Ask::YesNo("Stop repeating on a date?".into()))
    );
    let next = asking.confirmed();
    assert_eq!(date_prompt(&next), ("Last date: ", Some(day(2027, 3, 1))));
    let expected = Change::Schedule {
        task: read(4, 6, "Call"),
        on: "2026-12-04".into(),
        rule: "weekly:fri".into(),
        ends: "2027-03-26".into(),
    };
    assert_eq!(asking.answered("2027-03-26"), Next::Run(expected));
}

#[test]
fn no_to_stopping_repeats_with_no_end_and_clears_the_one_it_had() {
    let task = Task {
        recurrence: "+1w".into(),
        recurrence_ends_on: "2027-03-01".into(),
        ..call()
    };
    let (asking, _) = start(TaskListAct::Schedule, Chosen::Task(&task));
    let mut asking = asking.unwrap();
    let _ = asking.answered("2026-12-04");
    let _ = asking.answered("+1w");
    let expected = Change::Schedule {
        task: read(4, 6, "Call"),
        on: "2026-12-04".into(),
        rule: "+1w".into(),
        ends: String::new(),
    };
    assert_eq!(asking.declined(), Next::Run(expected));
}

#[test]
fn an_answer_that_is_no_date_stops_and_nothing_is_sent() {
    let (asking, _) = start(TaskListAct::Schedule, Chosen::Task(&call()));
    let mut asking = asking.unwrap();
    // The prompt gives only `YYYY-MM-DD`; anything else is not trusted as one.
    for answer in ["tomorrow", "2026-2-30", "2026-02-30", "+1d", ""] {
        let mut asking = asking.clone();
        let next = asking.answered(answer);
        assert_eq!(next, Next::Say("Not a date".into()), "{answer:?}");
    }
    // A `n` with no question open, or a `y`, ends it.
    assert_eq!(asking.declined(), Next::Say("Cancelled".into()));
    let _ = asking.answered("2026-12-04");
    assert_eq!(asking.confirmed(), Next::Say("Cancelled".into()));
}

#[test]
fn a_task_read_with_no_version_is_not_scheduled() {
    let task = Task {
        version: 0,
        ..call()
    };
    let (asking, next) = start(TaskListAct::Schedule, Chosen::Task(&task));
    assert!(asking.is_none());
    assert!(matches!(next, Next::Say(said) if said.contains("no version")));
}

#[test]
fn s_on_a_project_does_nothing() {
    let (asking, next) = start(TaskListAct::Schedule, Chosen::Project(&house()));
    assert!(asking.is_none());
    assert_eq!(
        next,
        Next::Say("That key acts on tasks, not projects".into())
    );
}

#[test]
fn a_project_s_m_asks_for_a_review_date_on_the_one_it_had() {
    let project = Project {
        review_on: "2027-01-04".into(),
        ..house()
    };
    let (asking, next) = start(TaskListAct::Someday, Chosen::Project(&project));
    assert_eq!(next, Next::Ask(Ask::YesNo("Set a review date?".into())));
    let mut asking = asking.unwrap();
    let next = asking.confirmed();
    assert_eq!(date_prompt(&next), ("Review on: ", Some(day(2027, 1, 4))));
    let expected = Change::ProjectSomeday {
        project: read(8, 2, "House"),
        review: Some("2027-02-01".into()),
    };
    assert_eq!(asking.answered("2027-02-01"), Next::Run(expected));
    // `n` moves it with no date asked.
    let (asking, _) = start(TaskListAct::Someday, Chosen::Project(&house()));
    let expected = Change::ProjectSomeday {
        project: read(8, 2, "House"),
        review: None,
    };
    assert_eq!(asking.unwrap().declined(), Next::Run(expected));
    // With none, the prompt opens on today.
    let (asking, _) = start(TaskListAct::Someday, Chosen::Project(&house()));
    let next = asking.unwrap().confirmed();
    assert_eq!(date_prompt(&next), ("Review on: ", None));
    // A project read with no version is left alone.
    let project = Project {
        version: 0,
        ..house()
    };
    let (asking, next) = start(TaskListAct::Someday, Chosen::Project(&project));
    assert!(asking.is_none());
    assert!(matches!(next, Next::Say(said) if said.contains("no version")));
}

#[test]
fn a_rule_enghi_gave_that_was_cut_or_written_out_is_not_offered() {
    for rule in ["+1w\\u{9}", "weekly:mon,tue…", "+1 w"] {
        let task = Task {
            recurrence: rule.into(),
            ..call()
        };
        let (asking, _) = start(TaskListAct::Schedule, Chosen::Task(&task));
        let next = asking.unwrap().answered("2026-12-04");
        let items = picked(&next);
        assert_eq!(items[0], (NO_REPEAT, ""), "{rule}");
        assert!(items.iter().all(|(item, _)| *item != rule), "{rule}");
    }
}

#[test]
fn n_to_the_other_questions_ends_the_action() {
    // `x`'s question.
    let (asking, next) = start(TaskListAct::Drop, Chosen::Task(&call()));
    assert!(matches!(next, Next::Ask(Ask::YesNo(_))));
    assert_eq!(asking.unwrap().declined(), Next::Say("Cancelled".into()));
    // Whether to make a project named on the way.
    let projects = [project(9)];
    let (asking, _) = Asking::start(TaskListAct::Later, Chosen::Task(&call()), &projects, TODAY);
    let mut asking = asking.unwrap();
    let next = asking.answered("Garden");
    assert_eq!(
        next,
        Next::Ask(Ask::YesNo("Create project \"Garden\"?".into()))
    );
    assert_eq!(asking.declined(), Next::Say("Cancelled".into()));
}
