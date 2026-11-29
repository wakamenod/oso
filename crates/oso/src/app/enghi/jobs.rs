//! enghi's thread, `oso-enghi` (ADR 0191): each job in turn, a call to enghi through curl or a
//! page opened, and what it found told to the app.
//!
//! Must not depend on: the editor; this runs off the UI thread.

use std::sync::mpsc;

use super::{
    At, Done, Found, Kind, Said, Tidy, Work, capture, open, status, task_list, tidy_capture,
};
use crate::app::{UserEvent, Waker};
use crate::loopback::{Curl, Transport};

/// The thread: each job in turn, until the app drops its end. Lists to free are dropped
/// here.
pub(super) fn work_on(jobs: &mpsc::Receiver<Work>, waker: &Waker) {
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
            Kind::ListContexts => match Curl::at(&job.at.curl, "[enghi] curl") {
                Ok(mut curl) => Found::ListContexts(task_list::contexts(&mut curl, &job.at)),
                Err(e) => Found::ListContexts(Err(e)),
            },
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
pub(super) fn call_for(transport: &mut dyn Transport, at: &At, kind: Kind) -> Found {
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
        Kind::ListContexts => Found::ListContexts(task_list::contexts(transport, at)),
    }
}
