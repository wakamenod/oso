//! An act's wait for its effect (ADR 0276, step 1): once an agent's fixed act has returned, its
//! reply waits until the page settles, following a load the act began to its end, and then says
//! what changed. Nothing here blocks the UI thread: the wait is the reply held, as
//! `browser_open`'s is.
//!
//! Must not depend on: CEF's own types; the browser crate writes the requests.
//!
//! - The page is watched by the fixed act `settle` in oso's isolated world (`agent.js`), which
//!   the page's scripts cannot reach, through one call whose promise the call awaits.
//! - A load that starts while the act waits is followed to its end, and the new document is
//!   settled in a new world.
//! - The reply comes within [`ANSWER_WITHIN`] of the call, with what is known then.
//! - What the page added is a site's text: cleaned, cut and fenced as every read is.
//! - On a page the person lent (B6c), the guard ends [`GUARD`] after the fixed act returned,
//!   not after the wait, which only watches (the author's Q12).

use std::time::Instant;

use oso_browser::PageId;
use oso_core::buffer::BufferId;
use serde_json::{Value, json};

use super::super::world::{carries, value};
use super::acting::{Act, Step, done_of};
use super::fence;
use super::filling::kept_fields;
use super::lending::GUARD;
use super::reading::OUTLINE;
use crate::app::App;
use crate::channel::protocol::browser::MOST_FIELDS;
use crate::channel::server::ANSWER_WITHIN;

/// How long the page must not change, once it has, for it to have settled, in milliseconds.
pub(super) const QUIET_MS: u32 = 150;
/// How long a page that has not changed since the act is waited on for a first change, in
/// milliseconds: a page that fetches before it shows what an act asked changes later.
pub(super) const FIRST_MS: u32 = 500;
/// The longest a page is waited on to settle, in milliseconds, within [`super::WAIT`].
pub(super) const MOST_SETTLE_MS: u32 = 2_000;
/// The most characters of what the page added that an agent is given.
const MOST_ADDED: usize = 1_000;

/// An act's wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Settle {
    /// What its fixed act did, as its reply says.
    pub(super) done: &'static str,
    /// A load started since the act.
    pub(super) loaded: bool,
}

/// What `settle` answered.
#[derive(Debug, Default, Clone, PartialEq)]
struct Settled {
    /// The page went quiet within the caps.
    quiet: bool,
    /// How many changes it saw.
    records: u64,
    /// The text of what the page added or showed, cut.
    added: String,
    /// The time origin of the document it watched.
    origin: Option<f64>,
    /// After a fill, whether each field still held its text.
    kept: Option<Vec<bool>>,
}

/// When the reply of an act asked at `since` is due.
pub(super) fn deadline(since: Instant) -> Instant {
    since + ANSWER_WITHIN
}

impl App {
    /// The fixed act at `at` returned, having `done` that: its page is guarded no longer than
    /// [`GUARD`] from now, and it waits for the page to settle, or for a load that runs.
    pub(super) fn act_settle(&mut self, at: usize, done: &'static str) {
        let acting = &mut self.browser.agent.acting[at];
        let loaded = acting.settle.is_some_and(|settle| settle.loaded);
        acting.settle = Some(Settle { done, loaded });
        let (page, lent, buffer) = (acting.calls.page(), acting.lent, acting.buffer);
        if lent {
            self.guard_lent(page, Instant::now() + GUARD);
        }
        if loaded || self.agent_page_is_loading(buffer) {
            return self.settle_after_load(at);
        }
        self.act_send(at, Step::Settle);
    }

    /// The act at `at` follows a load of its page: it waits for the load's end, then settles the
    /// document in a world made anew, never in one made before the load, whose context's id may
    /// name another's by then.
    fn settle_after_load(&mut self, at: usize) {
        let acting = &mut self.browser.agent.acting[at];
        acting.calls.forget();
        acting.step = None;
        // The page's own document is what it waits for now.
        acting.session = None;
        if let Some(settle) = &mut acting.settle {
            settle.loaded = true;
        }
        let (since, buffer) = (acting.since, acting.buffer);
        if self.agent_page_is_loading(buffer) {
            self.wake_after(deadline(since).saturating_duration_since(Instant::now()));
            return;
        }
        let engine = self.browser.engine.borrow();
        let sent = (self.browser.agent.acting[at].calls).make_world(engine.cef.as_ref());
        drop(engine);
        if sent {
            self.wake_after(super::WAIT);
        } else {
            self.settle_reply(at, None);
        }
    }

