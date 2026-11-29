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
//! - A capture goes to enghi at once; its tidy (`tidy`) runs afterwards on a thread of its own,
//!   `oso-enghi-tidy`, and its change goes through this thread at the version the capture
//!   returned. At most [`MAX_TIDIES`] run at once, and an exit or a restart kills them. A tidy's
//!   words reach the echo area alone, withheld from the dev socket and agents, and never
//!   `*Messages*` or the log.
//! - The task list (`task_list`, E3) shows the lists this thread brings in a float, and its
//!   changes go through this thread too; lists it holds no more are freed here.

mod api;
mod draw;
mod fetch;
mod list;
mod route;
mod task_list;
mod tasks;
mod tidy;

use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use oso_core::editor::EnghiRequest;

use api::{Call, Id, Problem};
use list::Lists;
use route::Route;
use tasks::TaskList;
use tidy::Tidied;

use super::{App, UserEvent, Waker};
use crate::loopback::{Curl, Port, Transport};
use crate::sessions::oneshot::{self, Running};

/// The most tidies that run at once, each a whole `claude`.
const MAX_TIDIES: usize = 4;

/// enghi's state in the app.
#[derive(Default)]
pub(super) struct Enghi {
    /// The thread's work, once some was sent.
    jobs: Option<mpsc::Sender<Work>>,
    /// The tidies under way.
    tidies: Vec<Tidying>,
    /// The next tidy's number.
    next_tidy: u64,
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

/// A tidy under way.
struct Tidying {
    id: u64,
    running: Running,
}

/// What the thread is asked, with the `[enghi]` in force then.
struct Job {
    kind: Kind,
    at: At,
}

/// Where a call goes, and how: the `[enghi]` in force when its command ran. A capture's tidy
/// changes it where the capture went, whatever `[enghi]` says by then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct At {
    pub port: Port,
    pub curl: PathBuf,
    pub timeout: Duration,
}

/// What a job does.
#[derive(PartialEq, Eq)]
enum Kind {
    /// Say whether enghi runs, and its version.
    Status,
    /// Open a page of enghi's.
    Open(Route),
    /// Capture `text` to the Inbox, then tidy it as `tidy` says.
    Capture { text: String, tidy: Tidy },
    /// Change the capture to what its tidy kept, at the version it was captured at.
    Tidied {
        captured: Captured,
        tidied: Tidied,
        typed: String,
    },
    /// Make a change, if any, then bring the task list's lists.
    Lists(Option<fetch::Act>),
    /// Open a task's or a project's page of enghi's, for the task list's result line.
    ListOpen(Route),
    /// Open a task's or a project's own address, for the task list's result line.
    ListUrl(String),
}

/// Whether a capture is tidied.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Tidy {
    /// With this model.
    With(String),
    /// Not: `[enghi] tidy = false`.
    Off,
    /// Not: a buffer that may hold secrets was shown as it was typed.
    AroundSecret,
    /// Not: enghi gave the capture no version, which its change would be guarded by.
    NoVersion,
}

/// A task enghi made of a capture, and the version it is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Captured {
    pub id: Id,
    pub version: u64,
}

/// What the echo area says.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Said {
    /// As any message, kept in `*Messages*`: no words of Claude's.
    Plain(String),
    /// In the echo area alone, withheld from the dev socket and agents: a tidy's words.
    Withheld(String),
}

/// What a thread found, for the app's events, which carry it as it is.
#[derive(Debug)]
pub struct Done(Found);

/// What a thread found.
enum Found {
    /// To say in the echo area.
    Said(Said),
    /// A capture is in the Inbox: tidy it as `tidy` says.
    Captured {
        captured: Captured,
        typed: String,
        tidy: Tidy,
        at: At,
    },
    /// The tidy `id` answered.
    Tidied {
        id: u64,
        captured: Captured,
        typed: String,
        at: At,
        answer: Result<Option<Tidied>, String>,
    },
    /// The task list's lists, or why they did not come, and what a change before them came
    /// to.
    Lists {
        lists: Result<Box<Lists>, String>,
        said: Option<String>,
    },
    /// What an action of the task list came to, for its result line.
    ListSaid(String),
}

