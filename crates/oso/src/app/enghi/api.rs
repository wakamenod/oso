//! enghi's API as oso calls it (ADR 0191): the calls the first milestone makes, and what an
//! answer is taken to say.
//!
//! Must not depend on: the rest of the app, or processes; this says what a call is and what
//! came back.
//!
//! - Each call is a [`loopback::Call`], so the transport's rules hold: the host is
//!   `127.0.0.1`, only the port comes from `[enghi] url`, and nothing reaches curl but its
//!   standard input. enghi takes no token.
//! - Every write carries a JSON body, `{}` if nothing else, so it has the `Content-Type` enghi
//!   asks of a write; a change carries the version it was read at, so one made meanwhile is
//!   left alone.
//! - What enghi answers is the person's data, shown as outside text: each text is written out
//!   (`git::printable`) and cut, a list holds at most [`MAX_ITEMS`], and an id is a positive
//!   whole number. A page's slug is kept as given, as it goes only into a route, encoded.
//! - [`Call::route`] names a call without its ids or query, for the log, which records
//!   nothing more of a call than that and its status.

use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::git::printable;
use crate::loopback::{self, Answer, Failure, Method, Port, encode_segment};

/// The most items of a list taken: tasks, projects or contexts.
pub const MAX_ITEMS: usize = 1000;
/// The most characters of a title kept, and of a note.
const MAX_TITLE: usize = 500;
const MAX_NOTE: usize = 4000;
/// The most characters of any other text kept: a state, a name, a date.
const MAX_FIELD: usize = 200;
/// The most characters of an address kept.
const MAX_URL: usize = 2048;
/// The most bytes of a page's slug taken.
const MAX_SLUG: usize = 512;
/// The most characters of what enghi says in a refusal that the echo area shows.
const MAX_SAID: usize = 120;

/// A task's or a project's id, as enghi gave it: a positive whole number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id(u64);

impl Id {
    /// `n` as an id, unless it is 0.
    pub fn of(n: u64) -> Option<Self> {
        (n != 0).then_some(Self(n))
    }

    /// The id's number.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// A GTD list of tasks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Inbox,
    /// The Next Actions list, with the scheduled tasks whose date has come.
    Next,
    Waiting,
    Scheduled,
    Later,
    Someday,
}

impl List {
    /// The `state` enghi lists it by.
    fn state(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Next => "next_actions",
            Self::Waiting => "waiting",
            Self::Scheduled => "scheduled",
            Self::Later => "later",
            Self::Someday => "someday",
        }
    }
}

/// A call to enghi's API.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    /// `GET /api/status`: whether enghi runs, and its version.
    Status,
    /// `GET /api/tasks`: a list, at most [`MAX_ITEMS`].
    Tasks(List),
    /// `POST /api/tasks`: a capture to the Inbox.
    CreateTask {
        title: String,
        note: String,
        url: Option<String>,
    },
    /// `PATCH /api/tasks/ID`: a change of `fields`, at the version read.
    PatchTask {
        id: Id,
        version: u64,
        fields: Map<String, Value>,
    },
    /// `GET /api/projects?status=active`.
    Projects,
    /// `POST /api/projects`: an active project, and the outcome it is for, which may be empty.
    CreateProject { title: String, outcome: String },
    /// `PATCH /api/projects/ID`: a change of `fields`, at the version read.
    PatchProject {
        id: Id,
        version: u64,
        fields: Map<String, Value>,
    },
    /// `GET /api/projects/stalled`: the active projects with no next action.
    Stalled,
    /// `GET /api/contexts`.
    Contexts,
    /// `GET /api/settings`: whether contexts are on.
    Settings,
    /// `POST /api/tasks/ID/complete`: done, or skipped if it repeats.
    Complete { id: Id, skip: bool },
    /// `POST /api/tasks/ID/file`: the task filed as a wiki page.
    File {
        id: Id,
        title: String,
        tags: Vec<String>,
    },
    /// `POST /api/tasks/ID/logs`: work on the task starts, and the one under way pauses.
    Start(Id),
}

