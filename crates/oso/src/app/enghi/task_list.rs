//! enghi's task list in the app (ADR 0191, E3): between the editor, where `tasks` keeps the
//! list and its float, and `oso-enghi`, which brings the lists and makes the changes.
//!
//! Must not depend on: how a frame is drawn.
//!
//! - A key's [`Step`] is carried out here: drawn at once, or sent to the thread.
//! - Lists the list holds no more go back to the thread to be freed: 7000 tasks' texts at most.
//! - While any job that brings lists is under way, whichever list asked, a change waits.
//! - What the list says outside its float goes to the echo area withheld from the agent
//!   channel, the dev socket, the log and `*Messages*`, as the float's text is (ADR 0193).
//! - An action that asks (E4) opens each of its prompts here, through the dispatcher, so that
//!   the answer runs `enghi-list-answer`, a question's `y` runs `enghi-list-confirmed` and its
//!   `n` `enghi-list-declined` (E5); each comes back as a request, taken only once that prompt
//!   closed.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oso_core::complete::Candidate;
use oso_core::editor::{CompletionStyle, TaskListAct};
use oso_core::minibuffer::Kind as PromptKind;

use super::api;
use super::asking::{Ask, Contexts};
use super::fetch::{self, Act};
use super::list::Lists;
use super::tasks::{Step, TaskList, Took};
use super::{At, Found, Kind, Work};
use crate::app::{App, UserEvent, Waker};
use crate::commands::enghi::{LIST_ANSWER, LIST_CONFIRMED, LIST_DECLINED};
use crate::loopback::Transport;

/// The most characters of a question shown: a title is at most 500.
const MAX_QUESTION: usize = 400;

impl App {
    /// What the task list's key `act` sends the thread, if anything, once it moved the list.
    pub(super) fn task_list_key(&mut self, act: TaskListAct) -> Option<Kind> {
        if act == TaskListAct::Open {
            // A second `C-c n p` before the lists came waits for them.
            if self.enghi.list.as_ref().is_some_and(|list| !list.opened()) {
                return None;
            }
            self.end_task_list();
            self.enghi.list = Some(TaskList::opening());
            return Some(Kind::Lists(None));
        }
        if act == TaskListAct::Confirmed {
            return self.task_list_answer(None);
        }
        if act == TaskListAct::Declined {
            let step = (self.enghi.list.as_mut()).and_then(|list| list.declined(&self.editor));
            let Some(step) = step else {
                self.editor
                    .message("No question of enghi's task list is open: its keys ask");
                return None;
            };
            return self.list_step(step);
        }
        let list = self.enghi.list.as_mut()?;
        let step = if list.asks(act) {
            let today = crate::commands::calendar::today(&self.editor, SystemTime::now());
            list.ask(act, &today.to_string())
        } else {
            list.key(act)
        };
        self.list_step(step)
    }

    /// The answer to the task list's prompt, `None` for `y` to its question: what it sends the
    /// thread, if anything. One that no action asked for is said so.
    pub(super) fn task_list_answer(&mut self, answer: Option<&str>) -> Option<Kind> {
        let step = self
            .enghi
            .list
            .as_mut()
            .and_then(|list| list.answer(&self.editor, answer));
        let Some(step) = step else {
            self.editor
                .message("No question of enghi's task list is open: its keys ask");
            return None;
        };
        self.list_step(step)
    }

    /// enghi's contexts came for the action asking, or why they did not.
    pub(super) fn task_list_contexts(&mut self, contexts: Result<Contexts, String>) {
        let Some(list) = self.enghi.list.as_mut() else {
            return;
        };
        // No prompt opens over a menu, keys in progress, input held or a macro (ADR 0072).
        let free = !self.dispatcher.menu_open()
            && !self.dispatcher.keys_in_progress()
            && !crate::dispatch::holds_input(&self.editor)
            && !self.dispatcher.replay_goes_on(&self.editor);
        let step = list.contexts_came(&self.editor, free, contexts);
        if let Some(kind) = self.list_step(step) {
            self.send_kind(kind);
        }
        self.task_list_drew();
    }