    /// `settle` answered `answer` for the act at `at`.
    pub(super) fn settle_answered(&mut self, at: usize, answer: &Value) {
        let word = self.browser.agent.acting[at].word.clone();
        let Some(settled) = value(answer)
            .filter(|said| carries(said, &word))
            .and_then(settled_of)
        else {
            return self.settle_failed(at);
        };
        let acting = &self.browser.agent.acting[at];
        let loaded = acting.settle.is_some_and(|settle| settle.loaded);
        // A load the act began may be told only after the page went quiet.
        if !loaded && self.agent_page_is_loading(acting.buffer) {
            return self.settle_after_load(at);
        }
        self.settle_reply(at, Some(settled));
    }

    /// The act at `at` got no answer it could read while it waited: a fixed act whose load had
    /// begun, or a settle whose page then began to load, follows the load; else it answers with
    /// what it knows.
    pub(super) fn settle_failed(&mut self, at: usize) {
        let acting = &self.browser.agent.acting[at];
        let loaded = acting.settle.is_some_and(|settle| settle.loaded);
        let fixed = matches!(acting.step, Some(Step::Act | Step::Submit));
        if (fixed && loaded) || (!loaded && self.agent_page_is_loading(acting.buffer)) {
            return self.settle_after_load(at);
        }
        self.browser.agent.acting[at].calls.forget();
        self.settle_reply(at, None);
    }

    /// A load of the page of `buffer` ended: each act that waited for it settles the new
    /// document; one still awaiting its fixed act's answer does once that comes.
    pub(super) fn agent_acts_loaded(&mut self, buffer: BufferId) {
        let waited: Vec<usize> = (self.browser.agent.acting.iter().enumerate())
            .filter(|(_, acting)| {
                acting.buffer == buffer
                    && acting.step.is_none()
                    && !acting.calls.awaiting()
                    && acting.settle.is_some_and(|settle| settle.loaded)
            })
            .map(|(at, _)| at)
            .collect();
        // The last first, as an act that answers at once leaves the list.
        for at in waited.into_iter().rev() {
            self.settle_after_load(at);
        }
    }

    /// A load of the agent's page `id`, of `buffer`, started: its world goes. An act whose fixed
    /// act was sent, or that waits for the page, follows the load (ADR 0276): it still awaits
    /// its fixed act's own answer, which tells a script's route from a new document, but nothing
    /// else of the world before the load. One that had not begun ends.
    pub(super) fn agent_acts_load(&mut self, id: PageId, buffer: BufferId) {
        (self.browser.agent.worlds).retain(|(world, _)| *world != buffer);
        let mut at = 0;
        while at < self.browser.agent.acting.len() {
            let acting = &mut self.browser.agent.acting[at];
            if acting.calls.page() != id {
                at += 1;
                continue;
            }
            let step = acting.step;
            let fixed = matches!(step, Some(Step::Act | Step::Submit));
            let follows = acting.settle.is_some()
                || ((fixed || step == Some(Step::Settle)) && acting.act != Act::Shot);
            if !follows {
                self.act_failed(at, "the page loaded again: try again once it has loaded");
                continue;
            }
            let done = match &acting.settle {
                Some(settle) => settle.done,
                None => done_of(step.unwrap_or(Step::Act), &acting.act),
            };
            acting.settle = Some(Settle { done, loaded: true });
            if !fixed {
                acting.calls.forget();
                acting.step = None;
            }
            // A load its fixed act began ends that act: the guard runs [`GUARD`] more.
            if fixed && acting.lent {
                self.guard_lent(id, Instant::now() + GUARD);
            }
            self.agent_logged(buffer, "browser act: the page loads", "");
            let since = self.browser.agent.acting[at].since;
            self.wake_after(deadline(since).saturating_duration_since(Instant::now()));
            at += 1;
        }
    }

