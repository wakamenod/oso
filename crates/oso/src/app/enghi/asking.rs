//! The questions of the task list's actions that ask (ADR 0191, E4; its dates, E5, in `dates`), in the order enghi.el's
//! `enghi-task-list` asks them: what to ask next, what each answer comes to, and the change once
//! every answer is in.
//!
//! Must not depend on: the editor, prompts, processes or the thread; the host opens what
//! [`Ask`] says and hands back the answer.
//!
//! - Commands cannot wait for keys (ADR 0034, ADR 0072), so an action is a chain the host walks:
//!   one prompt at a time, each answer giving the next question, a change or why it stopped.
//! - The row is read once, as its key is pressed: the change carries its id and the version
//!   read, so one changed meanwhile is left alone.
//! - Nothing is sent until the last answer: a project named that is not one of enghi's is made
//!   with the change, after `y` to making it, so cancelling leaves nothing behind.
//! - A context is asked only while enghi's contexts are on, which the host asks enghi before
//!   the first question of an action that may ask one.

use super::api::{Context, Id, Project, Task};
use super::changes::{self, Change, Read, Target};
use super::list::Chosen;

mod dates;
mod offers;

use dates::Dates;
use offers::tags_of;

/// The candidate that stands for no project, or no context.
pub const NONE: &str = "(none)";

/// What the host opens next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// A line, the prompt holding `default`, kept in `history`.
    Text {
        label: &'static str,
        default: String,
        history: &'static str,
    },
    /// One of `items`, in their order, the first chosen, each with its note in `notes` if
    /// given; any text too if `takes_input`.
    Pick {
        label: &'static str,
        items: Vec<String>,
        notes: Vec<String>,
        takes_input: bool,
        history: &'static str,
    },
    /// A question answered by `y` or `n`.
    YesNo(String),
    /// A day, on a calendar opened on `default`, else today (E5).
    Date {
        label: &'static str,
        default: Option<oso_core::date::Date>,
    },
}

/// What comes after a key or an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// Open this.
    Ask(Ask),
    /// Ask enghi first whether contexts are on, and which there are.
    Contexts,
    /// Every answer is in: make this.
    Run(Change),
    /// It stopped, and the result line says this.
    Say(String),
}

/// enghi's contexts, as an action needs them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contexts {
    /// Whether they are on: a move to Next asks one then.
    pub on: bool,
    /// The contexts not archived.
    pub list: Vec<Context>,
}

/// What an action does once its questions are answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Goal {
    /// To Next, then started if `start`.
    ToNext {
        start: bool,
    },
    Later,
    Waiting,
    Rename,
    Drop,
    File,
    ToProject,
    AddNext,
    /// A task scheduled, and how it repeats (E5).
    Schedule,
    /// A project to Someday, with a review date if one is wanted (E5).
    ProjectSomeday,
}

/// The row an action acts on, as it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Of {
    Task {
        read: Read,
        project: Option<Id>,
        project_title: String,
        context: Option<Id>,
        waiting_for: String,
    },
    Project(Read),
}

impl Of {
    fn read(&self) -> &Read {
        match self {
            Self::Task { read, .. } | Self::Project(read) => read,
        }
    }
}

/// What the prompt open now reads.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Field {
    /// Its project, which may be none unless `required`.
    Project {
        required: bool,
    },
    /// Whether to make the project named.
    Create(String),
    /// The outcome of the project to make.
    Outcome(String),
    Context,
    WaitingFor,
    Title,
    PageTitle,
    Tags,
    ProjectTitle,
    ProjectOutcome,
    NextAction,
    /// Whether to drop it.
    Drop,
    /// A task's day, its repeat, whether it stops and its last day (E5).
    Date,
    Repeat,
    StopRepeating,
    Ends,
    /// Whether to set a project's review date, and the date.
    SetReview,
    Review,
}

/// An action between its key and its change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asking {
    goal: Goal,
    of: Of,
    /// The active projects, as the list holds them.
    projects: Vec<(String, Id)>,
    /// What the pick open offers.
    offered: offers::Offered,
    /// What the open prompt reads, once one is open.
    asked: Option<Field>,
    contexts: Option<Contexts>,
    project: Option<Target>,
    context: Option<changes::Context>,
    /// The first line read: whom it waits for, a title, a page's or a project's title.
    first: Option<String>,
    /// A project's outcome.
    outcome: Option<String>,
    /// The second line read: the tags, or the words of a next action.
    second: Option<String>,
    /// What `s` and a project's `m` read.
    dates: Dates,
}