    /// Cancels the task list's action whose prompt closed with no answer.
    pub(super) fn cancel_unanswered_list(&mut self) {
        if let Some(list) = self.enghi.list.as_mut()
            && list.cancel_unanswered(&self.editor)
        {
            list.draw(&mut self.editor, now());
        }
    }

    /// Carries out `step` of the task list: drawn, or a prompt opened, here; a job given back
    /// to send.
    fn list_step(&mut self, step: Step) -> Option<Kind> {
        let list = self.enghi.list.as_mut()?;
        match step {
            Step::Nothing => None,
            Step::Draw => {
                list.draw(&mut self.editor, now());
                None
            }
            Step::Send(kind) => Some(kind),
            Step::Ask(ask) => {
                let prompt = self.open_list_prompt(ask);
                self.request_redraw();
                let step = self.enghi.list.as_mut()?.opened_prompt(prompt);
                self.list_step(step)
            }
        }
    }

    /// Opens `ask`, the task list's prompt or question: which opened, if one did.
    fn open_list_prompt(&mut self, ask: Ask) -> Option<oso_core::minibuffer::PromptId> {
        let editor = &mut self.editor;
        match ask {
            Ask::Text {
                label,
                default,
                history,
            } => self
                .dispatcher
                .read_for_host(editor, LIST_ANSWER, |editor| {
                    let kind = PromptKind::Text {
                        history: Some(history),
                    };
                    let prompt = editor.open_prompt(label, kind)?;
                    // It holds the default, `M-p` giving back an empty prompt.
                    if !default.is_empty() {
                        editor.offer_prompt_default(prompt, default);
                        let _ = editor.walk_history(false);
                    }
                    Ok(prompt)
                }),
            Ask::Pick {
                label,
                items,
                notes,
                takes_input,
                history,
            } => self
                .dispatcher
                .read_for_host(editor, LIST_ANSWER, |editor| {
                    let notes = notes.into_iter().chain(std::iter::repeat(String::new()));
                    let items: Arc<[Candidate]> = (items.into_iter().zip(notes))
                        .map(|(item, note)| Candidate::new(item, "", note))
                        .collect();
                    let style = CompletionStyle {
                        given_order: true,
                        takes_input,
                        ..CompletionStyle::default()
                    };
                    editor.open_completion_as(label, history, items, style)
                }),
            // The calendar opens on the row's day, else today (ADR 0193).
            Ask::Date { label, default } => {
                self.dispatcher
                    .read_for_host(editor, LIST_ANSWER, |editor| {
                        let today = crate::commands::calendar::today(editor, SystemTime::now());
                        editor.open_date_prompt(label, default.unwrap_or(today), today)
                    })
            }
            Ask::YesNo(question) => {
                if editor.prompt().is_some() {
                    return None;
                }
                let question = crate::commands::review::one_line(&question, MAX_QUESTION);
                // `n` runs its own command, an answer to some of the list's questions (E5).
                editor
                    .ask_with_no(question, LIST_CONFIRMED, LIST_DECLINED)
                    .ok()
            }
        }
    }

    /// Asks for a frame if the task list was written since the last time.
    pub(super) fn task_list_drew(&mut self) {
        if self.enghi.list.as_mut().is_some_and(TaskList::take_drew) {
            self.request_redraw();
        }
    }

    /// Ends the task list once its float closed, its lists freed off the UI thread.
    pub(super) fn settle_task_list(&mut self) {
        let open = match &mut self.enghi.list {
            Some(list) => list.settle(&mut self.editor, now()),
            None => return,
        };
        if !open {
            self.end_task_list();
        }
    }

    /// Ends the task list, if there is one, its lists freed off the UI thread. Its float, if
    /// it still shows, closes, and its buffer goes.
    fn end_task_list(&mut self) {
        let Some(mut list) = self.enghi.list.take() else {
            return;
        };
        if list.settle(&mut self.editor, now()) {
            self.editor.close_buffer_float();
            list.settle(&mut self.editor, now());
        }
        if let Some(lists) = list.take_lists() {
            self.send_work(Work::Free(lists));
        }
    }

