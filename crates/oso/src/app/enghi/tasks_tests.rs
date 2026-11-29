//! The tests of the task list in the editor: what each key asks, the float it shows in, and what
//! comes back after a change or a reload (ADR 0191, E3; ADR 0193).
//!
//! Must not depend on: processes or the thread; the lists are written by hand, and what a key
//! sends is looked at, not sent.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::{Editor, TaskListAct};
use oso_core::frame::FrameSize;
use oso_core::minibuffer::Kind as PromptKind;
use oso_core::syntax::Highlight;

use super::super::Kind;
use super::super::api::Id;
use super::super::fetch::Act;
use super::super::list::Lists;
use super::super::list::tests::lists;
use super::super::route::Route;
use super::{BUFFER, Step, TaskList, Took};

/// 2026-11-29 12:00:00 UTC.
const NOW: i64 = 1_795_953_600;

fn id(n: u64) -> Id {
    Id::of(n).unwrap()
}

fn editor() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", "abc\n"));
    editor.set_frame_size(FrameSize {
        rows: 50,
        columns: 200,
    });
    editor
}

/// A list shown in `editor` with `lists`.
fn shown(editor: &mut Editor, lists: Lists) -> TaskList {
    let mut list = TaskList::opening();
    assert_eq!(list.took(editor, Ok(lists), None, NOW), Took::Shown);
    list
}

fn float_text(editor: &Editor) -> String {
    let id = editor.buffer_float().expect("the float");
    editor.buffer(id).unwrap().text().to_string()
}

#[test]
fn the_first_lists_open_the_float_at_the_completion_float_s_place() {
    let mut editor = editor();
    let tiled = editor.window().id();
    let list = shown(&mut editor, lists([2, 1, 0, 0, 0, 0], 1));
    let id = editor.buffer_float().unwrap();
    let buffer = editor.buffer(id).unwrap();
    assert_eq!(buffer.name(), BUFFER);
    assert_eq!(buffer.mode(), Mode::Enghi);
    assert!(buffer.is_internal());
    // The float is selected, its window beneath the tiled one it came from.
    assert_eq!(editor.window().buffer(), id);
    assert_eq!(editor.tiled().0.id(), tiled);
    let regions = editor.buffer_float_layout().unwrap();
    assert!(regions.inner.rows <= 29, "{regions:?}");
    // It shows the Inbox, its first row chosen, lit, with the cursor at its start.
    let text = float_text(&editor);
    assert!(text.contains("Inbox 2 · Next 1"), "{text}");
    let at = text.find("›   task 101").unwrap();
    assert_eq!(editor.window().selections.primary().cursor, at);
    let highlights = buffer.highlights().expect("its looks");
    assert_eq!(highlights.at(at), Some(Highlight::EnghiCurrent));
    assert!(list.opened());
}

#[test]
fn lists_that_fail_to_come_open_nothing() {
    let mut editor = editor();
    let mut list = TaskList::opening();
    let took = list.took(&mut editor, Err("enghi is not running".into()), None, NOW);
    assert_eq!(took, Took::Failed("enghi is not running".into()));
    assert_eq!(editor.buffer_float(), None);
    assert!(!list.opened());
}

#[test]
fn j_k_and_tab_move_and_draw_again() {
    let mut editor = editor();
    let mut list = shown(&mut editor, lists([3, 2, 0, 0, 0, 0], 0));
    assert_eq!(list.key(TaskListAct::Down), Step::Draw);
    list.draw(&mut editor, NOW);
    let text = float_text(&editor);
    assert!(text.contains("›   task 102"), "{text}");
    assert_eq!(
        editor.window().selections.primary().cursor,
        text.find("›   task 102").unwrap()
    );
    assert_eq!(list.key(TaskListAct::NextList), Step::Draw);
    list.draw(&mut editor, NOW);
    assert!(float_text(&editor).contains("›   task 201"));
    assert_eq!(list.key(TaskListAct::PreviousList), Step::Draw);
    assert_eq!(list.key(TaskListAct::Up), Step::Draw);
    list.draw(&mut editor, NOW);
    assert!(float_text(&editor).contains("›   task 101"));
}

