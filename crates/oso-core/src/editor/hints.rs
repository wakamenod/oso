//! Where inlay hints show (ADR 0369): the setting, the person's switch for every buffer and the
//! one for a single buffer; which lines of a buffer are in view, for the host to ask a language
//! server about; and no hints on a line that holds a cursor of a window on the buffer.
//!
//! Must not depend on: `command`, `keymap` or a language server; the host asks and hands over what
//! was answered.
//!
//! - A switch for every buffer reaches the setting's modes, and ends the switches of single
//!   buffers, as a global minor mode does.
//! - Where hints are off a buffer keeps none, whether a switch, the setting or a change of its mode
//!   turned them off. Each time is counted ([`Editor::hints_went_off`]), so that a host that sees
//!   them on before and after still asks again.
//! - A line's hints come back when the cursor leaves it, with no new ask: it keeps them.

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use super::Editor;
use crate::buffer::{Buffer, BufferId, Mode};
use crate::display_map::{DisplayPoint, Hint};
use crate::sum_tree::Bias;

/// The most lines whose hints show or hide each on its own after one command. Past them, the
/// windows follow in one change from the first such line to the last.
const LINES_APART: usize = 16;

/// `[lsp.inlay-hints]`: whether hints show when oso starts, and where.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HintSettings {
    pub show: bool,
    /// The modes whose buffers show them, or every one.
    pub modes: Option<Vec<Mode>>,
}

/// Where hints show: the setting, and what the person switched since.
#[derive(Debug, Default)]
pub(super) struct HintChoices {
    settings: HintSettings,
    everywhere: bool,
    /// The buffers with a switch of their own.
    here: HashMap<BufferId, bool>,
    /// How often hints went off in a buffer.
    went_off: HashMap<BufferId, u64>,
}

/// The lines of a buffer one window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintView {
    pub seen: Range<usize>,
    /// Those and a screen more above and below.
    pub around: Range<usize>,
}

impl Editor {
    /// Takes `settings` as the configuration gives them. A `show` that is as it was leaves the
    /// person's switch alone. Whether the buffers that show hints may have changed.
    pub fn set_hint_settings(&mut self, settings: HintSettings) -> bool {
        if self.hints.settings == settings {
            return false;
        }
        if self.hints.settings.show != settings.show {
            self.hints.everywhere = settings.show;
        }
        self.hints.settings = settings;
        self.drop_hints_where_off();
        true
    }

    /// Whether hints show in every buffer of the setting's modes.
    pub fn hints_everywhere(&self) -> bool {
        self.hints.everywhere
    }

    /// Whether the setting has hints for buffers of `mode`.
    pub fn hints_are_for(&self, mode: Mode) -> bool {
        (self.hints.settings.modes.as_ref()).is_none_or(|modes| modes.contains(&mode))
    }

    /// Whether any buffer may show hints. O(buffers switched on their own).
    pub fn hints_anywhere(&self) -> bool {
        self.hints.everywhere || self.hints.here.values().any(|&on| on)
    }

    /// Whether buffer `id` shows hints: never in CSV mode, whose lines are lined up in their place
    /// (ADR 0384).
    pub fn hints_on(&self, id: BufferId) -> bool {
        self.buffer(id)
            .filter(|buffer| buffer.mode() != Mode::Csv)
            .is_some_and(|buffer| match self.hints.here.get(&id) {
                Some(&on) => on,
                None => self.hints.everywhere && self.hints_are_for(buffer.mode()),
            })
    }

    /// Switches hints on or off in every buffer of the setting's modes, and ends what single
    /// buffers were switched to.
    pub fn show_hints_everywhere(&mut self, on: bool) {
        self.hints.everywhere = on;
        self.hints.here.clear();
        self.drop_hints_where_off();
    }

    /// Switches hints on or off in buffer `id` alone, whatever its mode.
    pub fn show_hints_in(&mut self, id: BufferId, on: bool) {
        if self.buffer(id).is_some() {
            self.hints.here.insert(id, on);
            self.drop_hints_where_off();
        }
    }

    /// How often hints went off in buffer `id`: what was known of its hints before the last time
    /// is known no more.
    pub fn hints_went_off(&self, id: BufferId) -> u64 {
        self.hints.went_off.get(&id).copied().unwrap_or_default()
    }

    /// Lets the hints of buffers where they are off go, and what is held of buffers that are gone.
    fn drop_hints_where_off(&mut self) {
        // The internal ones too, as a library's class (ADR 0356).
        let open: Vec<BufferId> = self.buffers.iter().map(|(id, _)| *id).collect();
        self.hints.here.retain(|id, _| open.contains(id));
        self.hints.went_off.retain(|id, _| open.contains(id));
        for id in open {
            if !self.hints_on(id) {
                self.hints_go_off(id);
            }
        }
    }

