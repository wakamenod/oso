//! enghi's task list in the editor (ADR 0191, E3; ADR 0193): `*enghi*` in a float at the
//! completion float's place, what each of its keys asks, and the lists the thread brings back.
//!
//! Must not depend on: processes or the thread; a key gives a [`Step`] the host carries out.
//!
//! - The host keeps the lists and the view; `*enghi*` shows only what `draw` writes of them,
//!   drawn again on each key, as the float's size changes, and as lists come back.
//! - A change (a task's `m`, `d`, `S`) goes to the thread with what the row was read at, and the lists
//!   come back after it, the row kept. While one is under way another waits, as the rows are
//!   not yet what enghi holds; moving does not wait.
//! - `o` hands the row's own address to the opener, which opens only an `https` one; `RET`
//!   opens its page of enghi's, through `Route`. Neither changes anything.
//! - The float hides behind a prompt, a question, isearch or a menu, and comes back as it was
//!   (ADR 0193): lists that come meanwhile are written, and the cursor goes back to the chosen
//!   row once it shows.
//! - Once the float closes, the list ends and its buffer goes; lists that come later are freed.
//! - An action that asks (E4: `n l w t x f p .` and a project's `a t x`; E5: `s` and a
//!   project's `m`) walks `asking`'s chain:
//!   each [`Step::Ask`] is a prompt the host opens, whose answer comes back here once the prompt
//!   closed. One that closes with no answer cancels it; the change goes once every answer is in,
//!   with what the row was read at as its key was pressed. While one asks another waits.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{Editor, TaskListAct};
use oso_core::frame::FloatPlace;
use oso_core::minibuffer::PromptId;
use oso_core::selection::SelectionSet;
use oso_core::syntax::{Highlight, Highlights};

use super::Kind;
use super::api::{Project, Task};
use super::asking::{Ask, Asking, Contexts, Next};
use super::draw::{self, Drawn, Look, Size};
use super::fetch::Act;
use super::list::{Chosen, Lists, View};
use super::route::Route;

/// The float's buffer.
pub const BUFFER: &str = "*enghi*";

/// The float's rows: the result, tab and scroll lines, 15 task rows, the rule and the key table
/// (the author's choice, ADR 0193), whose `Move to` column is six keys with `s` (E5).
const ROWS: usize = 29;

/// The size drawn at while the float's own is not known: it is hidden, or not open yet.
const UNKNOWN: Size = Size {
    columns: 80,
    rows: ROWS,
};

/// What a key asks of the host.
#[derive(PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// Draw the list again.
    Draw,
    /// Send this job to the thread.
    Send(Kind),
    /// Open this prompt, and say which opened ([`TaskList::opened_prompt`]).
    Ask(Ask),
}

impl std::fmt::Debug for Step {
    /// Never what a job carries: a title, a line or an address.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Nothing => "Nothing",
            Self::Draw => "Draw",
            Self::Send(_) => "Send(..)",
            Self::Ask(_) => "Ask(..)",
        })
    }
}

/// What lists that came back came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Took {
    /// They show, or why they did not come shows in the list.
    Shown,
    /// They show, in place of these, which the host frees off the UI thread.
    Kept(Box<Lists>),
    /// The list did not open: the echo area says why.
    Failed(String),
    /// The float would not open, for this reason: the echo area says it, and the lists are to
    /// free.
    Refused(String, Box<Lists>),
    /// The list closed meanwhile: these are to free.
    Closed(Box<Lists>),
}

/// The task list, from the key that opened it until its float closes.
#[derive(Debug, Default)]
pub struct TaskList {
    /// `*enghi*`, once the float opened.
    buffer: Option<BufferId>,
    lists: Option<Lists>,
    view: View,
    /// A job that brings lists is under way.
    busy: bool,
    /// The float closed.
    closed: bool,
    /// What was written last, at what size.
    drawn: Option<(Size, Drawn)>,
    /// It was written since the host last asked.
    drew: bool,
    /// The action asking, between its key and its change (E4).
    asking: Option<Asking>,
    /// The prompt it opened last, whose answer it waits for.
    asked: Option<PromptId>,
    /// enghi's contexts, once an action asked them; `g` forgets them.
    contexts: Option<Contexts>,
}