#[test]
fn each_change_asks_the_thread_with_the_version_read() {
    let mut editor = editor();
    let mut lists = lists([2, 0, 0, 0, 0, 0], 2);
    lists.tasks[0][0].version = 7;
    lists.projects[0].version = 3;
    let mut list = shown(&mut editor, lists);
    assert_eq!(
        list.key(TaskListAct::Someday),
        Step::Send(Kind::Lists(Some(Act::Someday {
            id: id(101),
            version: 7,
            title: "task 101".into(),
        })))
    );
    // Another change waits for that one: the list is not what enghi holds until it comes back.
    assert_eq!(list.key(TaskListAct::Done), Step::Draw);
    assert_eq!(
        list.view_last(),
        Some("Wait: the last change is still under way")
    );
    assert_eq!(list.key(TaskListAct::Reload), Step::Nothing);
    // Moving does not wait.
    assert_eq!(list.key(TaskListAct::Down), Step::Draw);
    let again = super::super::list::tests::lists([2, 0, 0, 0, 0, 0], 2);
    let took = list.took(
        &mut editor,
        Ok(again),
        Some("→ Someday: task 101".into()),
        NOW,
    );
    assert!(matches!(took, Took::Kept(_)), "{took:?}");
    assert!(float_text(&editor).starts_with("→ Someday: task 101\n"));
    assert_eq!(
        list.key(TaskListAct::Done),
        Step::Send(Kind::Lists(Some(Act::Done {
            id: id(102),
            title: "task 102".into(),
        })))
    );
}

#[test]
fn a_project_s_keys_are_d_o_and_ret() {
    let mut editor = editor();
    let mut lists = lists([0, 0, 0, 0, 0, 0], 2);
    lists.projects[0].version = 4;
    lists.projects[0].url = "https://example.com/p".into();
    let mut list = shown(&mut editor, lists);
    for _ in 0..2 {
        list.key(TaskListAct::PreviousList);
    }
    assert!(float_text(&editor).contains("Projects 2"));
    list.draw(&mut editor, NOW);
    assert!(float_text(&editor).contains("›   project 1"));
    assert_eq!(list.key(TaskListAct::Skip), Step::Draw);
    assert_eq!(
        list.view_last(),
        Some("That key acts on tasks, not projects")
    );
    // A project's `m` asks, through `ask` (E5).
    assert!(list.asks(TaskListAct::Someday));
    assert_eq!(
        list.key(TaskListAct::OpenUrl),
        Step::Send(Kind::ListUrl("https://example.com/p".into()))
    );
    assert_eq!(
        list.key(TaskListAct::OpenPage),
        Step::Send(Kind::ListOpen(Route::Project(id(1))))
    );
    assert_eq!(
        list.key(TaskListAct::Done),
        Step::Send(Kind::Lists(Some(Act::ProjectDone {
            id: id(1),
            version: 4,
            title: "project 1".into(),
        })))
    );
}

#[test]
fn skip_is_for_a_task_that_repeats_and_o_for_one_with_an_address() {
    let mut editor = editor();
    let mut lists = lists([2, 0, 0, 0, 0, 0], 0);
    lists.tasks[0][1].recurrence = "FREQ=DAILY".into();
    lists.tasks[0][1].url = "http://example.com/a".into();
    let mut list = shown(&mut editor, lists);
    assert_eq!(list.key(TaskListAct::Skip), Step::Draw);
    assert_eq!(list.view_last(), Some("Not a recurring task"));
    assert_eq!(list.key(TaskListAct::OpenUrl), Step::Draw);
    assert_eq!(list.view_last(), Some("No URL on this task"));
    assert_eq!(
        list.key(TaskListAct::OpenPage),
        Step::Send(Kind::ListOpen(Route::Task(id(101))))
    );
    list.key(TaskListAct::Down);
    assert_eq!(
        list.key(TaskListAct::Skip),
        Step::Send(Kind::Lists(Some(Act::Skip {
            id: id(102),
            title: "task 102".into(),
        })))
    );
    // Its address goes to the opener, which opens only an `https` one.
    let mut list = shown(&mut editor, {
        let mut lists = super::super::list::tests::lists([1, 0, 0, 0, 0, 0], 0);
        lists.tasks[0][0].url = "http://example.com/a".into();
        lists
    });
    assert_eq!(
        list.key(TaskListAct::OpenUrl),
        Step::Send(Kind::ListUrl("http://example.com/a".into()))
    );
}

#[test]
fn an_empty_list_or_none_yet_takes_no_action() {
    let mut list = TaskList::opening();
    for key in [TaskListAct::Down, TaskListAct::Done, TaskListAct::OpenPage] {
        assert_eq!(list.key(key), Step::Nothing, "{key:?}");
    }
    let mut editor = editor();
    let mut list = shown(&mut editor, lists([0, 0, 0, 0, 0, 0], 0));
    for key in [
        TaskListAct::Done,
        TaskListAct::OpenUrl,
        TaskListAct::OpenPage,
    ] {
        assert_eq!(list.key(key), Step::Nothing, "{key:?}");
    }
    assert_eq!(list.key(TaskListAct::Reload), Step::Send(Kind::Lists(None)));
}

