//! The changes of the task list's actions that ask (ADR 0191, E4), made on enghi's thread once
//! every answer is in: one action may make a few calls, in order, and says what they came to.
//!
//! Must not depend on: the editor; this runs on `oso-enghi`, through a transport.
//!
//! - A change of a task or a project read in the list carries the version it was read at, so
//!   one changed meanwhile is left alone and said so. A task or a project made here is changed
//!   at the version its creation returned. A filing and a start carry none: enghi's API takes
//!   none for them, as for a completion.
//! - A project named in a prompt that is not one of enghi's is made here, with the rest, so a
//!   question cancelled before the end makes nothing.
//! - What is said quotes the titles the list showed, which `api` wrote out, and the person's
//!   answers; it goes to the list's result line, or the echo area withheld, as E3's do.
//! - A filed page opens through the opener given, `Route`'s path on the configured port in the
//!   app, so a test opens nothing.

use std::time::Duration;

use serde_json::{Map, Value, json};

use super::api::{self, Call, Id, Problem};
use super::route::Route;
use crate::loopback::{Port, Transport};

/// A task or a project as the list showed it when its key was pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub id: Id,
    /// The version it was read at, which a change carries.
    pub version: u64,
    pub title: String,
}

/// The project a task goes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// None: the task leaves the one it had.
    None,
    /// One of enghi's active projects, or the one the task had.
    Existing { id: Id, title: String },
    /// One to make first, with the outcome it is for, which may be empty.
    New { title: String, outcome: String },
}

/// What a change does to a task's context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// Nothing: contexts are off.
    Leave,
    Set(Id),
    /// The task has none.
    Clear,
}

/// A change an action that asks makes, with every answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// A task to Next, in `project` and `context`; then work on it starts if `start`.
    ToNext {
        task: Read,
        project: Target,
        context: Context,
        start: bool,
    },
    /// A task to Later, in `project`.
    Later { task: Read, project: Target },
    /// A task to Waiting, for `who`.
    Waiting { task: Read, who: String },
    /// A task renamed.
    Rename { task: Read, title: String },
    /// A task dropped.
    Drop { task: Read },
    /// A task filed as a wiki page of `title` with `tags`; the page opens.
    File {
        task: Read,
        title: String,
        tags: Vec<String>,
    },
    /// A project made of `title` and `outcome`, the task its first next action, reworded to
    /// `action`.
    ToProject {
        task: Read,
        title: String,
        outcome: String,
        action: String,
        context: Context,
    },
    /// Work on a next action starts.
    Start { task: Read },
    /// A next action `action` for a project: captured, then moved to it.
    AddNext {
        project: Read,
        action: String,
        context: Context,
    },
    /// A task scheduled `on` a day, `YYYY-MM-DD`, repeating by `rule` until `ends`; an empty
    /// rule or end clears it, as enghi.el's `s` does (E5).
    Schedule {
        task: Read,
        on: String,
        rule: String,
        ends: String,
    },
    /// A project renamed.
    ProjectRename { project: Read, title: String },
    /// A project to Someday, back in the weekly review on `review` if given; with none, the
    /// date it had stays, as enghi.el's `m` sends none (E5).
    ProjectSomeday {
        project: Read,
        review: Option<String>,
    },
    /// A project dropped.
    ProjectDrop { project: Read },
}

/// Opens a page of enghi's; what that came to.
pub type Opener<'a> = &'a mut dyn FnMut(&Route) -> String;

/// enghi on a port, each call within a limit.
struct Enghi<'a> {
    transport: &'a mut dyn Transport,
    port: Port,
    timeout: Duration,
    open: Opener<'a>,
}

impl Enghi<'_> {
    fn call(&mut self, call: &Call) -> Result<Value, Problem> {
        super::call(self.transport, self.port, self.timeout, call)
    }

    /// The problem as the list's result line says it.
    fn said(&self, problem: &Problem) -> String {
        problem.said(self.port)
    }

    /// Patches the task `id` with `fields` at `version`.
    fn patch(&mut self, id: Id, version: u64, fields: Map<String, Value>) -> Result<(), String> {
        let call = Call::PatchTask {
            id,
            version,
            fields,
        };
        self.call(&call).map(drop).map_err(|p| self.said(&p))
    }

    /// The project `target` names, made first if it is new: its id and title.
    fn project(&mut self, target: &Target) -> Result<Option<(Id, String)>, String> {
        match target {
            Target::None => Ok(None),
            Target::Existing { id, title } => Ok(Some((*id, title.clone()))),
            Target::New { title, outcome } => self.make_project(title, outcome).map(Some),
        }
    }

    fn make_project(&mut self, title: &str, outcome: &str) -> Result<(Id, String), String> {
        let call = Call::CreateProject {
            title: title.to_owned(),
            outcome: outcome.to_owned(),
        };
        let made = self
            .call(&call)
            .and_then(|value| api::project(&value))
            .map_err(|p| format!("The project was not made: {}", self.said(&p)))?;
        let shown = if made.title.is_empty() {
            title.to_owned()
        } else {
            made.title
        };
        Ok((made.id, shown))
    }

    /// Starts work on `task`; what that came to.
    fn start(&mut self, task: &Read) -> String {
        let started = self
            .call(&Call::Start(task.id))
            .and_then(|value| api::started(&value));
        let started = match started {
            Ok(started) => started,
            Err(problem) => return self.said(&problem),
        };
        let title = &task.title;
        let mut said = if started.created {
            format!("▶ Started: {title}")
        } else {
            format!("Already working on {title}")
        };
        if !started.paused.is_empty() {
            said.push_str(&format!(" (⏸ Paused: {})", started.paused.join(", ")));
        }
        said
    }
}