impl Call {
    /// The call as the loopback makes it, within `limit`: its method, path, query and body;
    /// none only if a path below were not one the loopback takes, which a test rules out.
    pub fn request(&self, limit: Duration) -> Option<loopback::Call> {
        let call = |method, path: &str| loopback::Call::new(method, path, limit);
        let of = |id: Id, rest: &str| format!("/api/tasks/{}{rest}", id.get());
        Some(match self {
            Self::Status => call(Method::Get, "/api/status")?,
            Self::Tasks(list) => call(Method::Get, "/api/tasks")?
                .query("state", list.state())
                .query("limit", &MAX_ITEMS.to_string()),
            Self::CreateTask { title, note, url } => {
                let mut body = Map::new();
                body.insert("title".into(), json!(title));
                if !note.is_empty() {
                    body.insert("note".into(), json!(note));
                }
                if let Some(url) = url {
                    body.insert("url".into(), json!(url));
                }
                call(Method::Post, "/api/tasks")?.json(&Value::Object(body))
            }
            Self::PatchTask {
                id,
                version,
                fields,
            } => call(Method::Patch, &of(*id, ""))?.json(&versioned(fields, *version)),
            Self::Projects => call(Method::Get, "/api/projects")?.query("status", "active"),
            Self::CreateProject { title, outcome } => call(Method::Post, "/api/projects")?
                .json(&json!({ "title": title, "outcome": outcome, "status": "active" })),
            Self::PatchProject {
                id,
                version,
                fields,
            } => call(Method::Patch, &format!("/api/projects/{}", id.get()))?
                .json(&versioned(fields, *version)),
            Self::Stalled => call(Method::Get, "/api/projects/stalled")?,
            Self::Contexts => call(Method::Get, "/api/contexts")?,
            Self::Settings => call(Method::Get, "/api/settings")?,
            Self::Complete { id, skip } => {
                let body = if *skip {
                    json!({ "skip": true })
                } else {
                    json!({})
                };
                call(Method::Post, &of(*id, "/complete"))?.json(&body)
            }
            Self::File { id, title, tags } => call(Method::Post, &of(*id, "/file"))?
                .json(&json!({ "title": title, "body": "", "tags": tags })),
            Self::Start(id) => {
                call(Method::Post, &of(*id, "/logs"))?.json(&json!({ "kind": "start", "body": "" }))
            }
        })
    }

    /// The call's method and route, with no id or query: all the log records of it.
    pub fn route(&self) -> &'static str {
        match self {
            Self::Status => "GET /api/status",
            Self::Tasks(_) => "GET /api/tasks",
            Self::CreateTask { .. } => "POST /api/tasks",
            Self::PatchTask { .. } => "PATCH /api/tasks/{id}",
            Self::Projects => "GET /api/projects",
            Self::CreateProject { .. } => "POST /api/projects",
            Self::PatchProject { .. } => "PATCH /api/projects/{id}",
            Self::Stalled => "GET /api/projects/stalled",
            Self::Contexts => "GET /api/contexts",
            Self::Settings => "GET /api/settings",
            Self::Complete { .. } => "POST /api/tasks/{id}/complete",
            Self::File { .. } => "POST /api/tasks/{id}/file",
            Self::Start(_) => "POST /api/tasks/{id}/logs",
        }
    }
}

/// `fields` with the `version` they were read at.
fn versioned(fields: &Map<String, Value>, version: u64) -> Value {
    let mut body = fields.clone();
    body.insert("version".into(), json!(version));
    Value::Object(body)
}

/// Why a call brought back nothing to use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Nothing listens on the port.
    NotRunning,
    /// No answer within the call's limit.
    NoAnswer,
    /// enghi closed the connection, or broke it off, with no answer.
    Hung,
    /// The answer was over the loopback's limit.
    TooLarge,
    /// curl could not be started or read, or failed, for this reason.
    Curl(String),
    /// enghi answered with an error: its status, and what it said, written out and cut.
    Refused { status: u16, said: Option<String> },
    /// What was changed had been changed meanwhile, so it was left alone.
    Conflict,
    /// The answer was not what enghi answers.
    Unreadable,
}