#[test]
fn a_reload_keeps_the_row_and_a_failed_one_says_why() {
    let mut editor = editor();
    let mut list = shown(&mut editor, lists([5, 0, 0, 0, 0, 0], 0));
    list.key(TaskListAct::Down);
    list.key(TaskListAct::Down);
    assert_eq!(list.key(TaskListAct::Reload), Step::Send(Kind::Lists(None)));
    let mut fewer = lists([5, 0, 0, 0, 0, 0], 0);
    fewer.tasks[0].remove(2);
    let took = list.took(&mut editor, Ok(fewer), None, NOW);
    assert!(matches!(took, Took::Kept(_)), "{took:?}");
    assert!(float_text(&editor).contains("›   task 104"));
    // A reload that fails keeps the rows shown and says why.
    list.key(TaskListAct::Reload);
    let took = list.took(
        &mut editor,
        Err("enghi is not running".into()),
        Some("Done: task 104".into()),
        NOW,
    );
    assert_eq!(took, Took::Shown);
    let text = float_text(&editor);
    assert!(
        text.starts_with("Done: task 104  enghi is not running\n"),
        "{text}"
    );
    assert!(text.contains("›   task 104"));
}

#[test]
fn it_hides_behind_a_prompt_and_comes_back_reloaded_with_its_row() {
    let mut editor = editor();
    let mut list = shown(&mut editor, lists([3, 0, 0, 0, 0, 0], 0));
    list.key(TaskListAct::Down);
    list.draw(&mut editor, NOW);
    list.key(TaskListAct::Reload);
    editor
        .open_prompt("M-x ", PromptKind::Text { history: None })
        .unwrap();
    assert!(editor.buffer_float_layout().is_none());
    let took = list.took(&mut editor, Ok(lists([3, 0, 0, 0, 0, 0], 0)), None, NOW);
    assert!(matches!(took, Took::Kept(_)), "{took:?}");
    assert!(list.settle(&mut editor, NOW));
    editor.quit();
    assert!(list.settle(&mut editor, NOW));
    let id = editor.buffer_float().unwrap();
    assert_eq!(editor.window().buffer(), id);
    let text = float_text(&editor);
    assert_eq!(
        editor.window().selections.primary().cursor,
        text.find("›   task 102").unwrap()
    );
}

#[test]
fn settling_with_nothing_changed_writes_nothing() {
    let mut editor = editor();
    let mut list = shown(&mut editor, lists([40, 0, 0, 0, 0, 0], 0));
    list.take_drew();
    let id = editor.buffer_float().unwrap();
    let revision = editor.buffer(id).unwrap().revision();
    for _ in 0..100 {
        assert!(list.settle(&mut editor, NOW));
    }
    assert_eq!(editor.buffer(id).unwrap().revision(), revision);
    assert!(!list.take_drew());
    // Nor does a key that moves nothing, at the last row.
    for _ in 0..50 {
        list.key(TaskListAct::Down);
    }
    list.draw(&mut editor, NOW);
    let revision = editor.buffer(id).unwrap().revision();
    list.key(TaskListAct::Down);
    list.draw(&mut editor, NOW);
    assert_eq!(editor.buffer(id).unwrap().revision(), revision);
}

#[test]
fn once_its_float_closes_the_list_and_its_buffer_go() {
    let mut editor = editor();
    let mut list = shown(&mut editor, lists([3, 0, 0, 0, 0, 0], 0));
    let id = editor.buffer_float().unwrap();
    assert!(list.settle(&mut editor, NOW));
    editor.close_buffer_float();
    assert!(!list.settle(&mut editor, NOW));
    assert!(editor.buffer(id).is_none());
    // Lists that come once it is closed open nothing.
    let took = list.took(&mut editor, Ok(lists([1, 0, 0, 0, 0, 0], 0)), None, NOW);
    assert!(matches!(took, Took::Closed(_)), "{took:?}");
    assert_eq!(editor.buffer_float(), None);
}

