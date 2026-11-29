//! The tests of the task list's questions: what each action asks, in order, what each answer
//! comes to, and the change once every answer is in (ADR 0191, E4).
//!
//! Must not depend on: the editor or processes; the rows are written by hand.

use oso_core::editor::TaskListAct;

use super::super::api::{Context, Id, Project, Task};
use super::super::changes::{self, Change, Read, Target};
use super::super::list::Chosen;
use super::super::list::tests::{project, task};
use super::{Ask, Asking, Contexts, NONE, Next, asks};

const TODAY: &str = "2026-11-29";

fn id(n: u64) -> Id {
    Id::of(n).unwrap()
}

fn read(n: u64, version: u64, title: &str) -> Read {
    Read {
        id: id(n),
        version,
        title: title.into(),
    }
}

/// Task 4, "Call", at version 6, in project 8 of the active ones, 8 and 9.
fn call() -> Task {
    Task {
        title: "Call".into(),
        version: 6,
        project: Some(id(8)),
        project_title: "project 8".into(),
        state: "inbox".into(),
        ..task(4)
    }
}

fn projects() -> Vec<Project> {
    vec![project(8), project(9)]
}

fn contexts(on: bool) -> Contexts {
    let context = |n: u64, name: &str| Context {
        id: id(n),
        name: name.into(),
    };
    Contexts {
        on,
        list: vec![context(1, "@home"), context(2, "@pc")],
    }
}

/// Starts `act` on `chosen`; what it asks first.
fn start(act: TaskListAct, chosen: Chosen<'_>) -> (Option<Asking>, Next) {
    Asking::start(act, chosen, &projects(), TODAY)
}

fn label(next: &Next) -> &'static str {
    match next {
        Next::Ask(Ask::Text { label, .. } | Ask::Pick { label, .. }) => label,
        other => panic!("not a prompt: {other:?}"),
    }
}

fn items(next: &Next) -> Vec<&str> {
    match next {
        Next::Ask(Ask::Pick { items, .. }) => items.iter().map(String::as_str).collect(),
        other => panic!("not a pick: {other:?}"),
    }
}

#[test]
fn only_the_actions_that_ask_ask() {
    let (task, project) = (call(), project(8));
    let on_task = |act| asks(act, Chosen::Task(&task));
    assert!(on_task(TaskListAct::ToNext));
    assert!(on_task(TaskListAct::Start));
    assert!(!on_task(TaskListAct::Someday));
    assert!(!on_task(TaskListAct::Confirmed));
    assert!(!asks(TaskListAct::Done, Chosen::Project(&project)));
}

#[test]
fn next_asks_enghi_s_contexts_then_the_project_the_task_s_first() {
    let task = call();
    let (asking, next) = start(TaskListAct::ToNext, Chosen::Task(&task));
    assert_eq!(next, Next::Contexts);
    let mut asking = asking.unwrap();
    let next = asking.contexts_came(Ok(contexts(true)));
    assert_eq!(label(&next), "Project: ");
    assert_eq!(items(&next), ["project 8", "project 9", NONE]);
    let next = asking.answered("project 9");
    assert_eq!(label(&next), "Context: ");
    assert_eq!(items(&next), [NONE, "@home", "@pc"]);
    let next = asking.answered("@pc");
    let expected = Change::ToNext {
        task: read(4, 6, "Call"),
        project: Target::Existing {
            id: id(9),
            title: "project 9".into(),
        },
        context: changes::Context::Set(id(2)),
        start: false,
    };
    assert_eq!(next, Next::Run(expected));
}

#[test]
fn with_contexts_off_next_asks_only_the_project_and_none_clears_it() {
    let task = Task {
        project: None,
        ..call()
    };
    let (asking, _) = start(TaskListAct::ToNext, Chosen::Task(&task));
    let mut asking = asking.unwrap();
    let next = asking.contexts_came(Ok(contexts(false)));
    assert_eq!(items(&next), [NONE, "project 8", "project 9"]);
    let Next::Run(Change::ToNext {
        project, context, ..
    }) = asking.answered(NONE)
    else {
        panic!("a change");
    };
    assert_eq!(project, Target::None);
    assert_eq!(context, changes::Context::Leave);
}