/// Whether `act` on `chosen` asks before it changes anything: a project's `m` asks for a
/// review date (E5), a task's changes it at once.
pub fn asks(act: oso_core::editor::TaskListAct, chosen: Chosen<'_>) -> bool {
    use oso_core::editor::TaskListAct as A;
    let project_someday = act == A::Someday && matches!(chosen, Chosen::Project(_));
    project_someday
        || matches!(
            act,
            A::ToNext
                | A::Later
                | A::Waiting
                | A::Rename
                | A::Drop
                | A::File
                | A::ToProject
                | A::Start
                | A::AddNext
                | A::Schedule
        )
}

/// Whether `task` is on the Next Actions list: in Next, or scheduled on `today` or before,
/// `YYYY-MM-DD`.
fn next_action(task: &Task, today: &str) -> bool {
    match task.state.as_str() {
        "next" => true,
        "scheduled" => !task.scheduled_on.is_empty() && *task.scheduled_on <= *today,
        _ => false,
    }
}

fn task_of(task: &Task) -> Of {
    Of::Task {
        read: Read {
            id: task.id,
            version: task.version,
            title: task.title.clone(),
        },
        project: task.project,
        project_title: task.project_title.clone(),
        context: task.context_id,
        waiting_for: task.waiting_for.clone(),
    }
}

fn project_of(project: &Project) -> Of {
    Of::Project(Read {
        id: project.id,
        version: project.version,
        title: project.title.clone(),
    })
}

/// Why a change at the version read cannot be made of a row read with none.
const NO_VERSION: &str = "enghi gave no version for it, so it is left alone";

impl Asking {
    /// What the key `act` on `chosen` starts, `projects` being the active ones and `today` the
    /// host's day: the action, if it asks, and what comes first.
    pub fn start(
        act: oso_core::editor::TaskListAct,
        chosen: Chosen<'_>,
        projects: &[Project],
        today: &str,
    ) -> (Option<Self>, Next) {
        use oso_core::editor::TaskListAct as A;
        let (goal, of) = match (act, chosen) {
            (A::Start, Chosen::Task(task)) if next_action(task, today) => {
                let task = task_of(task).read().clone();
                return (None, Next::Run(Change::Start { task }));
            }
            (A::Start, Chosen::Task(task)) => (Goal::ToNext { start: true }, task_of(task)),
            (A::ToNext, Chosen::Task(task)) => (Goal::ToNext { start: false }, task_of(task)),
            (A::Later, Chosen::Task(task)) => (Goal::Later, task_of(task)),
            (A::Waiting, Chosen::Task(task)) => (Goal::Waiting, task_of(task)),
            (A::Rename, Chosen::Task(task)) => (Goal::Rename, task_of(task)),
            (A::Rename, Chosen::Project(project)) => (Goal::Rename, project_of(project)),
            (A::Drop, Chosen::Task(task)) => (Goal::Drop, task_of(task)),
            (A::Drop, Chosen::Project(project)) => (Goal::Drop, project_of(project)),
            (A::File, Chosen::Task(task)) => (Goal::File, task_of(task)),
            (A::ToProject, Chosen::Task(task)) => (Goal::ToProject, task_of(task)),
            (A::AddNext, Chosen::Project(project)) => (Goal::AddNext, project_of(project)),
            (A::Schedule, Chosen::Task(task)) => (Goal::Schedule, task_of(task)),
            (A::Someday, Chosen::Project(project)) => (Goal::ProjectSomeday, project_of(project)),
            (A::AddNext, Chosen::Task(_)) => {
                return (None, say("That key acts on projects, not tasks"));
            }
            (_, Chosen::Project(_)) => return (None, say("That key acts on tasks, not projects")),
            _ => return (None, say("That key does nothing here")),
        };
        // A change at the version read needs one; a filing and a new next action carry none.
        if of.read().version == 0 && !matches!(goal, Goal::File | Goal::AddNext) {
            return (None, say(NO_VERSION));
        }
        let mut asking = Self {
            goal,
            of,
            // Only a move to Next or Later picks a project.
            projects: if matches!(goal, Goal::ToNext { .. } | Goal::Later) {
                (projects.iter())
                    .map(|project| (project.title.clone(), project.id))
                    .collect()
            } else {
                Vec::new()
            },
            offered: Vec::new(),
            asked: None,
            contexts: None,
            project: None,
            context: None,
            first: None,
            outcome: None,
            second: None,
            dates: Dates::of(chosen),
        };
        let next = if matches!(goal, Goal::ToNext { .. } | Goal::ToProject | Goal::AddNext) {
            Next::Contexts
        } else {
            asking.advance()
        };
        match next {
            Next::Ask(_) | Next::Contexts => (Some(asking), next),
            next => (None, next),
        }
    }

    /// enghi's contexts came, or why they did not: what comes next.
    pub fn contexts_came(&mut self, contexts: Result<Contexts, String>) -> Next {
        match contexts {
            Ok(contexts) => {
                self.contexts = Some(contexts);
                self.advance()
            }
            Err(why) => Next::Say(why),
        }
    }