impl TaskList {
    /// A list whose lists were asked for, which opens once they come.
    pub fn opening() -> Self {
        Self {
            busy: true,
            ..Self::default()
        }
    }

    /// Holds back changes until the next lists come: another job that brings lists is still
    /// under way.
    pub fn hold(&mut self) {
        self.busy = true;
    }

    /// Whether its float opened.
    pub fn opened(&self) -> bool {
        self.buffer.is_some()
    }

    /// What its result line says.
    #[cfg(test)]
    pub fn view_last(&self) -> Option<&str> {
        self.view.last.as_deref()
    }

    /// Whether it was written since the last time this was asked, so that a frame is drawn.
    pub fn take_drew(&mut self) -> bool {
        std::mem::take(&mut self.drew)
    }

    /// Its lists, for the host to free off the UI thread.
    pub fn take_lists(&mut self) -> Option<Box<Lists>> {
        self.lists.take().map(Box::new)
    }

    /// What the key `act` asks, its view moved already.
    pub fn key(&mut self, act: TaskListAct) -> Step {
        let Some(lists) = &self.lists else {
            return Step::Nothing;
        };
        match act {
            TaskListAct::Open => return Step::Nothing,
            TaskListAct::Down => self.view.down(lists),
            TaskListAct::Up => self.view.up(lists),
            TaskListAct::NextList => self.view.turn(lists, false),
            TaskListAct::PreviousList => self.view.turn(lists, true),
            TaskListAct::Reload if self.busy => return Step::Nothing,
            // While an action asks enghi before its first prompt, nothing else acts on the row.
            TaskListAct::Reload if self.asking.is_some() => return self.wait_asking(),
            TaskListAct::Reload => {
                self.busy = true;
                self.view.last = None;
                // Contexts are asked again, as `g` asks for everything again.
                self.contexts = None;
                return Step::Send(Kind::Lists(None));
            }
            _ if self.asking.is_some() => return self.wait_asking(),
            _ => return self.act(act),
        }
        self.view.last = None;
        Step::Draw
    }

    /// What `act`, an action on the chosen row, asks.
    fn act(&mut self, act: TaskListAct) -> Step {
        let Some(chosen) = self
            .lists
            .as_ref()
            .and_then(|lists| self.view.chosen(lists))
        else {
            return Step::Nothing;
        };
        let change = match (act, chosen) {
            (TaskListAct::OpenPage, Chosen::Task(task)) => {
                return Step::Send(Kind::ListOpen(Route::Task(task.id)));
            }
            (TaskListAct::OpenPage, Chosen::Project(project)) => {
                return Step::Send(Kind::ListOpen(Route::Project(project.id)));
            }
            (TaskListAct::OpenUrl, chosen) => {
                let (url, of) = match chosen {
                    Chosen::Task(task) => (&task.url, "task"),
                    Chosen::Project(project) => (&project.url, "project"),
                };
                if url.is_empty() {
                    return self.say(format!("No URL on this {of}"));
                }
                return Step::Send(Kind::ListUrl(url.clone()));
            }
            (TaskListAct::Skip, Chosen::Project(_)) => {
                return self.say("That key acts on tasks, not projects".to_owned());
            }
            (TaskListAct::Skip, Chosen::Task(task)) if task.recurrence.is_empty() => {
                return self.say("Not a recurring task".to_owned());
            }
            // A change carries the version read; with none, enghi could not tell it stale.
            (TaskListAct::Someday, Chosen::Task(Task { version: 0, .. }))
            | (TaskListAct::Done, Chosen::Project(Project { version: 0, .. })) => {
                return self.say("enghi gave no version for it, so it is left alone".to_owned());
            }
            (TaskListAct::Someday, Chosen::Task(task)) => Act::Someday {
                id: task.id,
                version: task.version,
                title: task.title.clone(),
            },
            (TaskListAct::Skip, Chosen::Task(task)) => Act::Skip {
                id: task.id,
                title: task.title.clone(),
            },
            (TaskListAct::Done, Chosen::Task(task)) => Act::Done {
                id: task.id,
                title: task.title.clone(),
            },
            (TaskListAct::Done, Chosen::Project(project)) => Act::ProjectDone {
                id: project.id,
                version: project.version,
                title: project.title.clone(),
            },
            _ => return Step::Nothing,
        };
        if self.busy {
            return self.say("Wait: the last change is still under way".to_owned());
        }
        self.busy = true;
        Step::Send(Kind::Lists(Some(change)))
    }