impl std::fmt::Debug for Found {
    /// Never a line or a tidy's words.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Said(_) => f.write_str("Said(..)"),
            Self::Captured { .. } => f.write_str("Captured { .. }"),
            Self::Tidied { id, .. } => write!(f, "Tidied {{ id: {id}, .. }}"),
            Self::Lists { .. } => f.write_str("Lists { .. }"),
            Self::ListSaid(_) => f.write_str("ListSaid(..)"),
        }
    }
}

impl App {
    /// Carries out what commands asked of enghi since the last event, once the task list is in
    /// step with its float.
    pub(super) fn sync_enghi(&mut self) {
        self.settle_task_list();
        for request in self.editor.take_enghi_requests() {
            let settings = self.configuration.enghi();
            let Some(port) = settings.port() else {
                // Hidden until set up, so only a request made as `[enghi] url` went away.
                self.editor
                    .message("enghi is not set up: [enghi] url names where it runs");
                continue;
            };
            let kind = match request {
                EnghiRequest::Status => Kind::Status,
                EnghiRequest::BrowseGtd => Kind::Open(Route::Gtd),
                EnghiRequest::Capture { text, tidy } => {
                    let tidy = match (tidy, settings.tidy()) {
                        (false, _) => Tidy::AroundSecret,
                        (true, false) => Tidy::Off,
                        (true, true) => Tidy::With(settings.tidy_model().to_owned()),
                    };
                    Kind::Capture { text, tidy }
                }
                EnghiRequest::TaskList(act) => match self.task_list_key(act) {
                    Some(kind) => kind,
                    None => continue,
                },
            };
            let settings = self.configuration.enghi();
            let at = At {
                port,
                curl: settings.curl(),
                timeout: settings.timeout(),
            };
            if matches!(kind, Kind::Lists(_)) {
                self.enghi.lists_under_way += 1;
            }
            self.send_enghi(Job { kind, at });
        }
        self.task_list_drew();
    }

    /// Carries out what a thread found.
    pub(super) fn enghi_done(&mut self, Done(found): Done) {
        match found {
            Found::Said(said) => self.enghi_say(said),
            Found::Captured {
                captured,
                typed,
                tidy,
                at,
            } => self.enghi_captured(captured, typed, tidy, at),
            Found::Tidied {
                id,
                captured,
                typed,
                at,
                answer,
            } => self.enghi_tidied(id, (captured, typed, at), answer),
            Found::Lists { lists, said } => self.task_lists_done(lists, said),
            Found::ListSaid(said) => self.task_list_said(said),
        }
        self.request_redraw();
    }

    fn enghi_say(&mut self, said: Said) {
        match said {
            // Unlogged: it may quote what enghi said (ADR 0191).
            Said::Plain(said) => self.editor.message_unlogged(said),
            // Its words are the person's and Claude's: in the echo area alone, withheld from
            // the dev socket and agents, and never in `*Messages*`.
            Said::Withheld(said) => self.editor.echo_withheld_text(said),
        }
    }