    /// The person said `y` to the question open.
    pub fn confirmed(&mut self) -> Next {
        match self.asked.take() {
            Some(Field::Create(title)) => self.ask(
                Field::Outcome(title),
                text("Outcome (optional): ", "", "enghi-outcome"),
            ),
            Some(Field::Drop) => self.advance_with(|this| this.first = Some(String::new())),
            Some(Field::StopRepeating) => self.ends_prompt(),
            Some(Field::SetReview) => self.review_prompt(),
            _ => cancelled(),
        }
    }

    /// The `n` to the question open: no end to a repeat, or no review date (E5); to any other
    /// question it ends the action, as `C-g` does.
    pub fn declined(&mut self) -> Next {
        match self.asked.take() {
            Some(Field::StopRepeating) => self.no_end(),
            Some(Field::SetReview) => self.no_review(),
            _ => cancelled(),
        }
    }

    /// The prompt open was answered `answer`: what comes next.
    pub fn answered(&mut self, answer: &str) -> Next {
        let answer = answer.trim();
        let Some(asked) = self.asked.take() else {
            return cancelled();
        };
        match asked {
            Field::Project { required } => self.project_answered(answer, required),
            Field::Outcome(title) => self.advance_with(|this| {
                this.project = Some(Target::New {
                    title,
                    outcome: answer.to_owned(),
                });
            }),
            Field::Context => self.context_answered(answer),
            Field::WaitingFor if answer.is_empty() => {
                say("Say who or what the task is waiting for")
            }
            Field::Title | Field::ProjectTitle | Field::NextAction if answer.is_empty() => {
                say("The title cannot be empty")
            }
            Field::Title if answer == self.of.read().title => say("Unchanged"),
            Field::WaitingFor | Field::Title | Field::PageTitle | Field::ProjectTitle => {
                self.advance_with(|this| this.first = Some(answer.to_owned()))
            }
            Field::ProjectOutcome => {
                self.advance_with(|this| this.outcome = Some(answer.to_owned()))
            }
            Field::Tags | Field::NextAction => {
                self.advance_with(|this| this.second = Some(answer.to_owned()))
            }
            Field::Date | Field::Ends | Field::Review => self.date_answered(&asked, answer),
            Field::Repeat => self.repeat_answered(answer),
            // A question is answered by `y`, which `confirmed` takes, or `n`, `declined`.
            Field::Create(_) | Field::Drop | Field::StopRepeating | Field::SetReview => cancelled(),
        }
    }

    /// Takes `answer` to the project's prompt: one of the candidates, none, or a new project's
    /// name, which asks whether to make it.
    fn project_answered(&mut self, answer: &str, required: bool) -> Next {
        let target = match self.offered(answer) {
            Some(Some((id, title))) => Target::Existing { id, title },
            Some(None) => Target::None,
            None if !required && answer.is_empty() => Target::None,
            None if answer.is_empty() => return say("A project is required"),
            None => {
                let question = format!("Create project \"{answer}\"?");
                return self.ask(Field::Create(answer.to_owned()), Ask::YesNo(question));
            }
        };
        self.advance_with(|this| this.project = Some(target))
    }

    fn context_answered(&mut self, answer: &str) -> Next {
        let change = match self.offered(answer) {
            Some(Some((id, _))) => changes::Context::Set(id),
            Some(None) => changes::Context::Clear,
            None if answer.is_empty() => changes::Context::Clear,
            None => return say("No such context"),
        };
        self.advance_with(|this| this.context = Some(change))
    }

    /// Sets what an answer gave with `set`, then goes on.
    fn advance_with(&mut self, set: impl FnOnce(&mut Self)) -> Next {
        set(self);
        self.advance()
    }

    /// Opens `ask` for `field`.
    fn ask(&mut self, field: Field, ask: Ask) -> Next {
        self.asked = Some(field);
        Next::Ask(ask)
    }

    /// Whether a context is still to ask: contexts are on and none was given.
    fn context_to_ask(&self) -> bool {
        self.context.is_none() && self.contexts.as_ref().is_some_and(|c| c.on)
    }

    /// The context the change sets: what was given, else nothing while contexts are off.
    fn context(&self) -> changes::Context {
        self.context.unwrap_or(changes::Context::Leave)
    }

