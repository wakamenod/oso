//! enghi in the app (ADR 0191): carrying out what its commands ask on a thread of its own,
//! `oso-enghi`, which calls enghi through curl (`crate::loopback`) and opens its pages.
//!
//! Must not depend on: how a frame is drawn.
//!
//! - enghi is set up when `[enghi] url` is: until then its commands are hidden (`App::
//!   refresh_hidden`) and nothing here runs.
//! - The thread runs one job at a time, in order, and answers through a [`UserEvent`]. Each
//!   job carries the `[enghi]` in force when it was asked, so a reload meanwhile does not move
//!   a call under way.
//! - What enghi answers is written out (`api`) before the echo area shows it, and never
//!   reaches the log, which records only a call's route and status.
//! - A page opens through `open_loopback_link`, from the port and a path oso builds
//!   (`route`), the one `http` address oso opens.

mod api;
mod draw;
mod fetch;
mod list;
mod route;
mod tasks;

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oso_core::editor::{EnghiRequest, TaskListAct};

use api::Call;
use list::Lists;
use route::Route;
use tasks::{Step, TaskList, Took};

use super::{App, UserEvent, Waker};
use crate::loopback::{Curl, Port, Transport};

/// enghi's state in the app.
#[derive(Default)]
pub(super) struct Enghi {
    /// The thread's work, once some was sent.
    jobs: Option<mpsc::Sender<Work>>,
    /// The task list, from `C-c n p` until its float closes (ADR 0191, E3).
    list: Option<TaskList>,
    /// Jobs that bring lists still under way, whichever list asked: until none is, a change
    /// waits, as the rows shown may not be what enghi holds.
    lists_under_way: usize,
}

/// What the thread is sent.
enum Work {
    Job(Job),
    /// Lists the task list holds no more, freed there rather than on the UI thread: 7000 tasks'
    /// texts at most.
    Free(Box<Lists>),
}

/// What the thread is asked, with the `[enghi]` in force then.
struct Job {
    kind: Kind,
    port: Port,
    curl: PathBuf,
    timeout: Duration,
}

/// What a job does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// Say whether enghi runs, and its version.
    Status,
    /// Open a page of enghi's.
    Open(Route),
    /// Make a change, if any, then bring the task list's lists.
    Lists(Option<fetch::Act>),
    /// Open a task's or a project's page of enghi's, for the task list's result line.
    ListOpen(Route),
    /// Open a task's or a project's own address, for the task list's result line.
    ListUrl(String),
}

/// What the thread found.
#[derive(Debug)]
pub enum Done {
    /// To say in the echo area.
    Said(String),
    /// The task list's lists, or why they did not come, and what a change before them came
    /// to.
    Lists {
        lists: Result<Box<Lists>, String>,
        said: Option<String>,
    },
    /// What an action of the task list came to, for its result line.
    ListSaid(String),
}

impl App {
    /// Carries out what commands asked of enghi since the last event, once the task list is in
    /// step with its float.
    pub(super) fn sync_enghi(&mut self) {
        self.settle_task_list();
        for request in self.editor.take_enghi_requests() {
            let settings = self.configuration.enghi();
            let (port, curl, timeout) = (settings.port(), settings.curl(), settings.timeout());
            let Some(port) = port else {
                // Hidden until set up, so only a request made as `[enghi] url` went away.
                self.editor
                    .message("enghi is not set up: [enghi] url names where it runs");
                continue;
            };
            let kind = match request {
                EnghiRequest::Status => Kind::Status,
                EnghiRequest::BrowseGtd => Kind::Open(Route::Gtd),
                EnghiRequest::TaskList(act) => match self.task_list_key(act) {
                    Some(kind) => kind,
                    None => continue,
                },
            };
            if matches!(kind, Kind::Lists(_)) {
                self.enghi.lists_under_way += 1;
            }
            let job = Job {
                kind,
                port,
                curl,
                timeout,
            };
            self.send_enghi(Work::Job(job));
        }
        if self.enghi.list.as_mut().is_some_and(TaskList::take_drew) {
            self.request_redraw();
        }
    }

