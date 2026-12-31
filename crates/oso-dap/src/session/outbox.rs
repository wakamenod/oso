//! What a session's thread reports to the UI (ADR 0371): the state and the news since the UI last
//! looked, within bounds. The UI is woken once until it takes them, so that it can take them as
//! seldom as it wants.
//!
//! Must not depend on: the course, pipes or processes; this holds what they report.

use std::collections::VecDeque;
use std::mem;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::limits::{MOVED_MAX, OUTPUT_BYTES_MAX, REFUSED_MAX};

use super::{News, OutputKind, Report, State, Wake};

/// The box that the session's thread fills and the UI empties.
pub(super) struct Outbox {
    kept: Mutex<Kept>,
    wake: Mutex<Wake>,
}

struct Kept {
    state: State,
    news: VecDeque<News>,
    /// The bytes of output among the news.
    output: usize,
    lost: usize,
    moved: usize,
    refused: usize,
    errors: Vec<String>,
    /// Something new since the UI last took it.
    fresh: bool,
}

/// What a piece of output takes beyond its text, so that short ones count too.
const PIECE_COST: usize = size_of::<News>();

impl Outbox {
    pub(super) fn new(wake: Wake) -> Self {
        Self {
            kept: Mutex::new(Kept {
                state: State::Starting,
                news: VecDeque::new(),
                output: 0,
                lost: 0,
                moved: 0,
                refused: 0,
                errors: Vec::new(),
                fresh: false,
            }),
            wake: Mutex::new(wake),
        }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reports `news` and the state after it.
    pub(super) fn report(&self, state: &State, news: Vec<News>) {
        let mut kept = self.kept();
        if kept.state == *state && news.is_empty() {
            return;
        }
        if kept.state != *state {
            kept.state = state.clone();
        }
        for one in news {
            kept.add(one);
        }
        self.wake(kept);
    }

    /// Reports what came over a stream of the adapter's that has no messages. Nothing once the session
    /// ended: a process that was left may write on.
    pub(super) fn printed(&self, kind: OutputKind, text: String) {
        let mut kept = self.kept();
        if matches!(kept.state, State::Ended(_)) {
            return;
        }
        kept.add(News::Output(kind, text));
        self.wake(kept);
    }

    /// Reports the end, with the last lines of the error stream.
    pub(super) fn ended(&self, state: &State, errors: Vec<String>) {
        let mut kept = self.kept();
        kept.state = state.clone();
        kept.errors = errors;
        self.wake(kept);
    }

    fn wake(&self, mut kept: MutexGuard<'_, Kept>) {
        let first = !mem::replace(&mut kept.fresh, true);
        drop(kept);
        if first {
            (self.wake.lock().unwrap_or_else(PoisonError::into_inner))();
        }
    }

    pub(super) fn take(&self) -> Option<Report> {
        let mut kept = self.kept();
        if !mem::take(&mut kept.fresh) {
            return None;
        }
        (kept.output, kept.moved, kept.refused) = (0, 0, 0);
        Some(Report {
            state: kept.state.clone(),
            news: mem::take(&mut kept.news).into(),
            lost: mem::take(&mut kept.lost),
            errors: mem::take(&mut kept.errors),
        })
    }
}

impl Kept {
    fn add(&mut self, news: News) {
        match &news {
            News::Output(_, text) => self.output += text.len() + PIECE_COST,
            News::Moved(placed) => {
                // A newer word on the same breakpoint takes the older one's place, and one with no
                // number names none.
                let Some(id) = placed.id else { return };
                let same = |old: &News| matches!(old, News::Moved(old) if old.id == Some(id));
                if self.moved > 0
                    && let Some(old) = self.news.iter_mut().rev().find(|old| same(old))
                {
                    *old = news;
                    return;
                }
                if self.moved == MOVED_MAX {
                    return;
                }
                self.moved += 1;
            }
            News::Refused(_) if self.refused == REFUSED_MAX => return,
            News::Refused(_) => self.refused += 1,
            // As many as were asked for.
            News::Placed(..) | News::Told(_) | News::NoStop(_) => {}
        }
        self.news.push_back(news);
        if self.output > OUTPUT_BYTES_MAX {
            self.shed();
        }
    }

    /// Drops the oldest output, down to three quarters of the bound so that it is not done for each
    /// piece. What is no output stays.
    fn shed(&mut self) {
        let (output, lost) = (&mut self.output, &mut self.lost);
        self.news.retain(|news| {
            let News::Output(_, text) = news else {
                return true;
            };
            if *output <= OUTPUT_BYTES_MAX / 4 * 3 {
                return true;
            }
            *output -= text.len() + PIECE_COST;
            *lost += text.len();
            false
        });
    }
}

#[cfg(test)]
mod tests;
