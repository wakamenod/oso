//! Pull diagnostics on the session thread (ADR 0192, step 4, amending ADR 0138): when a server
//! that offers them is asked for a document's diagnostics, and what its answer comes to. A
//! document is asked after its text goes to the server whole (its open), once its edits rest
//! [`PULL_REST`], after a save (every document, if one's diagnostics can change with
//! another's), and after `workspace/diagnostic/refresh`. One pull a document is in flight, a
//! newer one cancelling the older, and at most [`PULLS_MAX`] in all; the rest wait their turn.
//!
//! Must not depend on: the process or the pipes; the run sends, and the reporter hands over.
//!
//! - A pull gives the last result's id, while its report is kept; `unchanged` keeps that report,
//!   now of the text asked about, `full` replaces it.
//! - A pulled report is judged, kept within the bounds and placed as a published one is, apart
//!   from the published one; both show, as one set (`documents::history`).
//! - A `ServerCancelled` answer that asks for a retry asks again once the edits rest, the wait
//!   doubling for each such answer in a row, up to [`PULL_RETRY_MAX`].
//! - Nothing is asked of a server being stopped.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use serde_json::json;

use crate::limits::{PULL_REST, PULL_RETRY_MAX, PULL_WAIT, PULLS_MAX};
use crate::protocol::{self, Outcome, Published, Pulled, Pulling};

use super::super::diagnosed::Kind;
use super::run::Run;
use super::{Asked, Session};

/// A pull in flight: its document, the version of the text it asked about, and whether it gave
/// the last result's id, without which an `unchanged` answer names no report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Pull {
    pub(super) document: u64,
    pub(super) version: i32,
    pub(super) previous: bool,
}

/// What a run keeps of its pulls.
#[derive(Debug, Default)]
pub(super) struct Pulls {
    /// What `initialize` said of them.
    pub(super) pulling: Pulling,
    /// When each document is to be asked.
    due: HashMap<u64, Instant>,
    /// The request in flight for each document.
    asked: HashMap<u64, i64>,
    /// The id of each document's last full result, while its report is kept.
    result_ids: HashMap<u64, Box<str>>,
    /// How many answers in a row asked for each document's pull again.
    retries: HashMap<u64, u32>,
    /// The server is being stopped: nothing more is asked of it.
    stopping: bool,
}

impl Pulls {
    /// Document `document` is to be asked by `now`, or sooner if it already is.
    pub(super) fn soon(&mut self, document: u64, now: Instant) {
        if self.pulling.offers && !self.stopping {
            let at = self.due.entry(document).or_insert(now);
            *at = (*at).min(now);
        }
    }

    /// Document `document` changed at `now`: it is asked once its edits rest.
    pub(super) fn rest(&mut self, document: u64, now: Instant) {
        self.retries.remove(&document);
        if self.pulling.offers && !self.stopping {
            self.due.insert(document, now + PULL_REST);
        }
    }

    /// The server cancelled `document`'s pull at `now` and asked for it again: asked after the
    /// rest, doubled for each such answer in a row, up to [`PULL_RETRY_MAX`].
    pub(super) fn retry(&mut self, document: u64, now: Instant) {
        if !self.pulling.offers || self.stopping {
            return;
        }
        let tries = self.retries.entry(document).or_insert(0);
        let wait = PULL_REST
            .saturating_mul(1 << (*tries).min(16))
            .min(PULL_RETRY_MAX);
        *tries = tries.saturating_add(1);
        self.due.insert(document, now + wait);
    }

    /// `document`'s pull was answered with a report: a later retry waits only the rest.
    pub(super) fn answered(&mut self, document: u64) {
        self.retries.remove(&document);
    }

    /// The server is being stopped: nothing is due, and nothing more is asked.
    pub(super) fn stop(&mut self) {
        self.stopping = true;
        self.due.clear();
    }

    /// The first moment a document can be asked: one in flight is asked again at once, any
    /// other only while fewer than [`PULLS_MAX`] are.
    pub(super) fn next_due(&self) -> Option<Instant> {
        let room = self.asked.len() < PULLS_MAX;
        (self.due.iter())
            .filter(|(document, _)| room || self.asked.contains_key(document))
            .map(|(_, at)| *at)
            .min()
    }