    /// What the task list's key `act` sends the thread, if anything, once it moved the list.
    fn task_list_key(&mut self, act: TaskListAct) -> Option<Kind> {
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

    /// Ends the task list once its float closed, its lists freed off the UI thread.
    fn settle_task_list(&mut self) {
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
            self.send_enghi(Work::Free(lists));
        }
    }

    /// Carries out what the thread found. What enghi said is never logged: it is the person's
    /// data, and a page's address holds its ids (ADR 0191). What the task list says outside its
    /// float, which the agent channel does not read, is withheld from the channel too, and
    /// stays out of `*Messages*`.
    pub(super) fn enghi_done(&mut self, done: Done) {
        match done {
            Done::Said(said) => self.editor.message_unlogged(said),
            Done::Lists { lists, said } => {
                self.enghi.lists_under_way = self.enghi.lists_under_way.saturating_sub(1);
                self.task_lists_came(lists, said);
                if self.enghi.lists_under_way > 0
                    && let Some(list) = &mut self.enghi.list
                {
                    list.hold();
                }
            }
            Done::ListSaid(said) => {
                let echo = match &mut self.enghi.list {
                    Some(list) => list.said(&mut self.editor, said, now()),
                    None => Some(said),
                };
                if let Some(said) = echo {
                    self.editor.echo_withheld_text(said);
                }
            }
        }
        if let Some(list) = &mut self.enghi.list {
            list.take_drew();
        }
        self.request_redraw();
    }

    /// Takes the task list's `lists`, or says why they did not come; those it holds no more
    /// are freed off the UI thread.
    fn task_lists_came(&mut self, lists: Result<Box<Lists>, String>, said: Option<String>) {
        let Some(list) = &mut self.enghi.list else {
            if let Ok(lists) = lists {
                self.send_enghi(Work::Free(lists));
            }
            if let Some(said) = said {
                self.editor.echo_withheld_text(said);
            }
            return;
        };
        let lists = lists.map(|lists| *lists);
        match list.took(&mut self.editor, lists, said, now()) {
            Took::Shown => {}
            Took::Kept(old) => self.send_enghi(Work::Free(old)),
            Took::Failed(why) => {
                self.enghi.list = None;
                self.editor.echo_withheld_text(why);
            }
            Took::Refused(why, lists) => {
                self.enghi.list = None;
                self.editor.echo_withheld_text(why);
                self.send_enghi(Work::Free(lists));
            }
            Took::Closed(lists) => {
                self.enghi.list = None;
                self.send_enghi(Work::Free(lists));
            }
        }
    }

    /// Sends `work` to the thread, starting it if it is not there.
    fn send_enghi(&mut self, work: Work) {
        let work = match &self.enghi.jobs {
            Some(jobs) => match jobs.send(work) {
                Ok(()) => return,
                Err(mpsc::SendError(work)) => work,
            },
            None => work,
        };
        // Lists to free need no thread of their own.
        if matches!(work, Work::Free(_)) {
            return;
        }
        let (jobs, taken) = mpsc::channel();
        let waker = self.waker.clone();
        let started = thread::Builder::new()
            .name("oso-enghi".into())
            .spawn(move || work_on(&taken, &waker));
        if let Err(e) = started {
            log::error!("cannot start enghi's thread: {e}");
            if matches!(
                &work,
                Work::Job(Job {
                    kind: Kind::Lists(_),
                    ..
                })
            ) {
                self.enghi.lists_under_way = self.enghi.lists_under_way.saturating_sub(1);
            }
            return self.editor.message("enghi could not start its thread");
        }
        let _ = jobs.send(work);
        self.enghi.jobs = Some(jobs);
    }
}

/// Seconds since 1970 in UTC, which a task's age in the task list is counted to.
fn now() -> i64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
}