impl Problem {
    /// The problem as the echo area says it, of enghi on `port`.
    pub fn said(&self, port: Port) -> String {
        let at = format!("127.0.0.1:{}", port.get());
        match self {
            Self::NotRunning => format!("enghi is not running at {at}"),
            Self::NoAnswer => format!("enghi at {at} did not answer in time"),
            Self::Hung => format!("enghi at {at} closed the connection with no answer"),
            Self::TooLarge => "enghi's answer was over 1 MiB, so it was not read".to_owned(),
            Self::Curl(why) => format!("Cannot call enghi: {why}"),
            Self::Refused {
                status,
                said: Some(said),
            } => format!("enghi refused ({status}): {said}"),
            Self::Refused { status, said: None } => format!("enghi refused ({status})"),
            Self::Conflict => "It was changed elsewhere meanwhile, so it was left alone".to_owned(),
            Self::Unreadable => "enghi's answer could not be read".to_owned(),
        }
    }
}

/// What a call's `result` says: the JSON of a `2xx` answer, else why there is none.
///
/// # Errors
///
/// When no answer came, enghi refused the call, or the answer is not JSON.
pub fn read(result: Result<Answer, Failure>) -> Result<Value, Problem> {
    let answer = result.map_err(|failure| match failure {
        Failure::NotRunning => Problem::NotRunning,
        Failure::NoAnswer => Problem::NoAnswer,
        Failure::Hung => Problem::Hung,
        Failure::TooLarge => Problem::TooLarge,
        Failure::Curl(why) => Problem::Curl(why),
    })?;
    if (200..300).contains(&answer.status) {
        return serde_json::from_slice(&answer.body).map_err(|_| Problem::Unreadable);
    }
    let error: Option<Value> = serde_json::from_slice(&answer.body).ok();
    let code = error
        .as_ref()
        .and_then(|error| error.get("error")?.as_str());
    if answer.status == 409 && code == Some("version_conflict") {
        return Err(Problem::Conflict);
    }
    let said = (error.as_ref())
        .and_then(|error| error.get("message")?.as_str())
        .map(|said| printable(said.trim(), MAX_SAID))
        .filter(|said| !said.is_empty());
    Err(Problem::Refused {
        status: answer.status,
        said,
    })
}

/// enghi's state, from [`Call::Status`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// Its version, written out; empty if it gave none.
    pub version: String,
}

/// A task, its texts written out and cut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: Id,
    pub title: String,
    pub note: String,
    /// Its own address, as given: it opens only if it is `https`, as any address does.
    pub url: String,
    pub state: String,
    pub project: Option<Id>,
    pub project_title: String,
    /// Its context's id, and its name.
    pub context_id: Option<Id>,
    pub context: String,
    pub waiting_for: String,
    pub scheduled_on: String,
    pub created_at: String,
    /// How it repeats, as enghi's rule says it (empty if it does not), and its area's name.
    pub recurrence: String,
    /// The last day it repeats on, `YYYY-MM-DD` as enghi gave it, empty if none.
    pub recurrence_ends_on: String,
    pub area: String,
    /// The version it was read at, which a change carries.
    pub version: u64,
    /// Whether it is being worked on.
    pub working: bool,
}

/// A project, its texts written out and cut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub id: Id,
    pub title: String,
    pub url: String,
    pub status: String,
    pub area: String,
    pub version: u64,
    /// How many next actions it has.
    pub next_count: u64,
    /// The day a project in Someday comes back to the weekly review, as enghi gave it, empty
    /// if none.
    pub review_on: String,
}

/// A context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    pub id: Id,
    pub name: String,
}

/// enghi's settings oso reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Whether contexts are on: a move to Next asks for one then.
    pub contexts: bool,
}