    /// The documents to ask now, earliest due first, within [`PULLS_MAX`] in flight: taken out
    /// of what is due.
    pub(super) fn take_due(&mut self, now: Instant) -> Vec<u64> {
        // With no room, only one in flight can go: nothing is gathered unless one is due.
        let full = self.asked.len() >= PULLS_MAX;
        if full
            && !(self.asked.keys())
                .any(|document| self.due.get(document).is_some_and(|at| *at <= now))
        {
            return Vec::new();
        }
        let mut ready: Vec<(Instant, u64)> = (self.due.iter())
            .filter(|(_, at)| **at <= now)
            .map(|(document, at)| (*at, *document))
            .collect();
        ready.sort_unstable();
        let mut flying = self.asked.len();
        let mut taken = Vec::new();
        for (_, document) in ready {
            if !self.asked.contains_key(&document) {
                if flying >= PULLS_MAX {
                    continue;
                }
                flying += 1;
            }
            self.due.remove(&document);
            taken.push(document);
        }
        taken
    }

    /// The request in flight for `document`, if one is.
    pub(super) fn in_flight(&self, document: u64) -> Option<i64> {
        self.asked.get(&document).copied()
    }

    /// Request `id` asks about `document` now.
    pub(super) fn sent(&mut self, document: u64, id: i64) {
        self.asked.insert(document, id);
    }

    /// Request `id`, about `document`, was answered or given up.
    pub(super) fn ended(&mut self, document: u64, id: i64) {
        if self.asked.get(&document) == Some(&id) {
            self.asked.remove(&document);
        }
    }

    /// `document` is no longer asked about: it closed, or went from the server. Gives the
    /// request in flight for it, to cancel.
    pub(super) fn forget(&mut self, document: u64) -> Option<i64> {
        self.due.remove(&document);
        self.result_ids.remove(&document);
        self.retries.remove(&document);
        self.asked.remove(&document)
    }

    /// The id of `document`'s last full result, to give back.
    pub(super) fn result_id(&self, document: u64) -> Option<&str> {
        self.result_ids.get(&document).map(|id| &**id)
    }

    /// `document`'s last result is named `id`, or nothing names it.
    pub(super) fn set_result_id(&mut self, document: u64, id: Option<Box<str>>) {
        match id {
            Some(id) => self.result_ids.insert(document, id),
            None => self.result_ids.remove(&document),
        };
    }
}

impl Session {
    /// What is due of the pulls at `now`: those whose wait ended are cancelled, and the
    /// documents due are asked about.
    pub(super) fn pulls_tick(&mut self, run: &mut Run, now: Instant) -> Result<(), String> {
        for (id, pull) in run.overdue_pulls(now) {
            self.overdue_pull(run, id, pull)?;
        }
        self.pull_due(run, now)
    }

    /// Asks about the documents due now, within the bound.
    fn pull_due(&mut self, run: &mut Run, now: Instant) -> Result<(), String> {
        if !run.ready || run.stopping.is_some() {
            return Ok(());
        }
        for document in run.pulls.take_due(now) {
            self.pull(run, document)?;
        }
        Ok(())
    }

    /// Asks the server for `document`'s diagnostics, cancelling an older pull of it, if the
    /// server has its text; if not, it is asked once the text goes.
    fn pull(&mut self, run: &mut Run, document: u64) -> Result<(), String> {
        let Some((revision, _)) = self.documents.sent(document) else {
            return Ok(());
        };
        let (Some(version), Some((uri, _))) = (
            self.documents.sent_version(document),
            self.documents.as_sent(document, revision),
        ) else {
            return Ok(());
        };
        let previous = run.pulls.result_id(document);
        let pull = Pull {
            document,
            version,
            previous: previous.is_some(),
        };
        let params =
            protocol::diagnostic_params(uri, run.pulls.pulling.identifier.as_deref(), previous);
        self.cancel_pull(run, document)?;
        let id = run.next_id;
        self.reporter
            .log(format!("asked textDocument/diagnostic (request {id})"));
        run.request(
            Asked::Pull(pull),
            "textDocument/diagnostic",
            params,
            PULL_WAIT,
        )?;
        run.pulls.sent(document, id);
        Ok(())
    }