    /// Whether `act` asks before it changes the chosen row ([`super::asking::asks`]).
    pub fn asks(&self, act: TaskListAct) -> bool {
        (self.lists.as_ref())
            .and_then(|lists| self.view.chosen(lists))
            .is_some_and(|chosen| super::asking::asks(act, chosen))
    }

    /// What `act`, an action that asks, starts on the chosen row, `today` being the host's day,
    /// `YYYY-MM-DD`.
    pub fn ask(&mut self, act: TaskListAct, today: &str) -> Step {
        let Some(lists) = &self.lists else {
            return Step::Nothing;
        };
        let Some(chosen) = self.view.chosen(lists) else {
            return Step::Nothing;
        };
        if self.asking.is_some() {
            return self.wait_asking();
        }
        if self.busy {
            return self.say("Wait: the last change is still under way".to_owned());
        }
        let (asking, next) = Asking::start(act, chosen, &lists.projects, today);
        self.asking = asking;
        self.next(next)
    }

    /// The prompt the last [`Step::Ask`] opened, or none if it could not: the action stops.
    pub fn opened_prompt(&mut self, prompt: Option<PromptId>) -> Step {
        if prompt.is_none() {
            self.asking = None;
            return self.say("Cannot ask now: a prompt is open, or too many".to_owned());
        }
        self.asked = prompt;
        Step::Nothing
    }

    /// The answer to the prompt the action opened last, `None` for `y` to its question, now
    /// that it closed; `None` back if no action waits for one, or its prompt is still open,
    /// as an answer then is not to it.
    pub fn answer(&mut self, editor: &Editor, answer: Option<&str>) -> Option<Step> {
        self.reply(editor, |asking| match answer {
            Some(text) => asking.answered(text),
            None => asking.confirmed(),
        })
    }

    /// `n` to the question the action opened last, now that it closed: an answer to a repeat's
    /// end or a review date, else the end of the action (E5); `None` back as [`Self::answer`].
    pub fn declined(&mut self, editor: &Editor) -> Option<Step> {
        self.reply(editor, Asking::declined)
    }

    /// What `reply` makes of the action's answer, once the prompt it opened last closed.
    fn reply(&mut self, editor: &Editor, reply: impl FnOnce(&mut Asking) -> Next) -> Option<Step> {
        let prompt = self.asked?;
        if editor.prompts().iter().any(|open| open.id() == prompt) {
            return None;
        }
        let asking = self.asking.as_mut()?;
        self.asked = None;
        let next = reply(asking);
        Some(self.next(next))
    }

    /// enghi's contexts came for the action asking, or why they did not. Its first prompt opens
    /// only while the float shows and takes the keys, as no prompt opens from a background
    /// event over what the person does now (ADR 0072); else the action is cancelled.
    /// `free` is the host's word that nothing else takes the keys: no menu, no keys in
    /// progress, no input held.
    pub fn contexts_came(
        &mut self,
        editor: &Editor,
        free: bool,
        contexts: Result<Contexts, String>,
    ) -> Step {
        if self.asking.is_none() || self.asked.is_some() {
            return Step::Nothing;
        }
        if !free || !self.takes_keys(editor) {
            self.asking = None;
            return self.say("Cancelled: the list was left while it asked enghi".to_owned());
        }
        if let Ok(came) = &contexts {
            self.contexts = Some(came.clone());
        }
        let Some(asking) = &mut self.asking else {
            return Step::Nothing;
        };
        let next = asking.contexts_came(contexts);
        self.next(next)
    }

