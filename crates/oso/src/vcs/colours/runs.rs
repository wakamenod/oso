//! The runs of a status's hunks (ADR 0127, step 1d): a report's runs over a side's lines, kept
//! within the budget, and laid over the hunks' lines of the last text in a paint.
//!
//! Must not depend on: `app`, `dispatch`, git's runner or the file system; this maps runs it
//! is given.

use std::collections::HashSet;

use oso_core::review::Side;
use oso_core::syntax::Highlights;
use oso_syntax::{Outcome, Report};

use super::{Colours, HunkId, MAX_HELD, cost, index};
use crate::review::view::{Projected, project};
use crate::vcs::layout::lines::{Sides, hunk_runs};

impl Colours {
    /// Takes a report of a document it opened: its runs over the side's lines, all of them
    /// once whole, else those on screen. A report of a key no longer open is dropped.
    pub(super) fn report(&mut self, report: Report<u64>) {
        let Some((id, side)) = self.keys.get(&report.buffer).copied() else {
            return;
        };
        let on_screen = self
            .screen
            .iter()
            .find(|on| on.id == id)
            .and_then(|on| on.sides[index(side)]);
        let Some(state) = self.hunks.get_mut(&id) else {
            return;
        };
        let state_side = &mut state.sides[index(side)];
        let ended = report.done || !matches!(report.outcome, Outcome::Highlights(_));
        let projected = match (&report.outcome, &state_side.open) {
            (Outcome::Highlights(highlights), Some(open)) => {
                let lines = u32::try_from(open.text.max_point().row + 1).unwrap_or(u32::MAX);
                let span = if report.done {
                    Some((1, lines))
                } else {
                    on_screen
                };
                let numbers = span.into_iter().flat_map(|(first, last)| first..=last);
                let projected = project(&open.text, false, highlights, numbers, report.done);
                (projected.lines() > 0).then_some(projected)
            }
            _ => None,
        };
        if !matches!(report.outcome, Outcome::Highlights(_)) {
            state_side.ended = true;
        }
        if ended {
            self.close(id, side);
        }
        if let Some(projected) = projected {
            self.keep(id, side, projected);
        }
    }

    /// Keeps `projected` as `id`'s `side`'s runs, within the budget: past it, those of the
    /// hunks seen longest ago and off screen go first, and a side that still does not fit
    /// keeps none and stays in its diff faces.
    fn keep(&mut self, id: HunkId, side: Side, projected: Projected) {
        let budget = if self.budget == 0 {
            MAX_HELD
        } else {
            self.budget
        };
        let Some(state) = self.hunks.get_mut(&id) else {
            return;
        };
        let old = state.sides[index(side)]
            .projected
            .take()
            .map_or(0, |old| cost(&old));
        self.held = self.held.saturating_sub(old);
        let new = cost(&projected);
        if self.held + new > budget {
            let on: HashSet<HunkId> = self.screen.iter().map(|on| on.id).collect();
            let mut others: Vec<(u64, HunkId)> = (self.hunks.iter())
                .filter(|(other, state)| !on.contains(other) && state.cost() > 0)
                .map(|(other, state)| (state.seen, *other))
                .collect();
            others.sort_unstable_by_key(|(seen, _)| *seen);
            for (_, other) in others {
                if self.held + new <= budget {
                    break;
                }
                if let Some(state) = self.hunks.get_mut(&other) {
                    self.held = self.held.saturating_sub(state.cost());
                    for side in &mut state.sides {
                        side.projected = None;
                    }
                    self.changed.insert(other);
                }
            }
        }
        let Some(state) = self.hunks.get_mut(&id) else {
            return;
        };
        if self.held + new > budget {
            state.sides[index(side)].ended = true;
        } else {
            self.held += new;
            state.sides[index(side)].projected = Some(projected);
        }
        self.changed.insert(id);
    }

    /// The highlights of the last text with the runs that changed since laid over their
    /// hunks' lines, and its generation; none if nothing changed. O(log n) and the hunks'
    /// lines for each hunk changed.
    pub(crate) fn paint(&mut self) -> Option<(u64, Highlights)> {
        if self.changed.is_empty() {
            return None;
        }
        let changed = std::mem::take(&mut self.changed);
        let built = self.built.as_ref()?;
        let highlights = self.highlights.as_mut()?;
        for id in changed {
            let state = self.hunks.get(&id);
            let sides: Sides<'_> = match state {
                Some(state) => [
                    state.sides[0].projected.as_ref(),
                    state.sides[1].projected.as_ref(),
                ],
                None => [None, None],
            };
            for place in self.places.get(&id).into_iter().flatten() {
                let (section, file, hunk) = *place;
                let (Some(span), Some(patch)) = (
                    built.hunk_spans.get(place),
                    built.patches.get(&(section, file)),
                ) else {
                    continue;
                };
                let Some(hunk) = patch.hunks.get(hunk) else {
                    continue;
                };
                let runs = hunk_runs(hunk, sides);
                if runs.iter().map(|(len, _)| len).sum::<usize>() == span.len() {
                    highlights.replace(span.clone(), runs);
                }
            }
        }
        Some((self.generation, highlights.clone()))
    }
}
