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

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oso_core::editor::TaskListAct;

use super::fetch::{self, Act};
use super::list::Lists;
use super::tasks::{Step, TaskList, Took};
use super::{At, Found, Kind, Work};
use crate::app::{App, UserEvent, Waker};
use crate::loopback::Transport;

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
        let list = self.enghi.list.as_mut()?;
        match list.key(act) {
            Step::Nothing => None,
            Step::Draw => {
                list.draw(&mut self.editor, now());
                None
            }
            Step::Send(kind) => Some(kind),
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

/// Opens `url`, a task's or a project's own address from enghi, with the system's opener if it
/// is `https`, its address kept out of the log; what that came to.
pub(super) fn open_url(url: &str) -> String {
    let child = oso_platform::process::open_link_unlogged(url, None);
    super::super::opener::opened(child, url)
}