/// `fields` of one text each.
fn fields<const N: usize>(pairs: [(&str, Value); N]) -> Map<String, Value> {
    pairs
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

/// Adds what `context` changes to `fields`.
fn with_context(mut fields: Map<String, Value>, context: Context) -> Map<String, Value> {
    match context {
        Context::Leave => {}
        Context::Set(id) => {
            fields.insert("context_id".into(), json!(id.get()));
        }
        Context::Clear => {
            fields.insert("clear_context".into(), json!(true));
        }
    }
    fields
}

/// ` (TITLE)`, or nothing with no project.
fn in_project(project: Option<&(Id, String)>) -> String {
    project.map_or_else(String::new, |(_, title)| format!(" ({title})"))
}

/// Says that `project` was made before `why` stopped the rest, if it is new.
fn after_made(target: &Target, project: Option<&(Id, String)>, why: String) -> String {
    match (target, project) {
        (Target::New { .. }, Some((_, title))) => format!("Made the project {title}, but: {why}"),
        _ => why,
    }
}

/// Makes `change` to enghi on `port` through `transport`, each call within `timeout`, a filed
/// page opened with `open`; what it came to, as the list's result line says it.
pub fn make(
    (transport, port, timeout): (&mut dyn Transport, Port, Duration),
    open: Opener<'_>,
    change: &Change,
) -> String {
    let mut enghi = Enghi {
        transport,
        port,
        timeout,
        open,
    };
    match made(&mut enghi, change) {
        Ok(said) | Err(said) => said,
    }
}

fn made(enghi: &mut Enghi<'_>, change: &Change) -> Result<String, String> {
    match change {
        Change::ToNext {
            task,
            project,
            context,
            start,
        } => to_next(enghi, task, project, *context, *start),
        Change::Later { task, project } => later(enghi, task, project),
        Change::Waiting { task, who } => {
            let fields = fields([("state", json!("waiting")), ("waiting_for", json!(who))]);
            enghi.patch(task.id, task.version, fields)?;
            Ok(format!("→ Waiting: {} (for {who})", task.title))
        }
        Change::Rename { task, title } => {
            enghi.patch(task.id, task.version, fields([("title", json!(title))]))?;
            Ok(format!("Renamed: {title}"))
        }
        Change::Drop { task } => {
            enghi.patch(task.id, task.version, fields([("state", json!("dropped"))]))?;
            Ok(format!("Dropped: {}", task.title))
        }
        Change::File { task, title, tags } => file(enghi, task, title, tags),
        Change::ToProject {
            task,
            title,
            outcome,
            action,
            context,
        } => to_project(enghi, task, (title, outcome), action, *context),
        Change::Start { task } => Ok(enghi.start(task)),
        Change::AddNext {
            project,
            action,
            context,
        } => add_next(enghi, project, action, *context),
        Change::ProjectRename { project, title } => {
            patch_project(enghi, project, fields([("title", json!(title))]))?;
            Ok(format!("Renamed: {title}"))
        }
        Change::Schedule {
            task,
            on,
            rule,
            ends,
        } => {
            let fields = fields([
                ("state", json!("scheduled")),
                ("scheduled_on", json!(on)),
                ("recurrence", json!(rule)),
                ("recurrence_ends_on", json!(ends)),
            ]);
            enghi.patch(task.id, task.version, fields)?;
            Ok(scheduled(&task.title, on, rule, ends))
        }
        Change::ProjectSomeday { project, review } => {
            let mut fields = fields([("status", json!("someday"))]);
            if let Some(review) = review {
                fields.insert("review_on".into(), json!(review));
            }
            patch_project(enghi, project, fields)?;
            Ok(match review {
                Some(review) => format!("→ Someday: {} (review: {review})", project.title),
                None => format!("→ Someday: {}", project.title),
            })
        }
        Change::ProjectDrop { project } => {
            patch_project(enghi, project, fields([("status", json!("dropped"))]))?;
            Ok(format!("Dropped: {}", project.title))
        }
    }
}

/// What a schedule says, as enghi.el's: the day, then the rule and its end, if any.
fn scheduled(title: &str, on: &str, rule: &str, ends: &str) -> String {
    let rule = if rule.is_empty() {
        String::new()
    } else {
        format!(", {rule}")
    };
    let ends = if ends.is_empty() {
        String::new()
    } else {
        format!(" until {ends}")
    };
    format!("→ Scheduled: {title} ({on}{rule}{ends})")
}

/// `task` to Next in the project `target` names, made first if it is new, with `context`;
/// then started if `start`.
fn to_next(
    enghi: &mut Enghi<'_>,
    task: &Read,
    target: &Target,
    context: Context,
    start: bool,
) -> Result<String, String> {
    let project = enghi.project(target)?;
    let fields = match &project {
        Some((id, _)) => fields([("state", json!("next")), ("project_id", json!(id.get()))]),
        None => fields([("state", json!("next")), ("clear_project", json!(true))]),
    };
    (enghi.patch(task.id, task.version, with_context(fields, context)))
        .map_err(|why| after_made(target, project.as_ref(), why))?;
    let moved = format!("→ Next: {}{}", task.title, in_project(project.as_ref()));
    Ok(if start {
        format!("{moved}  {}", enghi.start(task))
    } else {
        moved
    })
}

/// `task` to Later, in the project `target` names, made first if it is new.
fn later(enghi: &mut Enghi<'_>, task: &Read, target: &Target) -> Result<String, String> {
    let project = enghi.project(target)?;
    let mut fields = fields([("state", json!("later"))]);
    if let Some((id, _)) = &project {
        fields.insert("project_id".into(), json!(id.get()));
    }
    (enghi.patch(task.id, task.version, fields))
        .map_err(|why| after_made(target, project.as_ref(), why))?;
    let project = in_project(project.as_ref());
    Ok(format!("→ Later: {}{project}", task.title))
}

/// `task` filed as a page of `title` with `tags`, which then opens.
fn file(
    enghi: &mut Enghi<'_>,
    task: &Read,
    title: &str,
    tags: &[String],
) -> Result<String, String> {
    let call = Call::File {
        id: task.id,
        title: title.to_owned(),
        tags: tags.to_vec(),
    };
    let page = enghi
        .call(&call)
        .and_then(|value| api::filed(&value))
        .map_err(|p| enghi.said(&p))?;
    let filed = format!("Filed: {} → {}", task.title, page.title);
    let opened = (enghi.open)(&Route::Wiki(page.slug));
    // Whether it opened shows only when it did not.
    Ok(if opened.starts_with("Open") {
        filed
    } else {
        format!("{filed}  {opened}")
    })
}

/// A project of `title` and `outcome` made, then `task` its next action, reworded to `action`.
fn to_project(
    enghi: &mut Enghi<'_>,
    task: &Read,
    (title, outcome): (&str, &str),
    action: &str,
    context: Context,
) -> Result<String, String> {
    let (id, shown) = enghi.make_project(title, outcome)?;
    let mut fields = fields([("state", json!("next")), ("project_id", json!(id.get()))]);
    if action != task.title {
        fields.insert("title".into(), json!(action));
    }
    (enghi.patch(task.id, task.version, with_context(fields, context)))
        .map_err(|why| format!("Made the project {shown}, but: {why}"))?;
    Ok(format!("→ Project: {shown} (next: {action})"))
}

/// `action` captured, then moved to Next in `project`, at the version its capture returned.
fn add_next(
    enghi: &mut Enghi<'_>,
    project: &Read,
    action: &str,
    context: Context,
) -> Result<String, String> {
    let capture = Call::CreateTask {
        title: action.to_owned(),
        note: String::new(),
        url: None,
    };
    // Captured first: if the move fails, the task waits in the Inbox, as enghi.el's.
    let task = enghi
        .call(&capture)
        .and_then(|value| api::task(&value))
        .map_err(|p| enghi.said(&p))?;
    // With no version, the move could not be guarded, as a tidy is not made of such a capture.
    if task.version == 0 {
        return Err(format!(
            "{action} waits in the Inbox: enghi gave it no version"
        ));
    }
    let fields = fields([
        ("state", json!("next")),
        ("project_id", json!(project.id.get())),
    ]);
    (enghi.patch(task.id, task.version, with_context(fields, context)))
        .map_err(|why| format!("{action} waits in the Inbox: {why}"))?;
    Ok(format!("+ Next: {action} ({})", project.title))
}

/// Patches `project` with `fields` at the version it was read at.
fn patch_project(
    enghi: &mut Enghi<'_>,
    project: &Read,
    fields: Map<String, Value>,
) -> Result<(), String> {
    let call = Call::PatchProject {
        id: project.id,
        version: project.version,
        fields,
    };
    enghi.call(&call).map(drop).map_err(|p| enghi.said(&p))
}

#[cfg(test)]
#[path = "changes_tests.rs"]
mod tests;