    /// Whether the float shows, selected, with no prompt, search, jump or replace in it.
    fn takes_keys(&self, editor: &Editor) -> bool {
        let Some(buffer) = self.buffer else {
            return false;
        };
        float_size(editor, buffer).is_some()
            && editor.window().buffer() == buffer
            && editor.prompt().is_none()
            && editor.isearch().is_none()
            && editor.jump().is_none()
            && editor.replace().is_none()
    }

    /// Cancels the action whose prompt closed with no answer: true if one was, to draw.
    pub fn cancel_unanswered(&mut self, editor: &Editor) -> bool {
        let Some(prompt) = self.asked else {
            return false;
        };
        if editor.prompts().iter().any(|open| open.id() == prompt) {
            return false;
        }
        self.asked = None;
        self.asking = None;
        self.view.last = Some("Cancelled".to_owned());
        true
    }

    /// Says that the action asking holds the other keys back.
    fn wait_asking(&mut self) -> Step {
        self.say("Wait: the last action is still asking".to_owned())
    }

    /// What `next`, from the action asking, asks of the host: enghi's contexts are asked once
    /// for the list, and again after `g`.
    fn next(&mut self, next: Next) -> Step {
        match next {
            Next::Ask(ask) => Step::Ask(ask),
            Next::Contexts => match (self.contexts.clone(), &mut self.asking) {
                (Some(contexts), Some(asking)) => {
                    let next = asking.contexts_came(Ok(contexts));
                    self.next(next)
                }
                _ => Step::Send(Kind::ListContexts),
            },
            Next::Run(change) => {
                self.asking = None;
                if self.busy {
                    return self.say("Wait: the last change is still under way".to_owned());
                }
                self.busy = true;
                self.view.last = None;
                Step::Send(Kind::Lists(Some(Act::Asked(change))))
            }
            Next::Say(said) => {
                self.asking = None;
                self.say(said)
            }
        }
    }

    /// Puts `said` in the result line.
    fn say(&mut self, said: String) -> Step {
        self.view.last = Some(said);
        Step::Draw
    }

    /// Puts `said`, what an action came to, in the result line and draws it, if the list shows;
    /// else gives it back for the echo area.
    pub fn said(&mut self, editor: &mut Editor, said: String, now: i64) -> Option<String> {
        if !self.opened() || self.closed {
            return Some(said);
        }
        self.view.last = Some(said);
        self.draw(editor, now);
        None
    }

    /// Takes `lists`, or why they did not come, after `said`, what a change before them came
    /// to: the float opens with the first, and each after keeps the chosen rows.
    pub fn took(
        &mut self,
        editor: &mut Editor,
        lists: Result<Lists, String>,
        said: Option<String>,
        now: i64,
    ) -> Took {
        self.busy = false;
        let lists = match lists {
            Ok(lists) if self.closed => return Took::Closed(Box::new(lists)),
            Ok(lists) => lists,
            Err(why) if !self.opened() => return Took::Failed(why),
            Err(why) => {
                let line = match said {
                    Some(said) => format!("{said}  {why}"),
                    None => why,
                };
                self.view.last = Some(line);
                self.draw(editor, now);
                return Took::Shown;
            }
        };
        if self.buffer.is_none() {
            let buffer = editor.add_internal_buffer(BUFFER, Mode::Enghi);
            let place = FloatPlace::CompletionPlace { rows: ROWS };
            if let Err(why) = editor.open_buffer_float(buffer, place) {
                let _ = editor.remove_internal_buffer(buffer);
                return Took::Refused(why.to_string(), Box::new(lists));
            }
            self.buffer = Some(buffer);
        }
        match &self.lists {
            None => self.view = View::new(&lists),
            Some(old) => self.view.carry(old, &lists),
        }
        self.view.last = said;
        let old = self.lists.replace(lists);
        self.draw(editor, now);
        old.map_or(Took::Shown, |old| Took::Kept(Box::new(old)))
    }

