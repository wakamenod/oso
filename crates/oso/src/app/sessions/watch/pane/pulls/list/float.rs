//! `*pulls: SPACE*` in its buffer float (ADR 0243, as amended): the list, the pull request chosen
//! in it, which its bar is on, and its place. The float's keys move its cursor as any buffer's;
//! after each event the cursor goes on, the way it went, to the next line that names a pull
//! request, so that the bar is never on a heading.
//!
//! Must not depend on: the record, the jobs or how a frame is drawn; the list's text comes laid
//! out, and the editor shows it.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{Editor, FloatRefused, PullAct};
use oso_core::frame::{Bound, FloatPlace, Percent};
use oso_core::selection::SelectionSet;
use oso_core::syntax::Highlights;

use crate::app::draw::edges::PullsShown;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::view::{Laid, NotAdded, Target};

/// Its place: wide enough for a row's columns, where the frame is.
const PLACE: FloatPlace = FloatPlace::Centred {
    columns: Bound {
        max: 150,
        share: Percent::new(90),
        least: 0,
    },
    rows: Bound {
        max: 24,
        share: Percent::new(60),
        least: 0,
    },
};

/// The list, while its float is open.
#[derive(Debug)]
pub(in crate::app) struct PullsList {
    pub(super) buffer: BufferId,
    /// The space it shows, or every open one.
    pub(super) space: Option<SpaceId>,
    pub(super) laid: Laid,
    /// What `+` last added none for, until the next `+`, `g` or opening.
    pub(super) not_added: Option<NotAdded>,
    /// The columns its text was laid out for.
    pub(super) columns: usize,
    /// The pull request the bar is on, and its line.
    chosen: Option<(usize, Target)>,
    /// Whether the cursor has yet to go to it: the text was written while a prompt hid the float.
    owed: bool,
}

impl PullsList {
    /// A list of `space`, or of every open one, in a new buffer called after `name`, in no float.
    pub(super) fn new(editor: &mut Editor, name: &str, space: Option<SpaceId>) -> Self {
        let buffer = editor.add_internal_buffer(format!("*pulls: {name}*"), Mode::SpacePulls);
        editor.set_wraps(buffer, false);
        Self {
            buffer,
            space,
            laid: Laid::default(),
            not_added: None,
            columns: 0,
            chosen: None,
            owed: false,
        }
    }

    /// Shows it in its float, in place of any open, its first pull request chosen.
    pub(super) fn open(&mut self, editor: &mut Editor) -> Result<(), FloatRefused> {
        editor.open_buffer_float(self.buffer, PLACE)?;
        self.owed = true;
        self.settle(editor);
        Ok(())
    }

    /// Whether its float is open, hidden under a prompt or not.
    pub(super) fn is_open(&self, editor: &Editor) -> bool {
        editor.buffer_float() == Some(self.buffer)
    }

    /// Closes its float, if it is open, and takes its buffer away.
    pub(super) fn close(self, editor: &mut Editor) {
        if self.is_open(editor) {
            editor.close_buffer_float();
        }
        let _ = editor.remove_internal_buffer(self.buffer);
    }

    /// The person's next `+` or `g`: why the last one was not added goes.
    pub(super) fn ask_again(&mut self) {
        self.not_added = None;
    }

    /// The pull request the bar is on.
    pub(super) fn chosen(&self) -> Option<&Target> {
        self.chosen.as_ref().map(|(_, target)| target)
    }

    /// What its float's edge and bar say of it.
    pub(in crate::app) fn shown(&self) -> PullsShown {
        PullsShown {
            all: self.space.is_none(),
            on_one: self.chosen.is_some(),
        }
    }

    /// Writes `laid`, the bar staying on its pull request, or where that was once it is gone.
    /// Returns whether anything changed.
    pub(super) fn write(&mut self, editor: &mut Editor, laid: Laid) -> bool {
        if laid == self.laid {
            return false;
        }
        write(editor, self.buffer, &laid);
        self.laid = laid;
        self.chosen = match self.chosen.take() {
            Some((line, target)) => {
                let at = (self.laid.targets.iter()).find(|(_, other)| *other == target);
                at.or_else(|| self.down_from(line)).cloned()
            }
            None => self.laid.targets.first().cloned(),
        };
        self.owed = true;
        self.settle(editor);
        true
    }

    /// Brings the bar and the cursor together, while the float shows: the bar goes where a key or
    /// a click took the cursor, or on to the next pull request the way it went. A region a drag
    /// selected stays.
    pub(super) fn settle(&mut self, editor: &mut Editor) {
        if editor.buffer_float_layout().is_none() || editor.window().buffer() != self.buffer {
            return;
        }
        let (window, buffer) = editor.current();
        if window.selections.mark_active().is_active()
            && !window.selections.primary().range().is_empty()
        {
            return;
        }
        let line = (buffer
            .text()
            .offset_to_point(window.selections.primary().cursor))
        .row;
        if !self.owed && self.chosen.as_ref().is_none_or(|(at, _)| *at != line) {
            let down = (self.chosen.as_ref()).is_none_or(|(at, _)| line > *at);
            self.chosen = if down {
                self.down_from(line)
            } else {
                self.up_from(line)
            }
            .cloned();
        }
        self.owed = false;
        let Some(to) = self.chosen.as_ref().map(|(at, _)| *at) else {
            return;
        };
        if to != line {
            let (window, buffer) = editor.current_mut();
            window.selections = SelectionSet::new(buffer.text().line_start(to));
            editor.follow_cursor();
        }
    }

    /// The first pull request on `line` or below it, else the last one.
    fn down_from(&self, line: usize) -> Option<&(usize, Target)> {
        let targets = &self.laid.targets;
        (targets.iter().find(|(at, _)| *at >= line)).or(targets.last())
    }

    /// The last pull request on `line` or above it, else the first one.
    fn up_from(&self, line: usize) -> Option<&(usize, Target)> {
        let targets = &self.laid.targets;
        (targets.iter().rfind(|(at, _)| *at <= line)).or(targets.first())
    }
}

/// Whether `act` closes the list: what shows the pull request elsewhere does, unless it cannot,
/// as `*pr: #N*` needs a `trusted` project of its repository.
pub(super) fn closes(act: PullAct, trusted: bool) -> bool {
    match act {
        PullAct::Open => true,
        PullAct::View => trusted,
        PullAct::CopyLink | PullAct::Forget => false,
    }
}

/// Puts `laid` in the list's `buffer`: its text, in its faces.
fn write(editor: &mut Editor, buffer: BufferId, laid: &Laid) {
    editor.set_internal_text(buffer, &laid.text);
    let mut faces = Highlights::new(laid.text.len());
    for (range, face) in &laid.faces {
        faces.replace(range.clone(), [(range.len(), Some(*face))]);
    }
    let _ = editor.set_internal_highlights(buffer, faces);
}

#[cfg(test)]
mod tests;