/// What a completion brought: the next task of a series, if it repeats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completed {
    pub next: Option<Task>,
}

/// A wiki page a task was filed as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// Its slug as enghi gave it, for its route only, where it is encoded (`super::route`).
    pub slug: String,
    /// Its title, written out and cut.
    pub title: String,
}

/// What a start brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    /// Whether it started now, rather than being under way already.
    pub created: bool,
    /// The titles of the tasks it paused, written out and cut.
    pub paused: Vec<String>,
}

/// [`Call::Status`]'s answer.
///
/// # Errors
///
/// When it is not an object.
pub fn status(value: &Value) -> Result<Status, Problem> {
    let object = value.as_object().ok_or(Problem::Unreadable)?;
    Ok(Status {
        version: text(object, "version", MAX_FIELD),
    })
}

/// A task: an object with a positive whole `id`.
///
/// # Errors
///
/// When it is not one.
pub fn task(value: &Value) -> Result<Task, Problem> {
    task_with(value, true)
}

/// A task, with its note unless `note` is false.
fn task_with(value: &Value, note: bool) -> Result<Task, Problem> {
    let object = value.as_object().ok_or(Problem::Unreadable)?;
    let id = id_of(object).ok_or(Problem::Unreadable)?;
    Ok(Task {
        id,
        title: text(object, "title", MAX_TITLE),
        note: (note.then_some("note")).map_or_else(String::new, |at| text(object, at, MAX_NOTE)),
        url: text(object, "url", MAX_URL),
        state: text(object, "state", MAX_FIELD),
        project: object
            .get("project_id")
            .and_then(Value::as_u64)
            .and_then(Id::of),
        project_title: text(object, "project_title", MAX_TITLE),
        context_id: object
            .get("context_id")
            .and_then(Value::as_u64)
            .and_then(Id::of),
        context: text(object, "context_name", MAX_FIELD),
        waiting_for: text(object, "waiting_for", MAX_FIELD),
        scheduled_on: text(object, "scheduled_on", MAX_FIELD),
        created_at: text(object, "created_at", MAX_FIELD),
        recurrence: text(object, "recurrence", MAX_FIELD),
        recurrence_ends_on: text(object, "recurrence_ends_on", MAX_FIELD),
        area: text(object, "area_name", MAX_FIELD),
        version: whole(object, "version"),
        working: object.get("working").and_then(Value::as_bool) == Some(true),
    })
}

/// [`Call::Tasks`]'s answer, `{"tasks": [...]}`: at most [`MAX_ITEMS`], what is not a task
/// left out, and with no note, which the task list never shows.
///
/// # Errors
///
/// When it holds no list of tasks.
pub fn tasks(value: &Value) -> Result<Vec<Task>, Problem> {
    Ok(items(value, "tasks")?
        .filter_map(|item| task_with(item, false).ok())
        .take(MAX_ITEMS)
        .collect())
}

/// A project: an object with a positive whole `id`.
///
/// # Errors
///
/// When it is not one.
pub fn project(value: &Value) -> Result<Project, Problem> {
    let object = value.as_object().ok_or(Problem::Unreadable)?;
    Ok(Project {
        id: id_of(object).ok_or(Problem::Unreadable)?,
        title: text(object, "title", MAX_TITLE),
        url: text(object, "url", MAX_URL),
        status: text(object, "status", MAX_FIELD),
        area: text(object, "area_name", MAX_FIELD),
        version: whole(object, "version"),
        next_count: whole(object, "next_count"),
        review_on: text(object, "review_on", MAX_FIELD),
    })
}

/// [`Call::Projects`]'s answer, `{"projects": [...]}`, as [`tasks`].
///
/// # Errors
///
/// When it holds no list of projects.
pub fn projects(value: &Value) -> Result<Vec<Project>, Problem> {
    Ok(items(value, "projects")?
        .filter_map(|item| project(item).ok())
        .take(MAX_ITEMS)
        .collect())
}

