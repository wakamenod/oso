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
mod route;

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use oso_core::editor::EnghiRequest;

use api::Call;
use route::Route;

use super::{App, UserEvent, Waker};
use crate::loopback::{Curl, Port, Transport};

/// enghi's state in the app.
#[derive(Default)]
pub(super) struct Enghi {
    /// The thread's jobs, once one was sent.
    jobs: Option<mpsc::Sender<Job>>,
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
}

/// What the thread found.
#[derive(Debug)]
pub enum Done {
    /// To say in the echo area.
    Said(String),
}

impl App {
    /// Carries out what commands asked of enghi since the last event.
    pub(super) fn sync_enghi(&mut self) {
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
            };
            let job = Job {
                kind,
                port,
                curl: settings.curl(),
                timeout: settings.timeout(),
            };
            self.send_enghi(job);
        }
    }

    /// Carries out what the thread found.
    pub(super) fn enghi_done(&mut self, done: Done) {
        match done {
            Done::Said(said) => self.editor.message(said),
        }
        self.request_redraw();
    }

    /// Sends `job` to the thread, starting it if it is not there.
    fn send_enghi(&mut self, job: Job) {
        let job = match &self.enghi.jobs {
            Some(jobs) => match jobs.send(job) {
                Ok(()) => return,
                Err(mpsc::SendError(job)) => job,
            },
            None => job,
        };
        let (jobs, taken) = mpsc::channel();
        let waker = self.waker.clone();
        let started = thread::Builder::new()
            .name("oso-enghi".into())
            .spawn(move || work(&taken, &waker));
        if let Err(e) = started {
            log::error!("cannot start enghi's thread: {e}");
            return self.editor.message("enghi could not start its thread");
        }
        let _ = jobs.send(job);
        self.enghi.jobs = Some(jobs);
    }
}

/// The thread: each job in turn, until the app drops its end.
fn work(jobs: &mpsc::Receiver<Job>, waker: &Waker) {
    for job in jobs {
        let said = match &job.kind {
            Kind::Status => match Curl::at(&job.curl, "[enghi] curl") {
                Ok(mut curl) => status(&mut curl, job.port, job.timeout),
                Err(e) => e,
            },
            Kind::Open(route) => open(job.port, route),
        };
        if !waker.send(UserEvent::Enghi(Done::Said(said))) {
            return;
        }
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