    /// `typed` is in the Inbox as `captured`, through `at`: its tidy starts, unless `tidy`
    /// says not.
    fn enghi_captured(&mut self, captured: Captured, typed: String, tidy: Tidy, at: At) {
        let model = match tidy {
            Tidy::With(model) => model,
            Tidy::Off => return self.editor.message("Captured to enghi's Inbox"),
            Tidy::AroundSecret => {
                return self.editor.message(
                    "Captured to enghi's Inbox, not tidied: a buffer that may hold secrets was shown",
                );
            }
            Tidy::NoVersion => {
                return self
                    .editor
                    .message("Captured to enghi's Inbox, not tidied: enghi gave it no version");
            }
        };
        let Some(state) = self.hosting.state_directory() else {
            return self.editor.message(
                "Captured to enghi's Inbox, not tidied: a tidy needs oso's state directory",
            );
        };
        if self.enghi.tidies.len() >= MAX_TIDIES {
            return self.editor.message(format!(
                "Captured to enghi's Inbox, not tidied: {MAX_TIDIES} tidies run already"
            ));
        }
        let id = self.enghi.next_tidy;
        self.enghi.next_tidy += 1;
        let running = Running::default();
        let ask = tidy::Ask {
            typed: typed.clone(),
            model,
            terminal: self.terminal_settings(),
            claude: self.configuration.session_claude().map(PathBuf::from),
            session_env: self.configuration.session_env().to_vec(),
            state,
            name: format!("{}-{id}", std::process::id()),
            running: Arc::clone(&running),
        };
        let waker = self.waker.clone();
        let started = thread::Builder::new()
            .name("oso-enghi-tidy".into())
            .spawn(move || {
                // Every tidy answers, so that none is left counted.
                let answer =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tidy::run(&ask)))
                        .unwrap_or_else(|_| Err("it stopped short".to_owned()));
                waker.send(UserEvent::Enghi(Done(Found::Tidied {
                    id,
                    captured,
                    typed,
                    at,
                    answer,
                })));
            });
        if let Err(e) = started {
            log::error!("cannot start a tidy's thread: {e}");
            return self
                .editor
                .message("Captured to enghi's Inbox, not tidied: its thread did not start");
        }
        self.enghi.tidies.push(Tidying { id, running });
        self.editor.message("Captured to enghi's Inbox; tidying");
    }

    /// The tidy `id` of `captured`, the line `typed` captured through `at`, answered: what it
    /// kept goes to enghi there.
    fn enghi_tidied(
        &mut self,
        id: u64,
        (captured, typed, at): (Captured, String, At),
        answer: Result<Option<Tidied>, String>,
    ) {
        let Some(index) = self.enghi.tidies.iter().position(|tidy| tidy.id == id) else {
            // Stopped as oso leaves.
            return;
        };
        self.enghi.tidies.remove(index);
        let tidied = match answer {
            Ok(Some(tidied)) => tidied,
            Ok(None) => return self.editor.message("The capture needed no tidy"),
            Err(why) => {
                return self.editor.message(format!(
                    "The capture stays as typed: its tidy failed: {why}"
                ));
            }
        };
        if self.configuration.enghi().port().is_none() {
            return self
                .editor
                .message("The capture stays as typed: enghi is no longer set up");
        }
        let kind = Kind::Tidied {
            captured,
            tidied,
            typed,
        };
        self.send_enghi(Job { kind, at });
    }

    /// As oso exits or a restart starts: every tidy under way is killed, and its thread
    /// reaps it; its capture stays as typed.
    pub(in crate::app) fn leave_enghi_tidies(&mut self) {
        for tidy in std::mem::take(&mut self.enghi.tidies) {
            oneshot::kill(&tidy.running);
        }
    }

    /// Sends `job` to the thread, starting it if it is not there.
    fn send_enghi(&mut self, job: Job) {
        self.send_work(Work::Job(job));
    }

    /// Sends `work` to the thread, starting it if it is not there: not for lists to free.
    fn send_work(&mut self, work: Work) {
        let work = match &self.enghi.jobs {
            Some(jobs) => match jobs.send(work) {
                Ok(()) => return,
                Err(mpsc::SendError(work)) => work,
            },
            None => work,
        };
        let Work::Job(job) = work else {
            return;
        };
        let (jobs, taken) = mpsc::channel();
        let waker = self.waker.clone();
        let started = thread::Builder::new()
            .name("oso-enghi".into())
            .spawn(move || work_on(&taken, &waker));
        if let Err(e) = started {
            log::error!("cannot start enghi's thread: {e}");
            if matches!(job.kind, Kind::Lists(_)) {
                self.enghi.lists_under_way = self.enghi.lists_under_way.saturating_sub(1);
            }
            return self.editor.message("enghi could not start its thread");
        }
        let _ = jobs.send(Work::Job(job));
        self.enghi.jobs = Some(jobs);
    }
}