#[test]
fn contexts_that_do_not_come_stop_the_action() {
    let task = call();
    let (asking, _) = start(TaskListAct::ToNext, Chosen::Task(&task));
    let next = asking
        .unwrap()
        .contexts_came(Err("enghi is not running".into()));
    assert_eq!(next, Next::Say("enghi is not running".into()));
}

#[test]
fn a_project_not_listed_is_asked_about_then_its_outcome() {
    let task = call();
    let (asking, _) = start(TaskListAct::ToNext, Chosen::Task(&task));
    let mut asking = asking.unwrap();
    asking.contexts_came(Ok(contexts(false)));
    let next = asking.answered("  Garden ");
    assert_eq!(
        next,
        Next::Ask(Ask::YesNo("Create project \"Garden\"?".into()))
    );
    let next = asking.confirmed();
    assert_eq!(label(&next), "Outcome (optional): ");
    let Next::Run(Change::ToNext { project, .. }) = asking.answered("Tidy") else {
        panic!("a change");
    };
    assert_eq!(
        project,
        Target::New {
            title: "Garden".into(),
            outcome: "Tidy".into(),
        }
    );
}

#[test]
fn a_task_s_project_that_is_not_active_is_offered_first() {
    let task = Task {
        project: Some(id(30)),
        project_title: "Old".into(),
        ..call()
    };
    let (asking, _) = start(TaskListAct::Later, Chosen::Task(&task));
    let next = asking.unwrap().answered("Old");
    let Next::Run(Change::Later { project, .. }) = next else {
        panic!("a change: {next:?}");
    };
    assert_eq!(
        project,
        Target::Existing {
            id: id(30),
            title: "Old".into()
        }
    );
    let (_, next) = start(TaskListAct::Later, Chosen::Task(&task));
    assert_eq!(label(&next), "Project (required): ");
    assert_eq!(items(&next), ["Old", "project 8", "project 9"]);
}

#[test]
fn later_needs_a_project() {
    let task = Task {
        project: None,
        ..call()
    };
    let (asking, next) = start(TaskListAct::Later, Chosen::Task(&task));
    assert_eq!(items(&next), ["project 8", "project 9"]);
    let next = asking.unwrap().answered("");
    assert_eq!(next, Next::Say("A project is required".into()));
}

#[test]
fn waiting_asks_whom_holding_the_task_s_and_needs_one() {
    let task = Task {
        waiting_for: "Ann".into(),
        ..call()
    };
    let (asking, next) = start(TaskListAct::Waiting, Chosen::Task(&task));
    assert_eq!(
        next,
        Next::Ask(Ask::Text {
            label: "Waiting for: ",
            default: "Ann".into(),
            history: "enghi-waiting-for",
        })
    );
    let mut asking = asking.unwrap();
    assert_eq!(
        asking.clone().answered(" "),
        Next::Say("Say who or what the task is waiting for".into())
    );
    assert_eq!(
        asking.answered("Bob"),
        Next::Run(Change::Waiting {
            task: read(4, 6, "Call"),
            who: "Bob".into(),
        })
    );
}

#[test]
fn rename_takes_a_new_title_of_a_task_or_a_project() {
    let task = call();
    let (asking, next) = start(TaskListAct::Rename, Chosen::Task(&task));
    assert_eq!(label(&next), "Title: ");
    let asking = asking.unwrap();
    assert_eq!(
        asking.clone().answered("Call"),
        Next::Say("Unchanged".into())
    );
    assert_eq!(
        asking.clone().answered(""),
        Next::Say("The title cannot be empty".into())
    );
    assert_eq!(
        asking.clone().answered("Call Ann"),
        Next::Run(Change::Rename {
            task: read(4, 6, "Call"),
            title: "Call Ann".into(),
        })
    );
    let project = project(8);
    let (asking, _) = start(TaskListAct::Rename, Chosen::Project(&project));
    assert_eq!(
        asking.unwrap().answered("Home"),
        Next::Run(Change::ProjectRename {
            project: read(8, 1, "project 8"),
            title: "Home".into(),
        })
    );
}