    /// Writes the list into `*enghi*` at the float's size, a task's age as of `now`, unless it
    /// is what was written last; the cursor goes to the chosen row if the float shows.
    pub fn draw(&mut self, editor: &mut Editor, now: i64) {
        let (Some(buffer), Some(lists)) = (self.buffer, &self.lists) else {
            return;
        };
        let size = float_size(editor, buffer)
            .or(self.drawn.as_ref().map(|(size, _)| *size))
            .unwrap_or(UNKNOWN);
        let drawn = draw::draw(lists, &self.view, size, now);
        let same = (self.drawn.as_ref()).is_some_and(|(at, was)| *at == size && *was == drawn);
        if !same {
            write(editor, buffer, &drawn);
            self.drew = true;
        }
        place_cursor(editor, buffer, drawn.cursor);
        self.drawn = Some((size, drawn));
    }

    /// Brings the list in step with its float after an event: false once the float closed, its
    /// buffer gone. A float of another size is drawn again to fit, and its cursor goes back to
    /// the chosen row.
    pub fn settle(&mut self, editor: &mut Editor, now: i64) -> bool {
        let Some(buffer) = self.buffer else {
            return !self.closed;
        };
        if self.closed {
            return false;
        }
        if editor.buffer_float() != Some(buffer) {
            self.closed = true;
            let _ = editor.remove_internal_buffer(buffer);
            return false;
        }
        let size = float_size(editor, buffer);
        let drawn_at = self.drawn.as_ref().map(|(size, _)| *size);
        if size.is_some() && size != drawn_at {
            self.draw(editor, now);
        } else if let Some((_, drawn)) = &self.drawn {
            place_cursor(editor, buffer, drawn.cursor);
        }
        true
    }
}

/// The float's text area while it shows `buffer`.
fn float_size(editor: &Editor, buffer: BufferId) -> Option<Size> {
    if editor.buffer_float() != Some(buffer) {
        return None;
    }
    let regions = editor.buffer_float_layout()?;
    Some(Size {
        columns: regions.inner.columns,
        rows: regions.inner.rows,
    })
}

/// Puts the cursor at `at` while the float shows `buffer` and is selected.
fn place_cursor(editor: &mut Editor, buffer: BufferId, at: usize) {
    if editor.buffer_float_layout().is_none() || editor.window().buffer() != buffer {
        return;
    }
    if editor.window().selections.primary().cursor == at {
        return;
    }
    editor.current_mut().0.selections = SelectionSet::new(at);
    editor.follow_cursor();
}

/// Writes `drawn` into `buffer`, with its looks.
fn write(editor: &mut Editor, buffer: BufferId, drawn: &Drawn) {
    editor.set_internal_text(buffer, &drawn.text);
    let mut highlights = Highlights::new(drawn.text.len());
    for (range, look) in &drawn.looks {
        highlights.replace(range.clone(), [(range.len(), Some(highlight(*look)))]);
    }
    let _ = editor.set_internal_highlights(buffer, highlights);
}

/// What `look` is drawn as: the chosen row as a completion's chosen candidate, the rest in the
/// faces of `*Spaces*` and of a card's keys.
fn highlight(look: Look) -> Highlight {
    match look {
        Look::Current => Highlight::EnghiCurrent,
        Look::Quiet => Highlight::SessionQuiet,
        Look::Strong => Highlight::SessionStrong,
        Look::Heading => Highlight::SessionHeading,
        Look::Key => Highlight::CardKey,
        Look::Alert => Highlight::SessionAlert,
        Look::Working => Highlight::SessionWorking,
    }
}

#[cfg(test)]
#[path = "tasks_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "tasks_dates_tests.rs"]
mod dates_tests;