    /// Answers the acts whose reply is due, with what they know.
    pub(super) fn agent_settling_due(&mut self, now: Instant) {
        while let Some(at) = (self.browser.agent.acting.iter())
            .position(|acting| acting.settle.is_some() && deadline(acting.since) <= now)
        {
            self.browser.agent.acting[at].calls.forget();
            self.settle_reply(at, None);
        }
    }

    /// The act at `at` ends, and its agent is told what it did and what changed, as `settled`
    /// says, if its page answered.
    fn settle_reply(&mut self, at: usize, settled: Option<Settled>) {
        let acting = self.browser.agent.acting.remove(at);
        self.act_ended(&acting);
        let settle = acting.settle.unwrap_or(Settle {
            done: "done",
            loaded: false,
        });
        let buffer = acting.buffer;
        let moved = self.agent_page_address(buffer) != acting.before;
        let loading = self.agent_page_is_loading(buffer);
        let after = settled.as_ref().and_then(|settled| settled.origin);
        let document = new_document(settle.loaded, acting.origin, after);
        let mut fields = self.agent_act_fields(buffer, settle.done);
        if let Ok(fields) = &mut fields {
            let changed = changed(document, moved, settled.as_ref());
            fields["changed"] = json!(changed);
            fields["settled"] = json!(settled.as_ref().is_some_and(|s| s.quiet) && !loading);
            fields["refused"] = json!(self.agent_refused_since(buffer, acting.refused_from));
            // A new document's fields are not the ones filled.
            let kept = settled.as_ref().and_then(|s| s.kept.as_deref());
            if let Some(listed) = kept_fields(&acting.act, kept.filter(|_| !document)) {
                fields["fields"] = listed;
            }
            // A new document's text is its outline's, below.
            if let Some(settled) = settled.filter(|s| !s.added.is_empty() && !document) {
                fields["added"] =
                    json!(fence::fenced("added text", &fence::word(), &settled.added));
            }
        }
        if settle.loaded {
            self.agent_logged(buffer, "browser act: the page loaded", "");
        }
        // The read the call asked, else a new document's outline.
        match (acting.read.or(document.then_some(OUTLINE)), fields) {
            (Some(ask), Ok(fields)) => {
                self.agent_read_into(buffer, ask, (fields, acting.since), acting.reply);
            }
            (_, fields) => {
                let _ = acting.reply.send(fields);
            }
        }
    }

    /// The address the page of `buffer` shows, as an agent is told it, uncleaned.
    pub(super) fn agent_page_address(&self, buffer: BufferId) -> String {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .find(|page| page.buffer == buffer)
            .map(|page| page.carried().0.to_owned())
            .unwrap_or_default()
    }

    /// Whether the page of `buffer` loads.
    pub(super) fn agent_page_is_loading(&self, buffer: BufferId) -> bool {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter()).any(|page| page.buffer == buffer && page.loading.is_some())
    }
}

/// The time origin of the document an act's or `settle`'s value `said` came from, if it is a
/// number.
pub(super) fn origin_of(said: &Value) -> Option<f64> {
    said.get("origin")
        .and_then(Value::as_f64)
        .filter(|origin| origin.is_finite())
}

/// What `settle`'s value `said` holds, in its expected shape only; its text cleaned and cut to
/// [`MOST_ADDED`] characters, with `…` where it was cut.
fn settled_of(said: &Value) -> Option<Settled> {
    let quiet = said.get("quiet")?.as_bool()?;
    let records = said.get("records")?.as_u64()?;
    let added = said.get("added")?.as_str()?;
    let cut = said.get("cut").and_then(Value::as_bool) == Some(true);
    let mut text: String = added.chars().take(MOST_ADDED).collect();
    if cut || added.chars().nth(MOST_ADDED).is_some() {
        text.push('…');
    }
    let kept = said.get("kept").and_then(Value::as_array).and_then(|kept| {
        (kept.iter().take(MOST_FIELDS))
            .map(Value::as_bool)
            .collect::<Option<Vec<bool>>>()
    });
    Some(Settled {
        quiet,
        records,
        added: text,
        origin: origin_of(said),
        kept,
    })
}