#[test]
fn drop_asks_first_and_a_cancel_drops_nothing() {
    let task = call();
    let (asking, next) = start(TaskListAct::Drop, Chosen::Task(&task));
    assert_eq!(next, Next::Ask(Ask::YesNo("Drop \"Call\"?".into())));
    assert_eq!(
        asking.unwrap().confirmed(),
        Next::Run(Change::Drop {
            task: read(4, 6, "Call")
        })
    );
    let project = project(8);
    let (asking, next) = start(TaskListAct::Drop, Chosen::Project(&project));
    assert_eq!(
        next,
        Next::Ask(Ask::YesNo("Drop project \"project 8\"?".into()))
    );
    assert_eq!(
        asking.unwrap().confirmed(),
        Next::Run(Change::ProjectDrop {
            project: read(8, 1, "project 8")
        })
    );
}

#[test]
fn file_asks_the_page_s_title_then_its_tags() {
    let task = call();
    let (asking, next) = start(TaskListAct::File, Chosen::Task(&task));
    assert_eq!(label(&next), "Page title: ");
    let mut asking = asking.unwrap();
    let next = asking.answered("Calls");
    assert_eq!(label(&next), "Tags (comma-separated, may be empty): ");
    assert_eq!(
        asking.answered(" phone, ,home,phone "),
        Next::Run(Change::File {
            task: read(4, 6, "Call"),
            title: "Calls".into(),
            tags: vec!["phone".into(), "home".into()],
        })
    );
}

#[test]
fn to_project_asks_its_title_outcome_next_action_then_context() {
    let task = Task {
        context_id: Some(id(2)),
        ..call()
    };
    let (asking, next) = start(TaskListAct::ToProject, Chosen::Task(&task));
    assert_eq!(next, Next::Contexts);
    let mut asking = asking.unwrap();
    let next = asking.contexts_came(Ok(contexts(true)));
    assert_eq!(label(&next), "Project title: ");
    assert_eq!(label(&asking.answered("Garden")), "Outcome (optional): ");
    let next = asking.answered("");
    assert_eq!(label(&next), "Next action: ");
    let next = asking.answered("Buy seeds");
    // The task's context first.
    assert_eq!(items(&next), ["@pc", "@home", NONE]);
    assert_eq!(
        asking.answered("@pc"),
        Next::Run(Change::ToProject {
            task: read(4, 6, "Call"),
            title: "Garden".into(),
            outcome: String::new(),
            action: "Buy seeds".into(),
            context: changes::Context::Set(id(2)),
        })
    );
}

#[test]
fn start_starts_a_next_action_at_once_and_moves_another_first() {
    for (state, scheduled) in [
        ("next", ""),
        ("scheduled", TODAY),
        ("scheduled", "2026-01-01"),
    ] {
        let task = Task {
            state: state.into(),
            scheduled_on: scheduled.into(),
            ..call()
        };
        let (asking, next) = start(TaskListAct::Start, Chosen::Task(&task));
        assert!(asking.is_none());
        assert_eq!(
            next,
            Next::Run(Change::Start {
                task: read(4, 6, "Call")
            })
        );
    }
    let task = Task {
        state: "scheduled".into(),
        scheduled_on: "2026-11-30".into(),
        ..call()
    };
    let (asking, next) = start(TaskListAct::Start, Chosen::Task(&task));
    assert_eq!(next, Next::Contexts);
    let mut asking = asking.unwrap();
    asking.contexts_came(Ok(contexts(false)));
    let Next::Run(Change::ToNext { start, .. }) = asking.answered(NONE) else {
        panic!("a change");
    };
    assert!(start);
}

