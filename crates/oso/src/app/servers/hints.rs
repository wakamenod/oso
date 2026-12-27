//! Inlay hints (ADR 0369, section 4), on the UI thread: which lines are asked about and when, and
//! what an answer shows.
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server.
//!
//! - Asked about are the lines each window shows of a buffer where hints are on, and a screen above
//!   and below, only while a window shows lines whose hints are not held. Off costs one look at two
//!   fields an event.
//! - An ask goes [`EDIT_REST`] after the last edit and [`SCROLL_REST`] after the last scroll, one at
//!   a time for a buffer, and never sooner after an answer than a pause. A server that says again
//!   and again that its hints are old, and then gives the same ones, doubles the pause, up to
//!   [`PAUSE_MOST`].
//! - An edit gives up the ask under way, whose answer would be about another text: the next one
//!   cancels it, no sooner than [`PAUSE`] after it was sent. A scroll waits for its answer.
//! - What is kept is the hints of the lines in view and around them. What is held says no more than
//!   that: it goes when hints go off, however soon they are on again.
//! - Nothing is said of a failure, as the person asked for nothing. After [`TRIES`] in a row the
//!   lines are left alone until the text or the view changes, or the server says to ask again.

use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::{AskAt, HintView};
use oso_lsp::server::{Answered, AskContext, AskFailure, AskKind};

use super::super::App;
use super::asks::{Asker, Who};

/// How long edits rest before the lines are asked about again.
const EDIT_REST: Duration = Duration::from_millis(200);

/// How long the view rests before lines new in it are asked about.
const SCROLL_REST: Duration = Duration::from_millis(100);

/// The least time from an answer to the next ask, and the most, for a server whose hints stay the
/// same however often it says they are old.
const PAUSE: Duration = Duration::from_millis(500);
const PAUSE_MOST: Duration = Duration::from_secs(4);

/// How many asks may fail in a row before the lines are left alone.
const TRIES: u32 = 3;

/// The buffers whose hints are asked for.
#[derive(Debug, Default)]
pub(super) struct Hinting(HashMap<BufferId, Watched>);

/// One buffer, and what is held of its hints.
#[derive(Debug)]
struct Watched {
    /// The server's session, as another one knows nothing of this.
    session: usize,
    revision: u64,
    /// How often hints went off in the buffer, as the editor counts.
    went_off: u64,
    views: Vec<HintView>,
    /// The lines whose hints are those of the text as it is, in order and apart.
    held: Vec<Range<usize>>,
    /// When the edits or the view have rested, and when the pause after an answer is over.
    rested: Instant,
    paused: Instant,
    pause: Duration,
    asking: Option<Asking>,
    /// The asks that failed since the last answer.
    failed: u32,
    /// The server said its hints are old, and no answer came since.
    refreshing: bool,
}

/// The ask under way.
#[derive(Debug)]
struct Asking {
    lines: Range<usize>,
    sent: Instant,
    /// The server said since that its hints are old: the answer shows, and is asked for again.
    old: bool,
}

impl Watched {
    fn new(session: usize, now: Instant, revision: u64, views: Vec<HintView>) -> Self {
        Self {
            session,
            revision,
            went_off: 0,
            views,
            held: Vec::new(),
            rested: now,
            paused: now,
            pause: PAUSE,
            asking: None,
            failed: 0,
            refreshing: false,
        }
    }

    /// The buffer is at `revision` and its windows show `views`.
    fn looked(&mut self, now: Instant, revision: u64, views: Vec<HintView>) {
        if revision != self.revision {
            self.revision = revision;
            self.held.clear();
            self.pause = PAUSE;
            self.rested = now + EDIT_REST;
            self.give_up();
        } else if views != self.views {
            self.rested = self.rested.max(now + SCROLL_REST);
        }
        self.views = views;
    }

    /// Hints went off in the buffer `count` times by now. If that is more than when last looked,
    /// it kept none of those held, though they are on again: a switch off and on again can come
    /// between two looks. An ask under way still answers about the text as it is.
    fn switched(&mut self, count: u64) {
        if self.went_off != count {
            self.went_off = count;
            self.held.clear();
            self.failed = 0;
        }
    }

    /// The ask under way, if any, is about another text: the next goes a pause after it was sent.
    fn give_up(&mut self) {
        if let Some(asking) = self.asking.take() {
            self.paused = asking.sent + PAUSE;
        }
    }

    /// The server says that its hints are old.
    fn refresh(&mut self) {
        self.held.clear();
        self.failed = 0;
        self.refreshing = true;
        if let Some(asking) = &mut self.asking {
            asking.old = true;
        }
    }

    /// The lines to ask about next: around the first window that shows some not held.
    fn wanted(&self) -> Option<Range<usize>> {
        let held = |seen: &Range<usize>| {
            (self.held.iter()).any(|held| held.start <= seen.start && seen.end <= held.end)
        };
        (self.views.iter())
            .find(|view| !view.seen.is_empty() && !held(&view.seen))
            .map(|view| view.around.clone())
    }

    /// When to ask about the lines wanted, if any are and no ask is under way.
    fn due(&self) -> Option<Instant> {
        (self.asking.is_none() && self.wanted().is_some()).then(|| self.rested.max(self.paused))
    }

    /// The lines to ask about now, whose ask is then under way.
    fn ask(&mut self, now: Instant) -> Option<Range<usize>> {
        self.due().filter(|&due| due <= now)?;
        let lines = self.wanted()?;
        self.asking = Some(Asking {
            lines: lines.clone(),
            sent: now,
            old: false,
        });
        Some(lines)
    }