/// Whether a new document came: a load ran, and the document settled is not the one the act
/// was done in, by their time origins, `before` and `after`. CEF tells a script's route
/// (`history.pushState`) as a load too, which keeps the document and its time origin.
fn new_document(loaded: bool, before: Option<f64>, after: Option<f64>) -> bool {
    loaded && !matches!((before, after), (Some(before), Some(after)) if before == after)
}

/// What changed, as an act's reply says it: a new document if a load ran, else the address if
/// it changed, else the content if the page saw a change, else nothing; unknown if the page
/// did not answer.
fn changed(loaded: bool, moved: bool, settled: Option<&Settled>) -> &'static str {
    match settled {
        _ if loaded => "document",
        _ if moved => "address",
        Some(settled) if settled.records > 0 => "content",
        Some(_) => "nothing",
        None => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{MOST_ADDED, Settled, changed, new_document, settled_of};

    #[test]
    fn a_settle_s_answer_is_read_in_its_shape_and_cut() {
        let said =
            json!({"nonce": "n", "quiet": true, "records": 3, "added": "Results: 2", "cut": false});
        assert_eq!(
            settled_of(&said),
            Some(Settled {
                quiet: true,
                records: 3,
                added: "Results: 2".into(),
                origin: None,
                kept: None,
            })
        );
        let long = "あ".repeat(MOST_ADDED + 5);
        let said = json!({"quiet": false, "records": 1, "added": long});
        let settled = settled_of(&said).unwrap();
        assert_eq!(settled.added.chars().count(), MOST_ADDED + 1);
        assert!(settled.added.ends_with('…'));
        let cut = json!({"quiet": true, "records": 1, "added": "a", "cut": true});
        assert_eq!(settled_of(&cut).unwrap().added, "a…");
        let kept = json!({"quiet": true, "records": 1, "added": "", "kept": [true, false]});
        assert_eq!(settled_of(&kept).unwrap().kept, Some(vec![true, false]));
        let crafted = json!({"quiet": true, "records": 1, "added": "", "kept": [true, "x"]});
        assert_eq!(settled_of(&crafted).unwrap().kept, None);
        for crafted in [
            json!({"quiet": "yes", "records": 1, "added": ""}),
            json!({"quiet": true, "records": -1, "added": ""}),
            json!({"quiet": true, "records": 1, "added": 5}),
            json!({"quiet": true, "added": ""}),
        ] {
            assert_eq!(settled_of(&crafted), None, "{crafted}");
        }
    }

    #[test]
    fn a_route_keeps_its_document() {
        assert!(!new_document(false, Some(1.5), Some(9.0)));
        assert!(
            !new_document(true, Some(1.5), Some(1.5)),
            "a script's route"
        );
        assert!(new_document(true, Some(1.5), Some(9.0)));
        assert!(
            new_document(true, None, Some(1.5)),
            "a load before the act answered"
        );
        assert!(
            new_document(true, Some(1.5), None),
            "the page did not answer"
        );
    }

    #[test]
    fn what_changed_is_the_load_then_the_address_then_the_content() {
        let quiet = |records| Settled {
            quiet: true,
            records,
            added: String::new(),
            origin: None,
            kept: None,
        };
        assert_eq!(changed(true, true, Some(&quiet(4))), "document");
        assert_eq!(changed(true, false, None), "document");
        assert_eq!(changed(false, true, Some(&quiet(0))), "address");
        assert_eq!(changed(false, false, Some(&quiet(2))), "content");
        assert_eq!(changed(false, false, Some(&quiet(0))), "nothing");
        assert_eq!(changed(false, false, None), "unknown");
    }
}