#[test]
fn a_frame_of_another_size_draws_it_again_to_fit() {
    let mut editor = editor();
    let mut list = shown(&mut editor, lists([3, 0, 0, 0, 0, 0], 0));
    let before = float_text(&editor);
    let columns = editor.buffer_float_layout().unwrap().inner.columns;
    let widest = before
        .lines()
        .map(|line| line.chars().count())
        .max()
        .unwrap();
    assert!(widest <= columns, "{widest} > {columns}");
    // A narrow frame: the float takes at least 40 columns, and the rows fit them.
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 50,
    });
    assert!(list.settle(&mut editor, NOW));
    let columns = editor.buffer_float_layout().unwrap().inner.columns;
    let after = float_text(&editor);
    for line in after.lines() {
        assert!(line.chars().count() <= columns, "{columns}: {line:?}");
    }
}

#[test]
fn a_row_read_with_no_version_is_left_alone() {
    let mut editor = editor();
    let mut lists = lists([1, 0, 0, 0, 0, 0], 1);
    lists.tasks[0][0].version = 0;
    lists.projects[0].version = 0;
    let mut list = shown(&mut editor, lists);
    assert_eq!(list.key(TaskListAct::Someday), Step::Draw);
    assert_eq!(
        list.view_last(),
        Some("enghi gave no version for it, so it is left alone")
    );
    // A completion carries none, so it goes.
    assert!(matches!(list.key(TaskListAct::Done), Step::Send(_)));
    let mut list = shown(&mut editor, {
        let mut lists = super::super::list::tests::lists([0, 0, 0, 0, 0, 0], 1);
        lists.projects[0].version = 0;
        lists
    });
    // It opens on Next, the Inbox being empty: two lists back are the projects.
    list.key(TaskListAct::PreviousList);
    list.key(TaskListAct::PreviousList);
    assert_eq!(list.key(TaskListAct::Done), Step::Draw);
    assert_eq!(
        list.view_last(),
        Some("enghi gave no version for it, so it is left alone")
    );
}

#[test]
fn a_change_waits_while_the_host_holds_the_list() {
    let mut editor = editor();
    let mut list = shown(&mut editor, lists([2, 0, 0, 0, 0, 0], 0));
    // Another job that brings lists is still under way, as after a reopen during a change.
    list.hold();
    assert_eq!(list.key(TaskListAct::Done), Step::Draw);
    assert_eq!(
        list.view_last(),
        Some("Wait: the last change is still under way")
    );
    assert_eq!(list.key(TaskListAct::Reload), Step::Nothing);
    assert_eq!(list.key(TaskListAct::Down), Step::Draw);
}

#[test]
fn its_buffer_is_withheld_from_agents() {
    let mut editor = editor();
    let _list = shown(&mut editor, lists([1, 0, 0, 0, 0, 0], 0));
    let id = editor.buffer_float().unwrap();
    assert!(editor.buffer(id).unwrap().withheld_from_agents());
}

/// Opens a prompt in `editor` as the host would for the list's [`Step::Ask`].
fn prompt(editor: &mut Editor) -> oso_core::minibuffer::PromptId {
    editor
        .open_prompt("Waiting for: ", PromptKind::Text { history: None })
        .unwrap()
}

#[test]
fn an_action_that_asks_takes_its_answer_once_its_prompt_closed() {
    use super::super::asking::Ask;
    use super::super::changes::{Change, Read};
    let mut editor = editor();
    let mut list = shown(&mut editor, lists([1, 0, 0, 0, 0, 0], 0));
    let Step::Ask(Ask::Text { label, .. }) = list.ask(TaskListAct::Waiting, "2026-11-29") else {
        panic!("a prompt");
    };
    assert_eq!(label, "Waiting for: ");
    let asked = prompt(&mut editor);
    assert_eq!(list.opened_prompt(Some(asked)), Step::Nothing);
    // Another key waits while it asks.
    assert_eq!(list.ask(TaskListAct::Rename, "2026-11-29"), Step::Draw);
    assert_eq!(
        list.view_last(),
        Some("Wait: the last action is still asking")
    );
    // An answer while its prompt is open is to another prompt.
    assert_eq!(list.answer(&editor, Some("Ann")), None);
    editor.quit();
    // The answer the closed prompt gave makes the change, at the version read.
    let change = Change::Waiting {
        task: Read {
            id: id(101),
            version: 1,
            title: "task 101".into(),
        },
        who: "Ann".into(),
    };
    assert_eq!(
        list.answer(&editor, Some("Ann")),
        Some(Step::Send(Kind::Lists(Some(Act::Asked(change)))))
    );
    // Nothing waits for an answer then.
    assert_eq!(list.answer(&editor, Some("Bob")), None);
    assert_eq!(
        list.ask(TaskListAct::Rename, "2026-11-29"),
        Step::Draw,
        "a change under way"
    );
}

