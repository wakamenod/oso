//! The items the person chose from the completion popup before, which show first (ADR 0295):
//! one history per major mode, by the name its modeline gives it, the newest first, repeats
//! kept, scored by recency and frequency as `corfu-history` does with Corfu's defaults.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or I/O; the host keeps the
//! histories in a file, hands over what it read, and takes each new choice.
//!
//! - An item's label is recorded when it goes in from the popup, by any of the person's keys
//!   that insert it, never in a buffer that may hold secrets; a label past
//!   [`COMPLETION_LABEL_MAX`] bytes, or holding a control character, is not.
//! - Each history keeps its last [`COMPLETION_HISTORY_LENGTH`] choices, and at most
//!   [`COMPLETION_HISTORY_MODES`] modes are kept, the one chosen in least recently going first.
//! - A score: an entry's newest place, 0 the newest, lowered by `round(10 * exp(-i / 100))`
//!   for each older repeat at place `i` (`corfu-history-duplicate` and `corfu-history-decay`
//!   10). The newest is always first. Lower shows first.
//! - Nothing of a label reaches a log; `Debug` gives counts.

use std::collections::HashMap;
use std::fmt;

use super::super::super::Editor;

/// The most choices a mode's history keeps, as Emacs's `history-length`.
pub const COMPLETION_HISTORY_LENGTH: usize = 100;

/// The most modes whose histories are kept.
pub const COMPLETION_HISTORY_MODES: usize = 64;

/// The longest label recorded, in bytes.
pub const COMPLETION_LABEL_MAX: usize = 128;

/// The longest mode's name kept, in bytes.
const COMPLETION_MODE_MAX: usize = 32;

/// How much each older repeat counts, and how fast that fades: `corfu-history-duplicate` and
/// `corfu-history-decay`.
const DUPLICATE: f64 = 10.0;
const DECAY: f64 = 10.0;

/// An item the person chose from the popup, for the host to keep: its mode's name and its
/// label. `Debug` gives its mode and the label's length.
#[derive(Clone, PartialEq, Eq)]
pub struct CompletionChosen {
    pub mode: Box<str>,
    pub label: Box<str>,
}

impl fmt::Debug for CompletionChosen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompletionChosen")
            .field("mode", &self.mode)
            .field("bytes", &self.label.len())
            .finish()
    }
}

/// Whether `label` may be recorded.
pub fn completion_label_kept(label: &str) -> bool {
    !label.is_empty() && label.len() <= COMPLETION_LABEL_MAX && !label.chars().any(char::is_control)
}

/// Whether `mode` may name a history.
pub fn completion_mode_kept(mode: &str) -> bool {
    !mode.is_empty() && mode.len() <= COMPLETION_MODE_MAX && !mode.chars().any(char::is_control)
}

/// One mode's history: the labels chosen, the newest first, and their scores once asked.
#[derive(Default)]
struct ModeHistory {
    mode: Box<str>,
    labels: Vec<Box<str>>,
    scores: Option<HashMap<Box<str>, i64>>,
}

impl ModeHistory {
    fn scores(&mut self) -> &HashMap<Box<str>, i64> {
        self.scores.get_or_insert_with(|| scores_of(&self.labels))
    }
}

/// The scores of `labels`, the newest first, as the module says.
fn scores_of(labels: &[Box<str>]) -> HashMap<Box<str>, i64> {
    let decay = -1.0 / (DUPLICATE * DECAY);
    let mut scores: HashMap<Box<str>, i64> = HashMap::with_capacity(labels.len());
    for (place, label) in labels.iter().enumerate() {
        let place_f = f64::from(u32::try_from(place).unwrap_or(u32::MAX));
        // At most 100 places, so the shift is at most 10.
        #[expect(clippy::cast_possible_truncation, reason = "at most DUPLICATE")]
        let shift = (DUPLICATE * (decay * place_f).exp()).round() as i64;
        match scores.get_mut(label) {
            Some(score) => *score -= shift,
            None => {
                scores.insert(label.clone(), i64::try_from(place).unwrap_or(i64::MAX));
            }
        }
    }
    if let Some(newest) = labels.first() {
        scores.insert(newest.clone(), i64::MIN);
    }
    scores
}

/// Every mode's history, the mode chosen in most recently first, and the choices the host has
/// not taken yet.
#[derive(Default)]
pub(in crate::editor) struct CompletionHistories {
    modes: Vec<ModeHistory>,
    chosen: Vec<CompletionChosen>,
}

impl fmt::Debug for CompletionHistories {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompletionHistories")
            .field("modes", &self.modes.len())
            .field("chosen", &self.chosen.len())
            .finish()
    }
}

impl CompletionHistories {
    /// Records that `label` was chosen in `mode`, if it may be.
    pub(super) fn record(&mut self, mode: &str, label: &str) {
        if !completion_label_kept(label) || !completion_mode_kept(mode) {
            return;
        }
        let at = self.modes.iter().position(|kept| &*kept.mode == mode);
        let mut history = match at {
            Some(at) => self.modes.remove(at),
            None => ModeHistory {
                mode: mode.into(),
                ..ModeHistory::default()
            },
        };
        history.labels.insert(0, label.into());
        history.labels.truncate(COMPLETION_HISTORY_LENGTH);
        history.scores = None;
        self.modes.insert(0, history);
        self.modes.truncate(COMPLETION_HISTORY_MODES);
        self.chosen.push(CompletionChosen {
            mode: mode.into(),
            label: label.into(),
        });
    }

    /// The scores of `mode`'s history, by label, if it has one.
    pub(super) fn scores(&mut self, mode: &str) -> Option<&HashMap<Box<str>, i64>> {
        let history = self.modes.iter_mut().find(|kept| &*kept.mode == mode)?;
        Some(history.scores())
    }
}

impl Editor {
    /// The items the person chose from the popup since the last call, the oldest first, for
    /// the host to keep (ADR 0295).
    pub fn take_completion_chosen(&mut self) -> Vec<CompletionChosen> {
        std::mem::take(&mut self.servers.history.chosen)
    }

    /// Replaces every mode's history with `histories`, each a mode's name and its labels, the
    /// newest first, the mode chosen in most recently first, as the host's file and this
    /// instance's choices hold them together (ADR 0295). What may not be kept is left out, and
    /// what is past the bounds. Choices the host has not taken stay to be taken.
    pub fn set_completion_history(&mut self, histories: Vec<(Box<str>, Vec<Box<str>>)>) {
        let mut modes: Vec<ModeHistory> = Vec::new();
        for (mode, labels) in histories {
            if modes.len() == COMPLETION_HISTORY_MODES
                || !completion_mode_kept(&mode)
                || modes.iter().any(|kept| kept.mode == mode)
            {
                continue;
            }
            let labels: Vec<Box<str>> = (labels.into_iter())
                .filter(|label| completion_label_kept(label))
                .take(COMPLETION_HISTORY_LENGTH)
                .collect();
            if !labels.is_empty() {
                modes.push(ModeHistory {
                    mode,
                    labels,
                    scores: None,
                });
            }
        }
        self.servers.history.modes = modes;
    }
}

#[cfg(test)]
mod tests;