#[test]
fn add_next_asks_a_project_s_next_action_and_its_context() {
    let project = project(8);
    let (asking, next) = start(TaskListAct::AddNext, Chosen::Project(&project));
    assert_eq!(next, Next::Contexts);
    let mut asking = asking.unwrap();
    let next = asking.contexts_came(Ok(contexts(true)));
    assert_eq!(label(&next), "Next action: ");
    let next = asking.answered("Paint");
    assert_eq!(items(&next), [NONE, "@home", "@pc"]);
    assert_eq!(
        asking.answered(NONE),
        Next::Run(Change::AddNext {
            project: read(8, 1, "project 8"),
            action: "Paint".into(),
            context: changes::Context::Clear,
        })
    );
}

#[test]
fn a_key_on_the_wrong_kind_of_row_or_with_no_version_asks_nothing() {
    let project = project(8);
    let (asking, next) = start(TaskListAct::ToNext, Chosen::Project(&project));
    assert!(asking.is_none());
    assert_eq!(
        next,
        Next::Say("That key acts on tasks, not projects".into())
    );
    let task = call();
    let (_, next) = start(TaskListAct::AddNext, Chosen::Task(&task));
    assert_eq!(
        next,
        Next::Say("That key acts on projects, not tasks".into())
    );
    let unversioned = Task {
        version: 0,
        ..call()
    };
    let (asking, next) = start(TaskListAct::Rename, Chosen::Task(&unversioned));
    assert!(asking.is_none());
    assert_eq!(
        next,
        Next::Say("enghi gave no version for it, so it is left alone".into())
    );
    // A filing carries no version.
    let (asking, _) = start(TaskListAct::File, Chosen::Task(&unversioned));
    assert!(asking.is_some());
}

#[test]
fn an_answer_to_a_question_or_a_context_not_listed_stops_it() {
    let task = call();
    let (asking, _) = start(TaskListAct::Drop, Chosen::Task(&task));
    assert_eq!(asking.unwrap().answered("y"), Next::Say("Cancelled".into()));
    let (asking, _) = start(TaskListAct::AddNext, Chosen::Project(&project(8)));
    let mut asking = asking.unwrap();
    asking.contexts_came(Ok(contexts(true)));
    asking.answered("Paint");
    assert_eq!(asking.answered("@car"), Next::Say("No such context".into()));
}

#[test]
fn a_candidate_stands_for_one_thing_whatever_the_names() {
    let mut projects = projects();
    projects[0].title = NONE.into();
    projects.push(Project {
        title: "project 9".into(),
        ..project(10)
    });
    let task = Task {
        project: None,
        ..call()
    };
    let (asking, next) = Asking::start(TaskListAct::Later, Chosen::Task(&task), &projects, TODAY);
    // A name that reads as none, or that two share, is shown with its id.
    assert_eq!(
        items(&next),
        ["(none) (#8)", "project 9 (#9)", "project 9 (#10)"]
    );
    let Next::Run(Change::Later { project, .. }) =
        asking.clone().unwrap().answered("project 9 (#10)")
    else {
        panic!("a change");
    };
    assert_eq!(
        project,
        Target::Existing {
            id: id(10),
            title: "project 9".into()
        }
    );
    // `(none)` typed is a project's name to make, as `l` needs one.
    assert!(matches!(
        asking.unwrap().answered(NONE),
        Next::Ask(Ask::YesNo(_))
    ));
    let (asking, next) = Asking::start(TaskListAct::ToNext, Chosen::Task(&task), &projects, TODAY);
    let mut asking = asking.unwrap();
    let _ = next;
    let next = asking.contexts_came(Ok(contexts(false)));
    assert_eq!(items(&next)[0], NONE);
    let Next::Run(Change::ToNext { project, .. }) = asking.answered(NONE) else {
        panic!("a change");
    };
    assert_eq!(project, Target::None, "none, not the project called so");
}