#[test]
fn a_prompt_closed_with_no_answer_cancels_the_action() {
    let mut editor = editor();
    let mut list = shown(&mut editor, lists([1, 0, 0, 0, 0, 0], 0));
    assert!(matches!(
        list.ask(TaskListAct::Rename, "2026-11-29"),
        Step::Ask(_)
    ));
    let asked = prompt(&mut editor);
    list.opened_prompt(Some(asked));
    assert!(!list.cancel_unanswered(&editor), "still open");
    editor.quit();
    assert!(list.cancel_unanswered(&editor));
    assert_eq!(list.view_last(), Some("Cancelled"));
    // A later answer is to nothing, and a new action may start.
    assert_eq!(list.answer(&editor, Some("x")), None);
    assert!(matches!(
        list.ask(TaskListAct::Rename, "2026-11-29"),
        Step::Ask(_)
    ));
}

#[test]
fn an_action_needing_contexts_asks_the_thread_first() {
    use super::super::asking::{Ask, Contexts};
    let mut editor = editor();
    let mut list = shown(&mut editor, lists([1, 0, 0, 0, 0, 0], 2));
    assert_eq!(
        list.ask(TaskListAct::ToNext, "2026-11-29"),
        Step::Send(Kind::ListContexts)
    );
    let Step::Ask(Ask::Pick { items, .. }) =
        list.contexts_came(&editor, true, Ok(Contexts::default()))
    else {
        panic!("the project's prompt");
    };
    assert_eq!(items, ["(none)", "project 1", "project 2"]);
    // A prompt that cannot open stops it.
    assert_eq!(list.opened_prompt(None), Step::Draw);
    assert_eq!(
        list.view_last(),
        Some("Cannot ask now: a prompt is open, or too many")
    );
    // Contexts that come for no action are dropped.
    assert_eq!(
        list.contexts_came(&editor, true, Ok(Contexts::default())),
        Step::Nothing
    );
    // The contexts that came are kept for the list: the next action asks at once.
    assert!(matches!(
        list.ask(TaskListAct::ToNext, "2026-11-29"),
        Step::Ask(_)
    ));
}

#[test]
fn while_an_action_asks_enghi_no_other_key_acts_on_the_row() {
    use super::super::asking::Contexts;
    let mut editor = editor();
    let mut list = shown(&mut editor, lists([1, 0, 0, 0, 0, 0], 1));
    assert_eq!(
        list.key_asking(TaskListAct::ToNext),
        Step::Send(Kind::ListContexts)
    );
    for act in [
        TaskListAct::Done,
        TaskListAct::Someday,
        TaskListAct::OpenPage,
        TaskListAct::Reload,
    ] {
        assert_eq!(list.key(act), Step::Draw, "{act:?}");
        assert_eq!(
            list.view_last(),
            Some("Wait: the last action is still asking")
        );
    }
    // Moving does not wait.
    assert_eq!(list.key(TaskListAct::Down), Step::Draw);
    // Once the person left the list, the contexts open no prompt over what they do now.
    prompt(&mut editor);
    assert_eq!(
        list.contexts_came(&editor, true, Ok(Contexts::default())),
        Step::Draw
    );
    assert_eq!(
        list.view_last(),
        Some("Cancelled: the list was left while it asked enghi")
    );
    editor.quit();
    // Nor while another thing takes the keys: a menu, keys in progress, a search in the float.
    for searching in [false, true] {
        assert_eq!(
            list.key_asking(TaskListAct::ToNext),
            Step::Send(Kind::ListContexts)
        );
        if searching {
            assert!(editor.isearch_begin(false, false));
        }
        // The host says the keys are free only when no menu or key in progress takes them.
        assert_eq!(
            list.contexts_came(&editor, searching, Ok(Contexts::default())),
            Step::Draw,
            "{searching}"
        );
        assert_eq!(
            list.view_last(),
            Some("Cancelled: the list was left while it asked enghi")
        );
        editor.quit();
    }
    // `g` asks for everything again, the contexts too.
    assert!(matches!(list.key(TaskListAct::Reload), Step::Send(_)));
    list.took(&mut editor, Ok(lists([1, 0, 0, 0, 0, 0], 1)), None, NOW);
    assert_eq!(
        list.key_asking(TaskListAct::ToNext),
        Step::Send(Kind::ListContexts)
    );
}

impl TaskList {
    /// `act`, an action that asks, on 2026-11-29.
    fn key_asking(&mut self, act: TaskListAct) -> Step {
        self.ask(act, "2026-11-29")
    }
}