    /// Hints are off in buffer `id`: it keeps none.
    fn hints_go_off(&mut self, id: BufferId) {
        self.keep_hints_on(id, &[]);
        *self.hints.went_off.entry(id).or_default() += 1;
    }

    /// Shows `hints`, which a server gave for lines `lines` of buffer `id`, in place of theirs, and
    /// keeps those on lines that hold a cursor from showing. Whether what is kept or shown changed.
    pub fn set_hints_but_at_cursors(
        &mut self,
        id: BufferId,
        lines: Range<usize>,
        hints: &[Hint],
    ) -> bool {
        let held = self.cursor_lines(id);
        self.change_hints(id, lines.clone(), |buffer| {
            buffer.set_hints_but(lines, hints, &held)
        })
    }

    /// Lets the hints of buffer `id` go but those on `lines`, which are in order and apart. Whether
    /// any went.
    pub fn keep_hints_on(&mut self, id: BufferId, lines: &[Range<usize>]) -> bool {
        let starts = std::iter::once(0).chain(lines.iter().map(|kept| kept.end));
        let ends = (lines.iter().map(|kept| kept.start)).chain(std::iter::once(usize::MAX));
        let mut went = false;
        for (start, end) in starts.zip(ends).filter(|(start, end)| start < end) {
            // Only from the first such line to the last, so that a window wraps no more again.
            let with = (self.buffer(id)).and_then(|buffer| buffer.lines_with_hints(start..end));
            if let Some(with) = with {
                went |= self.set_hints(id, with, &[]);
            }
        }
        went
    }

    /// After each command: in each buffer a window shows, the lines that hold a cursor show no
    /// hints, and those a cursor left show theirs again. One whose new mode has none keeps none.
    /// Nothing for a buffer with none.
    /// O(windows) with no hints, else O(cursors · log h).
    pub(crate) fn hide_hints_at_cursors(&mut self) {
        let mut ids: Vec<BufferId> = (self.windows.iter())
            .map(crate::window::Window::buffer)
            .filter(|&id| self.buffer(id).is_some_and(Buffer::has_hints))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            if !self.hints_on(id) {
                self.hints_go_off(id);
                continue;
            }
            let cursors = self.cursor_lines(id);
            let kept: BTreeSet<usize> = (self.buffer(id))
                .map(Buffer::lines_keeping_hints)
                .unwrap_or_default()
                .into_iter()
                .collect();
            let turned: Vec<usize> = cursors.symmetric_difference(&kept).copied().collect();
            let show = |buffer: &mut Buffer, line: usize| {
                buffer.show_hints(line..line + 1, !cursors.contains(&line))
            };
            match (turned.first(), turned.last()) {
                (Some(&first), Some(&last)) if turned.len() > LINES_APART => {
                    self.change_hints(id, first..last + 1, |buffer| {
                        // Each line in turn: `any` would stop at the first that changed.
                        turned.iter().filter(|&&line| show(buffer, line)).count() > 0
                    });
                }
                _ => {
                    for &line in &turned {
                        self.change_hints(id, line..line + 1, |buffer| show(buffer, line));
                    }
                }
            }
        }
    }

    /// The buffers the tiled windows show where hints are on, each with the lines each window
    /// shows of it.
    pub fn hint_views(&self) -> Vec<(BufferId, Vec<HintView>)> {
        let mut views: Vec<(BufferId, Vec<HintView>)> = Vec::new();
        for (window, _) in self.frame().windows() {
            let Some(window) = self.window_by_id(*window) else {
                continue;
            };
            let id = window.buffer();
            let Some(buffer) = self.buffer(id).filter(|_| self.hints_on(id)) else {
                continue;
            };
            let (display, text) = (buffer.display(), buffer.text());
            // A line takes a row at least, so a wrapped window shows no more lines than rows.
            let rows = window.size().rows;
            let line = |row: usize| match row < display.row_count() {
                true => {
                    let at = display.display_point_to_offset(DisplayPoint::new(row, 0), Bias::Left);
                    text.offset_to_point(at).row
                }
                false => text.line_count(),
            };
            let top = window.scroll().start.min(text.len());
            let top = display.offset_to_display_point(top).row;
            let view = HintView {
                seen: line(top)..line(top + rows),
                around: line(top.saturating_sub(rows))..line(top + 2 * rows),
            };
            match views.iter_mut().find(|(seen, _)| *seen == id) {
                Some((_, views)) => views.push(view),
                None => views.push((id, vec![view])),
            }
        }
        views
    }
}

#[cfg(test)]
mod tests;