    /// What to ask next, or the change once every answer is in.
    fn advance(&mut self) -> Next {
        let read = self.of.read().clone();
        let title = read.title.clone();
        match self.goal {
            Goal::ToNext { .. } | Goal::Later if self.project.is_none() => {
                let required = self.goal == Goal::Later;
                let ask = self.project_prompt(required);
                self.ask(Field::Project { required }, ask)
            }
            Goal::ToNext { .. } | Goal::ToProject | Goal::AddNext
                if self.context_to_ask() && self.ready_for_context() =>
            {
                let ask = self.context_prompt();
                self.ask(Field::Context, ask)
            }
            Goal::ToNext { start } => Next::Run(Change::ToNext {
                task: read,
                project: self.project.clone().unwrap_or(Target::None),
                context: self.context(),
                start,
            }),
            Goal::Later => Next::Run(Change::Later {
                task: read,
                project: self.project.clone().unwrap_or(Target::None),
            }),
            Goal::Waiting => match self.first.clone() {
                None => {
                    let default = match &self.of {
                        Of::Task { waiting_for, .. } => waiting_for.clone(),
                        Of::Project(_) => String::new(),
                    };
                    let ask = text("Waiting for: ", &default, "enghi-waiting-for");
                    self.ask(Field::WaitingFor, ask)
                }
                Some(who) => Next::Run(Change::Waiting { task: read, who }),
            },
            Goal::Rename => match (self.first.clone(), &self.of) {
                (None, _) => self.ask(Field::Title, text("Title: ", &title, "enghi-title")),
                (Some(title), Of::Task { .. }) => Next::Run(Change::Rename { task: read, title }),
                (Some(title), Of::Project(_)) => Next::Run(Change::ProjectRename {
                    project: read,
                    title,
                }),
            },
            Goal::Drop => self.drop_next(read),
            Goal::Schedule => self.schedule_next(),
            Goal::ProjectSomeday => self.someday_next(),
            Goal::File => self.file_next(read),
            Goal::ToProject => self.project_next(read),
            Goal::AddNext => match self.second.clone() {
                None => self.ask(
                    Field::NextAction,
                    text("Next action: ", "", "enghi-next-action"),
                ),
                Some(action) => Next::Run(Change::AddNext {
                    project: read,
                    action,
                    context: self.context(),
                }),
            },
        }
    }

    /// What `x` asks next: whether to drop it, then the change.
    fn drop_next(&mut self, read: Read) -> Next {
        let title = read.title.clone();
        match (self.first.is_some(), &self.of) {
            (false, Of::Task { .. }) => {
                let question = format!("Drop \"{title}\"?");
                self.ask(Field::Drop, Ask::YesNo(question))
            }
            (false, Of::Project(_)) => {
                let question = format!("Drop project \"{title}\"?");
                self.ask(Field::Drop, Ask::YesNo(question))
            }
            (true, Of::Task { .. }) => Next::Run(Change::Drop { task: read }),
            (true, Of::Project(_)) => Next::Run(Change::ProjectDrop { project: read }),
        }
    }

    /// What `f` asks next: the page's title, then its tags, then the change.
    fn file_next(&mut self, read: Read) -> Next {
        let title = read.title.clone();
        match (self.first.clone(), self.second.as_deref()) {
            (None, _) => {
                let ask = text("Page title: ", &title, "enghi-page-title");
                self.ask(Field::PageTitle, ask)
            }
            (Some(_), None) => {
                let ask = text("Tags (comma-separated, may be empty): ", "", "enghi-tags");
                self.ask(Field::Tags, ask)
            }
            (Some(page), Some(tags)) => Next::Run(Change::File {
                task: read,
                title: page,
                tags: tags_of(tags),
            }),
        }
    }

    /// What `p` asks next: the project's title and outcome, then the next action's words, then
    /// the change.
    fn project_next(&mut self, read: Read) -> Next {
        let title = read.title.clone();
        match (self.first.clone(), self.outcome.clone(), &self.second) {
            (None, _, _) => {
                let ask = text("Project title: ", &title, "enghi-project-title");
                self.ask(Field::ProjectTitle, ask)
            }
            (Some(_), None, _) => {
                let ask = text("Outcome (optional): ", "", "enghi-outcome");
                self.ask(Field::ProjectOutcome, ask)
            }
            (Some(_), Some(_), None) => {
                let ask = text("Next action: ", &title, "enghi-next-action");
                self.ask(Field::NextAction, ask)
            }
            (Some(project), Some(outcome), Some(action)) => Next::Run(Change::ToProject {
                task: read,
                title: project,
                outcome,
                action: action.clone(),
                context: self.context(),
            }),
        }
    }

    /// Whether the questions before a context are answered: a move's project, or a next
    /// action's words.
    fn ready_for_context(&self) -> bool {
        match self.goal {
            Goal::ToNext { .. } => self.project.is_some(),
            Goal::ToProject | Goal::AddNext => self.second.is_some(),
            _ => false,
        }
    }
}

fn text(label: &'static str, default: &str, history: &'static str) -> Ask {
    Ask::Text {
        label,
        default: default.to_owned(),
        history,
    }
}

fn say(said: &str) -> Next {
    Next::Say(said.to_owned())
}

fn cancelled() -> Next {
    say("Cancelled")
}

#[cfg(test)]
#[path = "asking_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "asking_costs.rs"]
mod costs;