    /// The ask under way was answered about the text as it is, and `changed` what shows. Returns
    /// the lines to keep the hints of.
    fn answered(&mut self, now: Instant, asking: Asking, changed: bool) -> Vec<Range<usize>> {
        self.failed = 0;
        let refreshed = std::mem::take(&mut self.refreshing) || asking.old;
        self.pause = match refreshed && !changed {
            true => (self.pause * 2).min(PAUSE_MOST),
            false => PAUSE,
        };
        self.paused = now + self.pause;
        if !asking.old {
            self.held.push(asking.lines.clone());
        }
        let around = self.views.iter().map(|view| view.around.clone());
        let keep = merged(around.chain([asking.lines]).collect());
        self.held = merged(std::mem::take(&mut self.held));
        // What is let go is not held either.
        self.held.retain(|held| {
            (keep.iter()).any(|kept| kept.start <= held.start && held.end <= kept.end)
        });
        keep
    }

    /// The ask under way came to nothing.
    fn failed(&mut self, now: Instant, asking: Asking) {
        self.failed = self.failed.saturating_add(1);
        self.paused = now + self.pause;
        if self.failed >= TRIES && !asking.old {
            self.held = merged(
                std::mem::take(&mut self.held)
                    .into_iter()
                    .chain([asking.lines])
                    .collect(),
            );
        }
    }
}

/// `ranges` in order, those that meet as one.
fn merged(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_unstable_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

impl App {
    /// Before the loop waits, once the events' edits went to the servers: asks for the hints of
    /// lines in view that are due, and lets go of those of a buffer no server follows any more.
    pub(in crate::app) fn inlay_hints_if_due(&mut self) {
        if !self.editor.hints_anywhere() && self.servers.hinting.0.is_empty() {
            return;
        }
        let now = Instant::now();
        let views = self.editor.hint_views();
        (self.servers.hinting.0).retain(|id, _| views.iter().any(|(shown, _)| shown == id));
        for (id, views) in views {
            let Some(revision) = self.editor.buffer(id).map(Buffer::revision) else {
                continue;
            };
            let Some(index) = self.quietly_asked_server(id) else {
                self.servers.hinting.0.remove(&id);
                if self.editor.keep_hints_on(id, &[]) {
                    self.request_redraw();
                }
                continue;
            };
            let session = self.servers.running[index].session;
            let watched = (self.servers.hinting.0)
                .entry(id)
                .or_insert_with(|| Watched::new(session, now, revision, views.clone()));
            if watched.session != session {
                *watched = Watched::new(session, now, revision, views);
            } else {
                watched.looked(now, revision, views);
            }
            watched.switched(self.editor.hints_went_off(id));
            if let Some(lines) = watched.ask(now) {
                self.ask_inlay_hints(index, (id, revision), &lines);
            }
        }
    }

    /// When the next lines are asked about, for the loop's wake.
    pub(in crate::app) fn inlay_hints_deadline(&self) -> Option<Instant> {
        self.servers
            .hinting
            .0
            .values()
            .filter_map(Watched::due)
            .min()
    }

    /// Asks server `index` for the hints of buffer lines `lines` of `id`, by itself.
    fn ask_inlay_hints(
        &mut self,
        index: usize,
        (id, revision): (BufferId, u64),
        lines: &Range<usize>,
    ) {
        let Some(text) = self.editor.buffer(id).map(Buffer::text) else {
            return;
        };
        let at = |line: usize| match line < text.line_count() {
            true => text.line_start(line),
            false => text.len(),
        };
        let (start, end) = (at(lines.start), at(lines.end));
        let at = AskAt {
            buffer: id,
            revision,
            offset: start,
            agent: false,
        };
        let context = AskContext::Range { start, end };
        self.send_ask(index, (at, AskKind::Hints, context), Who::Host);
    }

    /// The server of `session` said that its hints are old, for each buffer it has.
    pub(super) fn inlay_hints_are_old(&mut self, session: usize) {
        for watched in self.servers.hinting.0.values_mut() {
            if watched.session == session {
                watched.refresh();
            }
        }
    }

    /// Server `index` answered an ask for hints, which `taken` made: they show, unless the text
    /// changed since, hints went off there or no window shows the buffer.
    pub(super) fn inlay_hints_answered(
        &mut self,
        index: usize,
        taken: Option<(BufferId, Asker)>,
        outcome: Result<Answered, AskFailure>,
    ) {
        let session = self.servers.running[index].session;
        let watched = taken.and_then(|(id, asker)| {
            let watched = (self.servers.hinting.0.get_mut(&id))
                .filter(|watched| watched.session == session)?;
            Some((id, asker, watched))
        });
        let Some((id, asker, watched)) = watched else {
            return;
        };
        let revision = self.editor.buffer(id).map(Buffer::revision);
        // About another text: the edits' rest asks again.
        if revision != Some(asker.at(id).revision) {
            watched.give_up();
            return;
        }
        let Some(asking) = watched.asking.take() else {
            return;
        };
        let now = Instant::now();
        let Ok(Answered::Hints(hints)) = outcome else {
            watched.failed(now, asking);
            return;
        };
        if !self.editor.hints_on(id) {
            return;
        }
        let mut changed = (self.editor).set_hints_but_at_cursors(id, asking.lines.clone(), &hints);
        let keep = watched.answered(now, asking, changed);
        changed |= self.editor.keep_hints_on(id, &keep);
        if changed {
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests;