    /// Takes the lists a job brought, or says why they did not come, and what a change before
    /// them came to; those the list holds no more are freed off the UI thread.
    pub(super) fn task_lists_done(
        &mut self,
        lists: Result<Box<Lists>, String>,
        said: Option<String>,
    ) {
        self.enghi.lists_under_way = self.enghi.lists_under_way.saturating_sub(1);
        self.task_lists_came(lists, said);
        if self.enghi.lists_under_way > 0
            && let Some(list) = &mut self.enghi.list
        {
            list.hold();
        }
        if let Some(list) = &mut self.enghi.list {
            list.take_drew();
        }
    }

    fn task_lists_came(&mut self, lists: Result<Box<Lists>, String>, said: Option<String>) {
        let Some(list) = &mut self.enghi.list else {
            if let Ok(lists) = lists {
                self.send_work(Work::Free(lists));
            }
            if let Some(said) = said {
                self.editor.echo_withheld_text(said);
            }
            return;
        };
        let lists = lists.map(|lists| *lists);
        match list.took(&mut self.editor, lists, said, now()) {
            Took::Shown => {}
            Took::Kept(old) => self.send_work(Work::Free(old)),
            Took::Failed(why) => {
                self.enghi.list = None;
                self.editor.echo_withheld_text(why);
            }
            Took::Refused(why, lists) => {
                self.enghi.list = None;
                self.editor.echo_withheld_text(why);
                self.send_work(Work::Free(lists));
            }
            Took::Closed(lists) => {
                self.enghi.list = None;
                self.send_work(Work::Free(lists));
            }
        }
    }

    /// What an action of the task list came to: in its result line while it shows, else in
    /// the echo area.
    pub(super) fn task_list_said(&mut self, said: String) {
        let echo = match &mut self.enghi.list {
            Some(list) => list.said(&mut self.editor, said, now()),
            None => Some(said),
        };
        if let Some(said) = echo {
            self.editor.echo_withheld_text(said);
        }
        if let Some(list) = &mut self.enghi.list {
            list.take_drew();
        }
    }
}

/// Seconds since 1970 in UTC, which a task's age in the task list is counted to.
fn now() -> i64 {
    let since = (SystemTime::now().duration_since(UNIX_EPOCH)).unwrap_or(Duration::ZERO);
    i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
}

/// Makes the change `act`, if any, then brings the task list's lists, from enghi as `at` says.
/// What the change came to is told through `waker`, if given, as soon as it is known, as the
/// eight calls of the lists take a while after it.
pub(super) fn lists(
    transport: &mut dyn Transport,
    at: &At,
    act: Option<&Act>,
    waker: Option<&Waker>,
) -> Found {
    let (port, timeout) = (at.port, at.timeout);
    let said = act.map(|act| fetch::act(transport, port, timeout, act));
    if let (Some(said), Some(waker)) = (&said, waker) {
        let _ = waker.send(UserEvent::Enghi(super::Done(Found::ListSaid(said.clone()))));
    }
    let lists = fetch::fetch(transport, port, timeout)
        .map(Box::new)
        .map_err(|problem| problem.said(port));
    Found::Lists { lists, said }
}

/// Asks enghi on `at` whether contexts are on, and which there are if they are.
///
/// # Errors
///
/// Why they did not come, as the list's result line says it.
pub(super) fn contexts(transport: &mut dyn Transport, at: &At) -> Result<Contexts, String> {
    let (port, timeout) = (at.port, at.timeout);
    let said = |problem: api::Problem| problem.said(port);
    let settings = super::call(transport, port, timeout, &api::Call::Settings)
        .and_then(|value| api::settings(&value))
        .map_err(said)?;
    if !settings.contexts {
        return Ok(Contexts::default());
    }
    let list = super::call(transport, port, timeout, &api::Call::Contexts)
        .and_then(|value| api::contexts(&value))
        .map_err(said)?;
    Ok(Contexts { on: true, list })
}

/// Opens `url`, a task's or a project's own address from enghi, with the system's opener if it
/// is `https`, its address kept out of the log; what that came to.
pub(super) fn open_url(url: &str) -> String {
    let child = oso_platform::process::open_link_unlogged(url, None);
    super::super::opener::opened(child, url)
}
