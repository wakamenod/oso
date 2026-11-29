//! The tests of the task list's keys that read a date (ADR 0191, E5): `s` opens the calendar on
//! the task's day, a project's `m` asks, a task's `m` still changes it at once.
//!
//! Must not depend on: processes or the thread; the lists are written by hand.

use oso_core::buffer::Buffer;
use oso_core::date::Date;
use oso_core::editor::{Editor, TaskListAct};
use oso_core::frame::FrameSize;

use super::super::Kind;
use super::super::asking::Ask;
use super::super::changes::{Change, Read};
use super::super::fetch::Act;
use super::super::list::Lists;
use super::super::list::tests::lists;
use super::{Step, TaskList, Took};

/// 2026-11-29 12:00:00 UTC.
const NOW: i64 = 1_795_953_600;
const TODAY: &str = "2026-11-29";

fn editor() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", "abc\n"));
    editor.set_frame_size(FrameSize {
        rows: 50,
        columns: 200,
    });
    editor
}

fn shown(editor: &mut Editor, lists: Lists) -> TaskList {
    let mut list = TaskList::opening();
    assert_eq!(list.took(editor, Ok(lists), None, NOW), Took::Shown);
    list
}

/// One Inbox task, 101, scheduled on 2026-12-04, and one project, 1.
fn dated() -> Lists {
    let mut lists = lists([1, 0, 0, 0, 0, 0], 1);
    lists.tasks[0][0].scheduled_on = "2026-12-04".into();
    lists
}

#[test]
fn s_opens_the_calendar_on_the_task_s_day() {
    let mut editor = editor();
    let mut list = shown(&mut editor, dated());
    assert!(list.asks(TaskListAct::Schedule));
    let step = list.ask(TaskListAct::Schedule, TODAY);
    assert_eq!(
        step,
        Step::Ask(Ask::Date {
            label: "Date: ",
            default: Date::new(2026, 12, 4),
        })
    );
}

#[test]
fn m_asks_on_a_project_and_changes_a_task_at_once() {
    let mut editor = editor();
    let mut list = shown(&mut editor, dated());
    // On the Inbox, `m` moves the task with no question, as before.
    assert!(!list.asks(TaskListAct::Someday));
    let task = Act::Someday {
        id: super::super::api::Id::of(101).unwrap(),
        version: 1,
        title: "task 101".into(),
    };
    assert_eq!(
        list.key(TaskListAct::Someday),
        Step::Send(Kind::Lists(Some(task)))
    );
    list.took(&mut editor, Ok(dated()), None, NOW);
    // On the projects, it asks whether to set a review date.
    assert_eq!(list.key(TaskListAct::PreviousList), Step::Draw);
    assert!(list.asks(TaskListAct::Someday));
    assert_eq!(
        list.ask(TaskListAct::Someday, TODAY),
        Step::Ask(Ask::YesNo("Set a review date?".into()))
    );
}

#[test]
fn a_date_answered_goes_on_to_the_repeat_and_the_change() {
    let mut editor = editor();
    let mut list = shown(&mut editor, dated());
    assert!(matches!(
        list.ask(TaskListAct::Schedule, TODAY),
        Step::Ask(Ask::Date { .. })
    ));
    let today = Date::new(2026, 11, 29).unwrap();
    let asked = editor.open_date_prompt("Date: ", today, today).unwrap();
    assert_eq!(list.opened_prompt(Some(asked)), Step::Nothing);
    editor.quit();
    let Some(Step::Ask(Ask::Pick { label, items, .. })) = list.answer(&editor, Some("2026-12-11"))
    else {
        panic!("the repeat's pick");
    };
    assert_eq!(label, "Repeat: ");
    assert_eq!(items[0], "Does not repeat");
    let asked = editor
        .open_prompt(
            "Repeat: ",
            oso_core::minibuffer::Kind::Text { history: None },
        )
        .unwrap();
    list.opened_prompt(Some(asked));
    editor.quit();
    let change = Change::Schedule {
        task: Read {
            id: super::super::api::Id::of(101).unwrap(),
            version: 1,
            title: "task 101".into(),
        },
        on: "2026-12-11".into(),
        rule: String::new(),
        ends: String::new(),
    };
    assert_eq!(
        list.answer(&editor, Some("Does not repeat")),
        Some(Step::Send(Kind::Lists(Some(Act::Asked(change)))))
    );
}