    /// Stops waiting for `document`'s pull, if one is in flight, and tells the server.
    fn cancel_pull(&mut self, run: &mut Run, document: u64) -> Result<(), String> {
        let Some(older) = run.pulls.in_flight(document) else {
            return Ok(());
        };
        run.pulls.ended(document, older);
        run.pending.remove(&older);
        self.reporter.log(format!("cancelled request {older}"));
        run.send(&protocol::notification(
            "$/cancelRequest",
            json!({"id": older}),
        ))
    }

    /// `document` closed, or was kept from the server: its pull in flight is cancelled, none
    /// follows, and its pulled report goes.
    pub(super) fn forget_pulls(
        &mut self,
        run: &mut Run,
        document: u64,
        path: Option<&Path>,
    ) -> Result<(), String> {
        self.cancel_pull(run, document)?;
        run.pulls.forget(document);
        if let Some(path) = path {
            self.diagnosed.forget(path, Kind::Pulled);
        }
        Ok(())
    }

    /// A save of `document`: it is asked about again, and every document with it if one's
    /// diagnostics can change with another's.
    pub(super) fn pull_after_save(&mut self, run: &mut Run, document: u64, now: Instant) {
        if run.pulls.pulling.inter_file {
            self.pull_all(run, now);
        } else {
            run.pulls.soon(document, now);
        }
    }

    /// Every document whose text the server has is asked about again, as a refresh asks.
    pub(super) fn pull_all(&mut self, run: &mut Run, now: Instant) {
        for document in self.documents.sent_revisions().into_keys() {
            run.pulls.soon(document, now);
        }
    }

    /// A pull whose wait ended: cancelled; the next edit asks again.
    fn overdue_pull(&mut self, run: &mut Run, id: i64, pull: Pull) -> Result<(), String> {
        run.pulls.ended(pull.document, id);
        self.reporter.log(format!(
            "request {id} not answered within {} s, cancelled",
            PULL_WAIT.as_secs()
        ));
        run.send(&protocol::notification(
            "$/cancelRequest",
            json!({"id": id}),
        ))
    }