/// The thread: each job in turn, until the app drops its end. Lists to free are dropped
/// here.
fn work_on(jobs: &mpsc::Receiver<Work>, waker: &Waker) {
    for work in jobs {
        let job = match work {
            Work::Job(job) => job,
            Work::Free(lists) => {
                drop(lists);
                continue;
            }
        };
        let done = match job.kind {
            Kind::Open(route) => Found::Said(Said::Plain(open(job.at.port, &route))),
            Kind::ListOpen(route) => Found::ListSaid(open(job.at.port, &route)),
            Kind::ListUrl(url) => Found::ListSaid(task_list::open_url(&url)),
            // A change's result is told before its lists come.
            Kind::Lists(act) => match Curl::at(&job.at.curl, "[enghi] curl") {
                Ok(mut curl) => task_list::lists(&mut curl, &job.at, act.as_ref(), Some(waker)),
                Err(e) => Found::Lists {
                    lists: Err(e),
                    said: None,
                },
            },
            kind => match Curl::at(&job.at.curl, "[enghi] curl") {
                Ok(mut curl) => call_for(&mut curl, &job.at, kind),
                Err(e) => Found::Said(Said::Plain(e)),
            },
        };
        if !waker.send(UserEvent::Enghi(Done(done))) {
            return;
        }
    }
}

/// What `kind`, a call to enghi through `transport` as `at` says, found.
fn call_for(transport: &mut dyn Transport, at: &At, kind: Kind) -> Found {
    let (port, timeout) = (at.port, at.timeout);
    match kind {
        Kind::Status => Found::Said(Said::Plain(status(transport, port, timeout))),
        Kind::Capture { text, tidy } => match capture(transport, port, timeout, &text) {
            Ok(captured) => Found::Captured {
                captured,
                typed: text,
                // With no version, a change could not be guarded.
                tidy: match tidy {
                    Tidy::With(_) if captured.version == 0 => Tidy::NoVersion,
                    tidy => tidy,
                },
                at: at.clone(),
            },
            Err(said) => Found::Said(Said::Plain(said)),
        },
        Kind::Tidied {
            captured,
            tidied,
            typed,
        } => Found::Said(tidy_capture(
            transport, port, timeout, captured, &tidied, &typed,
        )),
        Kind::Open(route) => Found::Said(Said::Plain(open(port, &route))),
        Kind::Lists(act) => task_list::lists(transport, at, act.as_ref(), None),
        Kind::ListOpen(route) => Found::ListSaid(open(port, &route)),
        Kind::ListUrl(url) => Found::ListSaid(task_list::open_url(&url)),
    }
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

/// Captures `text` to the Inbox of enghi on `port`: the task it made, and its version.
///
/// # Errors
///
/// What the echo area says of a capture that did not go, or whose task cannot be read.
fn capture(
    transport: &mut dyn Transport,
    port: Port,
    timeout: Duration,
    text: &str,
) -> Result<Captured, String> {
    let create = Call::CreateTask {
        title: text.to_owned(),
        note: String::new(),
        url: None,
    };
    let task = call(transport, port, timeout, &create)
        .and_then(|value| api::task(&value))
        .map_err(|problem| match problem {
            Problem::Unreadable => {
                "enghi took the capture, but its answer could not be read".to_owned()
            }
            // What enghi says may repeat the line: only the status.
            Problem::Refused { status, .. } => format!("enghi refused the capture ({status})"),
            problem => problem.said(port),
        })?;
    Ok(Captured {
        id: task.id,
        version: task.version,
    })
}

/// Changes `captured`, the line `typed`, to what its tidy kept, `tidied`, at the version the
/// capture returned: one changed meanwhile is left alone.
fn tidy_capture(
    transport: &mut dyn Transport,
    port: Port,
    timeout: Duration,
    captured: Captured,
    tidied: &Tidied,
    typed: &str,
) -> Said {
    let patch = Call::PatchTask {
        id: captured.id,
        version: captured.version,
        fields: tidy::fields(tidied, typed),
    };
    match call(transport, port, timeout, &patch) {
        Ok(_) => Said::Withheld(format!("enghi tidied: {}", tidied.title)),
        Err(Problem::Conflict) => {
            Said::Plain("The capture was changed meanwhile, so its tidy was left out".to_owned())
        }
        // What enghi says may repeat the tidy's words: only the status.
        Err(Problem::Refused { status, .. }) => {
            Said::Plain(format!("The capture's tidy was refused ({status})"))
        }
        Err(problem) => Said::Plain(problem.said(port)),
    }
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