/// The thread: each job in turn, until the app drops its end.
fn work_on(jobs: &mpsc::Receiver<Work>, waker: &Waker) {
    for work in jobs {
        let job = match work {
            Work::Job(job) => job,
            // Lists to free are dropped here.
            Work::Free(lists) => {
                drop(lists);
                continue;
            }
        };
        let done = match &job.kind {
            Kind::Status => Done::Said(match Curl::at(&job.curl, "[enghi] curl") {
                Ok(mut curl) => status(&mut curl, job.port, job.timeout),
                Err(e) => e,
            }),
            Kind::Open(route) => Done::Said(open(job.port, route)),
            Kind::Lists(act) => match Curl::at(&job.curl, "[enghi] curl") {
                Ok(mut curl) => lists(&mut curl, &job, act.as_ref(), waker),
                Err(e) => Done::Lists {
                    lists: Err(e),
                    said: None,
                },
            },
            Kind::ListOpen(route) => Done::ListSaid(open(job.port, route)),
            Kind::ListUrl(url) => Done::ListSaid(open_url(url)),
        };
        if !waker.send(UserEvent::Enghi(done)) {
            return;
        }
    }
}

/// Makes the change `act`, if any, then brings the task list's lists, from enghi as `job` says.
/// What the change came to is told through `waker` as soon as it is known, as the eight calls
/// of the lists take a while after it.
fn lists(
    transport: &mut dyn Transport,
    job: &Job,
    act: Option<&fetch::Act>,
    waker: &Waker,
) -> Done {
    let (port, timeout) = (job.port, job.timeout);
    let said = act.map(|act| fetch::act(transport, port, timeout, act));
    if let Some(said) = &said {
        let _ = waker.send(UserEvent::Enghi(Done::ListSaid(said.clone())));
    }
    let lists = fetch::fetch(transport, port, timeout)
        .map(Box::new)
        .map_err(|problem| problem.said(port));
    Done::Lists { lists, said }
}

/// Makes `call` to enghi on `port` through `transport`, within `timeout`, and logs its route
/// and status, nothing of what it carried or what came back.
fn call(
    transport: &mut dyn Transport,
    port: Port,
    timeout: Duration,
    call: &Call,
) -> Result<serde_json::Value, api::Problem> {
    let Some(request) = call.request(timeout) else {
        return Err(api::Problem::Curl("a call oso does not make".to_owned()));
    };
    let result = transport.call(port, None, &request);
    match &result {
        Ok(answer) => log::info!("enghi: {} answered {}", call.route(), answer.status),
        Err(failure) => log::info!("enghi: {} failed: {}", call.route(), failure_name(failure)),
    }
    api::read(result)
}

/// A failure's name for the log: what curl's run came to, with no text of a service's.
fn failure_name(failure: &crate::loopback::Failure) -> &'static str {
    use crate::loopback::Failure;
    match failure {
        Failure::NotRunning => "not running",
        Failure::NoAnswer => "no answer",
        Failure::Hung => "no reply",
        Failure::TooLarge => "too large",
        Failure::Curl(_) => "curl",
    }
}

/// Whether enghi runs on `port`, and its version, as the echo area says it.
fn status(transport: &mut dyn Transport, port: Port, timeout: Duration) -> String {
    let at = format!("127.0.0.1:{}", port.get());
    match call(transport, port, timeout, &Call::Status).and_then(|value| api::status(&value)) {
        Ok(status) if status.version.is_empty() => format!("enghi runs at {at}"),
        Ok(status) => format!("enghi {} runs at {at}", status.version),
        Err(problem) => problem.said(port),
    }
}

/// Opens `url`, a task's or a project's own address from enghi, with the system's opener if it
/// is `https`, its address kept out of the log; what that came to.
fn open_url(url: &str) -> String {
    let child = oso_platform::process::open_link_unlogged(url, None);
    super::opener::opened(child, url)
}

/// Opens `route` of enghi on `port` with the system's opener; what that came to.
fn open(port: Port, route: &Route) -> String {
    let Some(path) = route.path() else {
        return "enghi gave a page name that cannot be opened".to_owned();
    };
    let shown = format!("http://127.0.0.1:{}{path}", port.get());
    let child = oso_platform::process::open_loopback_link(port.get(), &path, None);
    super::opener::opened(child, &shown)
}

#[cfg(test)]
mod tests;