    /// The answer to pull `pull`, request `id`, which took `took` ms; `retrigger` when the
    /// server cancelled it and asked for it again.
    pub(super) fn pulled(
        &mut self,
        run: &mut Run,
        (id, pull): (i64, Pull),
        outcome: Outcome,
        (retrigger, took, now): (bool, u128, Instant),
    ) {
        run.pulls.ended(pull.document, id);
        let result = match outcome {
            Outcome::Result(result) => result,
            Outcome::Error { code, .. } => {
                self.reporter.log(format!(
                    "request {id} failed with error {code} in {took} ms{}",
                    if retrigger { ", asked again" } else { "" }
                ));
                if retrigger {
                    run.pulls.retry(pull.document, now);
                }
                return;
            }
        };
        let Some(answer) = protocol::pulled(&result, self.codes_left_out_of(pull.document)) else {
            self.reporter.log(format!(
                "request {id} answered with diagnostics that do not read"
            ));
            return;
        };
        drop(result);
        run.pulls.answered(pull.document);
        // Kept by path: only for the one document there, as no other could be told apart.
        let Some(path) = (self.documents.path_of(pull.document))
            .filter(|path| self.judged(path) && self.documents.ids_at(path) == [pull.document])
        else {
            run.diagnostics_dropped += 1;
            return;
        };
        let report = match answer {
            Pulled::Full {
                result_id,
                diagnostics,
            } => {
                self.reporter.log(format!(
                    "request {id} answered with {} diagnostics in {took} ms",
                    diagnostics.len()
                ));
                run.pulls.set_result_id(pull.document, result_id);
                Published {
                    uri: String::new(),
                    version: Some(pull.version),
                    diagnostics,
                }
            }
            // It names no report unless the pull gave one.
            Pulled::Unchanged { .. } if !pull.previous => {
                self.reporter.log(format!(
                    "request {id} answered with diagnostics that do not read"
                ));
                run.pulls.set_result_id(pull.document, None);
                return;
            }
            Pulled::Unchanged { result_id } => {
                self.reporter
                    .log(format!("request {id} answered unchanged in {took} ms"));
                // The report it names went while it was asked: the whole report is asked for.
                if run.pulls.result_id(pull.document).is_none() {
                    run.pulls.soon(pull.document, now);
                    return;
                }
                run.pulls.set_result_id(pull.document, Some(result_id));
                // The report kept stands, now of the text asked about; none if it was empty,
                // and nothing new if it is of that text already.
                let Some(kept) = self.diagnosed.take(&path, Kind::Pulled) else {
                    return;
                };
                // Only the store holds it: taken out whole, with no copy.
                let mut report = Arc::try_unwrap(kept).unwrap_or_else(|kept| (*kept).clone());
                if report.version == Some(pull.version) {
                    self.keep_report(run, (path, Kind::Pulled), report);
                    return;
                }
                report.version = Some(pull.version);
                report
            }
        };
        self.deliver_diagnostics(&path, (&report, Kind::Pulled), run.encoding);
        self.keep_report(run, (path, Kind::Pulled), report);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn offering() -> Pulls {
        Pulls {
            pulling: Pulling {
                offers: true,
                ..Pulling::default()
            },
            ..Pulls::default()
        }
    }

    #[test]
    fn a_server_that_offers_no_pulls_is_never_asked() {
        let now = Instant::now();
        let mut pulls = Pulls::default();
        pulls.soon(1, now);
        pulls.rest(2, now);
        assert_eq!(pulls.next_due(), None);
        assert!(pulls.take_due(now + PULL_REST).is_empty());
    }

    #[test]
    fn a_change_is_asked_about_once_the_edits_rest_and_each_edit_puts_it_off() {
        let now = Instant::now();
        let mut pulls = offering();
        pulls.rest(1, now);
        let later = now + Duration::from_millis(150);
        pulls.rest(1, later);
        assert_eq!(pulls.next_due(), Some(later + PULL_REST));
        assert!(pulls.take_due(now + PULL_REST).is_empty(), "put off");
        assert_eq!(pulls.take_due(later + PULL_REST), [1]);
        assert_eq!(pulls.next_due(), None, "taken");
    }

    #[test]
    fn an_open_or_a_save_is_asked_about_at_once_and_never_put_off() {
        let now = Instant::now();
        let mut pulls = offering();
        pulls.soon(1, now + Duration::from_secs(1));
        pulls.soon(1, now);
        pulls.soon(1, now + Duration::from_secs(2));
        assert_eq!(pulls.take_due(now), [1]);
    }

    #[test]
    fn at_most_eight_are_in_flight_and_one_in_flight_is_asked_again_at_once() {
        let now = Instant::now();
        let mut pulls = offering();
        for document in 0..10u64 {
            pulls.soon(document, now + Duration::from_millis(document));
        }
        let at = now + Duration::from_secs(1);
        let first = pulls.take_due(at);
        assert_eq!(
            first,
            (0..PULLS_MAX as u64).collect::<Vec<_>>(),
            "earliest first"
        );
        for (id, document) in first.iter().enumerate() {
            pulls.sent(*document, id as i64);
        }
        assert_eq!(
            pulls.next_due(),
            None,
            "no room: the rest wait for an answer"
        );
        assert!(pulls.take_due(at).is_empty());
        // One in flight changes: asked again, cancelling its older pull, with no room needed.
        pulls.soon(3, at);
        assert_eq!(pulls.next_due(), Some(at));
        assert_eq!(pulls.take_due(at), [3]);
        assert_eq!(pulls.in_flight(3), Some(3), "the older, to cancel");
        // An answer makes room for one more.
        pulls.ended(0, 0);
        assert_eq!(pulls.take_due(at), [8]);
        pulls.sent(8, 20);
        assert!(pulls.take_due(at).is_empty());
        pulls.ended(1, 99);
        assert!(
            pulls.take_due(at).is_empty(),
            "an answer to an older request ends nothing"
        );
    }

    #[test]
    fn a_server_that_keeps_cancelling_is_asked_less_and_less_often_until_an_edit() {
        let now = Instant::now();
        let mut pulls = offering();
        let mut waits = Vec::new();
        for _ in 0..8 {
            pulls.retry(1, now);
            waits.push(pulls.next_due().unwrap() - now);
            pulls.take_due(now + PULL_RETRY_MAX);
        }
        assert_eq!(
            waits[0], PULL_REST,
            "the first retry once the edits would rest"
        );
        assert_eq!(waits[1], PULL_REST * 2);
        assert!(waits.windows(2).all(|pair| pair[0] <= pair[1]), "{waits:?}");
        assert_eq!(
            *waits.last().unwrap(),
            PULL_RETRY_MAX,
            "no longer than the bound"
        );
        // An edit, or an answer, starts again from the rest.
        pulls.rest(1, now);
        pulls.take_due(now + PULL_REST);
        pulls.retry(1, now);
        assert_eq!(pulls.next_due(), Some(now + PULL_REST));
        pulls.take_due(now + PULL_RETRY_MAX);
        pulls.retry(1, now);
        pulls.take_due(now + PULL_RETRY_MAX);
        pulls.answered(1);
        pulls.retry(1, now);
        assert_eq!(pulls.next_due(), Some(now + PULL_REST));
    }

    #[test]
    fn nothing_is_due_while_the_server_stops() {
        let now = Instant::now();
        let mut pulls = offering();
        pulls.soon(1, now);
        pulls.rest(2, now);
        pulls.stop();
        assert_eq!(pulls.next_due(), None);
        pulls.soon(3, now);
        pulls.rest(3, now);
        pulls.retry(3, now);
        assert_eq!(
            pulls.next_due(),
            None,
            "nothing more is asked of a server that stops"
        );
        assert!(pulls.take_due(now + PULL_RETRY_MAX).is_empty());
    }

    proptest::proptest! {
        /// Whatever the order of asks, answers and forgets: never more than the bound in
        /// flight, a document taken once at a time, and one in flight always taken when due.
        #[test]
        fn fuzz(steps in proptest::collection::vec((0u8..6, 0u64..12, 0u64..400), 0..200)) {
            let start = Instant::now();
            let mut pulls = offering();
            let mut next_id = 0i64;
            for (step, document, millis) in steps {
                let now = start + Duration::from_millis(millis);
                match step {
                    0 => pulls.soon(document, now),
                    1 => pulls.rest(document, now),
                    2 => pulls.retry(document, now),
                    3 => {
                        let due_in_flight: Vec<u64> = (pulls.asked.keys())
                            .filter(|d| pulls.due.get(d).is_some_and(|at| *at <= now))
                            .copied()
                            .collect();
                        let taken = pulls.take_due(now);
                        let unique: std::collections::HashSet<_> = taken.iter().collect();
                        proptest::prop_assert_eq!(unique.len(), taken.len());
                        for document in due_in_flight {
                            proptest::prop_assert!(taken.contains(&document));
                        }
                        for document in taken {
                            next_id += 1;
                            pulls.sent(document, next_id);
                        }
                    }
                    4 => {
                        if let Some(id) = pulls.in_flight(document) {
                            pulls.ended(document, id);
                        }
                    }
                    _ => {
                        pulls.forget(document);
                    }
                }
                proptest::prop_assert!(pulls.asked.len() <= PULLS_MAX);
            }
        }
    }

    #[test]
    fn a_forgotten_document_is_not_asked_and_its_pull_is_given_to_cancel() {
        let now = Instant::now();
        let mut pulls = offering();
        pulls.soon(1, now);
        assert_eq!(pulls.take_due(now), [1]);
        pulls.sent(1, 7);
        pulls.set_result_id(1, Some("r".into()));
        pulls.rest(1, now);
        assert_eq!(pulls.result_id(1), Some("r"));
        assert_eq!(pulls.forget(1), Some(7));
        assert_eq!(pulls.result_id(1), None);
        assert_eq!(pulls.next_due(), None);
    }
}
