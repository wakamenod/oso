//! The window of previews (ADR 0360, step 3): what its commands ask of the host, a file's named
//! previews as rows, and the buffer that lists them.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host chooses the preview and opens the window.
//!
//! - The previews are the definitions the worker reported: nothing is parsed here, and a buffer
//!   that may hold secrets has none.
//! - An annotation of Google's that stands for several previews has a row for each: [`GOOGLES`].
//! - The list's buffer is internal, read-only and withheld from agents, and is killed as a
//!   person's buffer is.

use std::ops::Range;

use super::Editor;
use crate::buffer::{Buffer, BufferId, Mode};
use crate::rope::Rope;
use crate::selection::SelectionSet;
use crate::syntax::{Defun, DefunKind, Highlights};

/// The most previews of a file.
const MAX_PREVIEWS: usize = 500;

/// The most bytes read of a preview's name.
const NAME_BYTES: usize = 200;

/// Google's annotations that stand for several previews, each with the names of its own, in the
/// order of `androidx.compose.ui:ui-tooling-preview` 1.7.6.
const GOOGLES: [(&str, &[&str]); 4] = [
    ("PreviewLightDark", &["Light", "Dark"]),
    ("PreviewDynamicColors", &["Red", "Blue", "Green", "Yellow"]),
    (
        "PreviewScreenSizes",
        &[
            "Phone",
            "Phone - Landscape",
            "Unfolded Foldable",
            "Tablet",
            "Desktop",
        ],
    ),
    (
        "PreviewFontScale",
        &["85%", "100%", "115%", "130%", "150%", "180%", "200%"],
    ),
];

/// What a command asks of the host for the window of previews.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewRequest {
    /// List those of the selected window's file beside it.
    Open,
    /// Choose the one after or, if not `forward`, before.
    Step { forward: bool },
    /// Go to the chosen one in the code.
    Visit,
    /// Draw the chosen one again.
    Refresh,
    /// The person agreed that the project's are drawn: the `y` of the host's question.
    Draw,
    /// The person picked the scheme of this name, and agreed with it.
    Scheme(String),
    /// End the drawing.
    Stop,
    /// Save the chosen one's picture to the new file at this path.
    SavePicture(String),
}

/// A file's named preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedPreview {
    /// What it is listed by, on one row, escaped; empty if it has no name. One of several that an
    /// annotation stands for is listed by its function's name and its own.
    pub name: String,
    /// The line it starts on, from 1.
    pub line: usize,
    /// Its first byte, and the byte after its last: in Kotlin, of its annotation, which several
    /// can share.
    pub start: usize,
    pub end: usize,
    /// The definition it belongs to, which several can share: itself, or in Kotlin the function,
    /// which starts after its annotations.
    pub definition: Range<usize>,
    /// The definition's own name on one row, escaped, and the preview's if that is another.
    pub function: String,
    pub own: Option<String>,
}

/// What the editor knows of the window of previews.
#[derive(Debug, Default)]
pub(super) struct Previews {
    requests: Vec<PreviewRequest>,
    /// The list's buffer, and the file its header names.
    label: Option<(BufferId, String)>,
    /// One is being drawn.
    drawing: bool,
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_preview(&mut self, request: PreviewRequest) {
        self.previews.requests.push(request);
    }

    /// What commands asked of the host for previews, oldest first.
    pub fn take_preview_requests(&mut self) -> Vec<PreviewRequest> {
        std::mem::take(&mut self.previews.requests)
    }

    /// Says whether the host draws one, which `C-g` then ends.
    pub fn set_preview_drawing(&mut self, drawing: bool) {
        self.previews.drawing = drawing;
    }

    /// Asks the host to end the drawing, if there is one.
    pub fn stop_preview(&mut self) {
        if self.previews.drawing {
            self.request_preview(PreviewRequest::Stop);
        }
    }