/// [`Call::Stalled`]'s answer: the stalled projects' ids.
///
/// # Errors
///
/// When it holds no list of projects.
pub fn stalled(value: &Value) -> Result<Vec<Id>, Problem> {
    Ok(items(value, "projects")?
        .filter_map(|item| id_of(item.as_object()?))
        .take(MAX_ITEMS)
        .collect())
}

/// [`Call::Contexts`]'s answer, without the archived ones, which no task is given.
///
/// # Errors
///
/// When it holds no list of contexts.
pub fn contexts(value: &Value) -> Result<Vec<Context>, Problem> {
    Ok(items(value, "contexts")?
        .filter_map(|item| {
            let object = item.as_object()?;
            if object.get("archived").and_then(Value::as_bool) == Some(true) {
                return None;
            }
            Some(Context {
                id: id_of(object)?,
                name: text(object, "name", MAX_FIELD),
            })
        })
        .take(MAX_ITEMS)
        .collect())
}

/// [`Call::Settings`]'s answer: contexts are on only if it says `true`.
///
/// # Errors
///
/// When it is not an object.
pub fn settings(value: &Value) -> Result<Settings, Problem> {
    let object = value.as_object().ok_or(Problem::Unreadable)?;
    Ok(Settings {
        contexts: object.get("contexts").and_then(Value::as_bool) == Some(true),
    })
}

/// [`Call::Complete`]'s answer.
///
/// # Errors
///
/// When it is not an object.
pub fn completed(value: &Value) -> Result<Completed, Problem> {
    let object = value.as_object().ok_or(Problem::Unreadable)?;
    Ok(Completed {
        next: object.get("next").and_then(|next| task(next).ok()),
    })
}

/// [`Call::File`]'s answer: the page, whose slug is 1 to [`MAX_SLUG`] bytes.
///
/// # Errors
///
/// When it names no such page.
pub fn filed(value: &Value) -> Result<Page, Problem> {
    let page = (value.get("page").and_then(Value::as_object)).ok_or(Problem::Unreadable)?;
    let slug = (page.get("slug").and_then(Value::as_str))
        .filter(|slug| encode_segment(slug).is_some() && slug.len() <= MAX_SLUG)
        .ok_or(Problem::Unreadable)?;
    Ok(Page {
        slug: slug.to_owned(),
        title: text(page, "title", MAX_TITLE),
    })
}

/// [`Call::Start`]'s answer.
///
/// # Errors
///
/// When it is not an object.
pub fn started(value: &Value) -> Result<Started, Problem> {
    let object = value.as_object().ok_or(Problem::Unreadable)?;
    let paused = (object.get("paused").and_then(Value::as_array))
        .map(|paused| {
            (paused.iter())
                .filter_map(|task| task.get("title")?.as_str())
                .map(|title| printable(title, MAX_TITLE))
                .take(MAX_ITEMS)
                .collect()
        })
        .unwrap_or_default();
    Ok(Started {
        created: object.get("created").and_then(Value::as_bool) == Some(true),
        paused,
    })
}

/// The items of the list `key` of `value`.
fn items<'v>(value: &'v Value, key: &str) -> Result<impl Iterator<Item = &'v Value>, Problem> {
    let list = (value.get(key).and_then(Value::as_array)).ok_or(Problem::Unreadable)?;
    Ok(list.iter())
}

/// `object`'s `id`, if it is a positive whole number.
fn id_of(object: &Map<String, Value>) -> Option<Id> {
    object.get("id").and_then(Value::as_u64).and_then(Id::of)
}

/// `object`'s text `key`, written out and cut to `max` characters; empty if it has none.
fn text(object: &Map<String, Value>, key: &str, max: usize) -> String {
    (object.get(key).and_then(Value::as_str))
        .map(|text| printable(text, max))
        .unwrap_or_default()
}

/// `object`'s whole number `key`; 0 if it has none.
fn whole(object: &Map<String, Value>, key: &str) -> u64 {
    object.get(key).and_then(Value::as_u64).unwrap_or(0)
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