    /// The previews in `buffer`, in its order, as its grammar found them last; `None` where no
    /// definitions are known: before the first report, and in one that may hold secrets.
    pub fn named_previews(&self, buffer: BufferId) -> Option<Vec<NamedPreview>> {
        let buffer = self.buffer(buffer)?;
        let text = buffer.text();
        let defuns = buffer.defuns()?;
        let mut marks = (defuns.marks())
            .filter(|mark| mark.kind == DefunKind::Mark)
            .peekable();
        let mut previews = Vec::new();
        for defun in defuns.iter().filter(|d| d.kind == DefunKind::Preview) {
            if previews.len() >= MAX_PREVIEWS {
                break;
            }
            let before = previews.len();
            while let Some(mark) = marks.next_if(|mark| mark.range.end <= defun.range.start) {
                // One whose function the grammar lost for a moment is not the next one's.
                if defuns.after(mark.range.start) == Some(defun) {
                    previews.extend(of_mark(text, mark, defun));
                }
            }
            if previews.len() == before {
                previews.push(named(text, defun, defun));
            }
        }
        previews.truncate(MAX_PREVIEWS);
        Some(previews)
    }

    /// Adds the buffer that lists previews: internal, read-only and withheld from agents. Shown
    /// in no window yet.
    pub fn add_previews(&mut self) -> BufferId {
        let id = self.add_internal_buffer("*previews*", Mode::Previews);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        id
    }

    /// Writes the list `id` of the previews of the file `of`, with its `highlights`, the cursor
    /// of each window that shows it on the row `row`, in view.
    pub fn set_previews(
        &mut self,
        id: BufferId,
        of: impl Into<String>,
        (text, highlights): (&str, Highlights),
        row: usize,
    ) {
        if !self.buffer(id).is_some_and(is_previews) {
            return;
        }
        self.previews.label = Some((id, of.into()));
        self.set_internal_text(id, text);
        let _ = self.set_internal_highlights(id, highlights);
        let start = self.buffer(id).map_or(0, |buffer| {
            let text = buffer.text();
            text.line_start(row.min(text.line_count().saturating_sub(1)))
        });
        for window in &mut self.windows {
            if window.buffer() == id {
                window.selections = SelectionSet::new(start);
            }
        }
        self.follow_buffer_windows(id);
    }

    /// The file whose previews `buffer` lists, as its header names it.
    pub(super) fn previews_label(&self, buffer: BufferId) -> Option<&str> {
        (self.previews.label.as_ref())
            .filter(|(id, _)| *id == buffer)
            .map(|(_, label)| label.as_str())
    }

    /// Goes to `offset`, where a preview starts, in the current buffer, with one cursor, and
    /// sets the mark where the cursor was, as `imenu` does.
    pub fn go_to_preview(&mut self, offset: usize) {
        let offset = offset.min(self.current().1.text().len());
        self.go_to_keeping_mark(offset);
    }
}

/// The previews that the annotation `mark` stands for, of the definition `defun`.
fn of_mark(text: &Rope, mark: &Defun, defun: &Defun) -> Vec<NamedPreview> {
    let one = named(text, mark, defun);
    let end = mark.range.end.min(mark.range.start + NAME_BYTES);
    let annotation = text.slice(mark.range.start..end).to_string();
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
    let whole = annotation
        .trim_start_matches('@')
        .split(|c| !part(c))
        .next();
    let called = whole.and_then(|whole| whole.rsplit('.').next());
    let Some((_, names)) = GOOGLES.iter().find(|(name, _)| Some(*name) == called) else {
        return vec![one];
    };
    (names.iter())
        .map(|name| NamedPreview {
            name: format!("{} · {name}", one.function),
            own: Some((*name).to_owned()),
            ..one.clone()
        })
        .collect()
}

/// The preview that `own` is, of the definition `defun`: by its own name, else by the definition's.
fn named(text: &Rope, own: &Defun, defun: &Defun) -> NamedPreview {
    let shown = |name: &Range<usize>| {
        let end = name.end.min(name.start + NAME_BYTES);
        super::messages::row_text(&text.slice(name.start..end).to_string())
    };
    // A definition that is its own preview has one name for both.
    let other = !own.name.is_empty() && own.range != defun.range;
    let function = shown(&defun.name);
    let own_name = other.then(|| shown(&own.name));
    NamedPreview {
        name: own_name.clone().unwrap_or_else(|| function.clone()),
        line: text.offset_to_point(own.range.start).row + 1,
        start: own.range.start,
        end: own.range.end,
        definition: defun.range.clone(),
        function,
        own: own_name,
    }
}

/// Whether `buffer` lists previews.
pub(super) fn is_previews(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.mode() == Mode::Previews
}

#[cfg(test)]
mod tests;
