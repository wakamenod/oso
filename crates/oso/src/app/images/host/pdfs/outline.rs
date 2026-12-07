//! pdf-tools' outline of a PDF (ADR 0231, step 5d-1): `o` shows `*Outline NAME*` in another
//! window, read when first asked for, and its keys show an entry's page in the PDF's window.
//!
//! Must not depend on: the viewer or a thread; what the helper read comes through the lists.
//!
//! - The outline buffer is made once for each revision of the PDF: `o` shows it as it is, or
//!   builds it again after a revert, where pdf-tools would show the old one.
//! - The PDF's window is the one `o` was typed in while it still shows the PDF, else any that
//!   does, else one the PDF is shown in beside the outline's.
//! - A page goes through the PDF's view as `M-g g` goes, so its window's history keeps it; a
//!   window just made to show the PDF opens at that page.
//! - A built outline is folded as pdf-tools' opens (step 5d-2): only its top level if it is
//!   longer than one and a half frames; and `.` shows the entry it goes to.
//! - The outline is kept from the agent channel while the PDF's buffer is (step 6c).

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{OutlineAct, PdfChange};
use oso_core::selection::SelectionSet;
use oso_core::window::WindowId;

use super::super::super::super::App;
use super::super::super::pages::Place;
use super::lists::OutlineBuffer;

mod lines;

/// What pdf-tools' outline says when it opens.
const TRY: &str = "Try SPC, o, . or M-RET";

impl App {
    /// What a key of the outline asked, from `window`, which shows `buffer`: a PDF's for `o`,
    /// the outline's for the rest.
    pub(super) fn outline_act(&mut self, window: WindowId, buffer: BufferId, act: OutlineAct) {
        if let OutlineAct::Show { select } = act {
            return self.show_outline((window, buffer), select);
        }
        let Some(outline) = (self.images.kept.lists.buffers.iter())
            .find(|outline| outline.buffer == buffer)
            .cloned()
        else {
            return self.editor.message("Not in a PDF's outline");
        };
        if self.editor.buffer(outline.pdf).is_none() {
            return self.editor.message("PDF buffer was killed");
        }
        match act {
            OutlineAct::Show { .. } => {}
            OutlineAct::SelectPdf => {
                if let Some(pdf_window) = self.pdf_window(&outline, true) {
                    self.editor.select_window(pdf_window);
                }
            }
            OutlineAct::Follow | OutlineAct::FollowAndQuit | OutlineAct::Display => {
                let line = self.point_row(window);
                let Some(page) = outline.lines.get(line).and_then(|line| line.page) else {
                    return self.editor.message("Nothing to follow here");
                };
                if act == OutlineAct::FollowAndQuit {
                    // Deletes the window `o` split off, and selects the PDF's again (ADR 0245).
                    self.editor.quit_window();
                }
                let Some(pdf_window) = self.pdf_window(&outline, true) else {
                    return;
                };
                self.show_pdf_page(pdf_window, outline.pdf, page);
                if act != OutlineAct::Display {
                    self.editor.select_window(pdf_window);
                }
            }
            OutlineAct::ToCurrentPage => {
                let Some(pdf_window) = self.pdf_window(&outline, true) else {
                    return;
                };
                let page = (self.images.pdfs.iter())
                    .find(|view| view.window == pdf_window && view.buffer == outline.pdf)
                    .map_or(0, |view| view.page);
                let line = lines::line_of_page(&outline.lines, page);
                let depth = outline.lines.get(line).map_or(0, |line| line.depth);
                crate::commands::open_outline_to(&mut self.editor, buffer, line);
                self.move_to_entry(window, line, depth);
            }
            OutlineAct::QuitAndKill => {
                // As `C-u q` (ADR 0245): the window goes or shows what it did before, then the
                // outline the key was typed in is killed, whatever the window shows now.
                self.editor.quit_window();
                self.editor.kill_buffer(buffer);
                if let Some(pdf_window) = self.pdf_window(&outline, false) {
                    self.editor.select_window(pdf_window);
                }
            }
        }
        self.request_redraw();
    }

    /// `o` in `window`'s view of the PDF `pdf`: its outline, shown as it is, or built from what
    /// the helper read, which is asked for first if it has not been.
    fn show_outline(&mut self, (window, pdf): (WindowId, BufferId), select: bool) {
        let Some(revision) = self
            .editor
            .buffer(pdf)
            .map(oso_core::buffer::Buffer::revision)
        else {
            return;
        };
        let lists = &mut self.images.kept.lists;
        if let Some(outline) = (lists.buffers.iter_mut())
            .find(|outline| outline.pdf == pdf && outline.revision == revision)
        {
            outline.window = window;
            let buffer = outline.buffer;
            return self.display_list(buffer, select);
        }
        match lists.outline(pdf, revision) {
            Some(Ok(entries)) => self.build_outline((window, pdf, revision), &entries, select),
            _ => {
                lists.want_outline((pdf, revision), (window, select));
                self.editor.message("Reading the PDF's outline…");
            }
        }
        self.request_redraw();
    }

    /// Shows the outlines `o` asked for that the helper read since, or says it could not.
    pub(super) fn show_read_outlines(&mut self) {
        for (pdf, revision, read, (window, select)) in self.images.kept.lists.take_shown() {
            let current = self
                .editor
                .buffer(pdf)
                .map(oso_core::buffer::Buffer::revision);
            if current != Some(revision) {
                continue;
            }
            match read {
                Ok(entries) => self.build_outline((window, pdf, revision), &entries, select),
                Err(()) => self.editor.message("The PDF's outline could not be read"),
            }
        }
    }

    /// Builds the outline buffer of `pdf` at `revision` from `entries`, in the buffer it had,
    /// and shows it; or says the PDF has none.
    fn build_outline(
        &mut self,
        (window, pdf, revision): (WindowId, BufferId, u64),
        entries: &[oso_view::message::OutlineEntry],
        select: bool,
    ) {
        if entries.is_empty() {
            return self.editor.message("PDF has no outline");
        }
        let (text, lines) = lines::lay_out(entries);
        let lists = &mut self.images.kept.lists;
        let kept = lists.buffers.iter().position(|outline| outline.pdf == pdf);
        let at = kept.unwrap_or_else(|| {
            let name = self.editor.buffer(pdf).map_or("", |buffer| buffer.name());
            let buffer =
                (self.editor).add_internal_buffer(format!("*Outline {name}*"), Mode::PdfOutline);
            self.editor.set_wraps(buffer, false);
            lists.buffers.push(OutlineBuffer {
                buffer,
                pdf,
                window,
                revision,
                lines: Vec::new(),
            });
            lists.buffers.len() - 1
        });
        let outline = &mut lists.buffers[at];
        outline.window = window;
        outline.revision = revision;
        outline.lines = lines;
        let buffer = outline.buffer;
        super::lists::follow_pdf_for_agents(&mut self.editor, pdf, buffer);
        self.editor.set_internal_text(buffer, &text);
        crate::commands::fold_long_outline(&mut self.editor, buffer);
        self.display_list(buffer, select);
        if kept.is_none() {
            self.editor.message(TRY);
        }
        self.request_redraw();
    }

    /// Shows the list `buffer`, an outline or an occur list, in the window that shows it, else in
    /// another one, split off if there is none, as Emacs's `display-buffer`; selected if
    /// `select`.
    pub(super) fn display_list(&mut self, buffer: BufferId, select: bool) {
        let shown = (self.editor.windows())
            .find(|window| window.buffer() == buffer)
            .map(oso_core::window::Window::id);
        let window = match shown {
            Some(window) => window,
            None => match self.editor.other_or_split_below(|_, _| true, false) {
                Ok(window) => {
                    self.editor.show_in(window, buffer);
                    window
                }
                Err(too_small) => return self.editor.message(too_small.to_string()),
            },
        };
        if select {
            self.editor.select_window(window);
        }
    }

    /// The window that shows `outline`'s PDF: the one it last went to, else any, else, if
    /// `make`, one beside the outline's it is shown in now.
    fn pdf_window(&mut self, outline: &OutlineBuffer, make: bool) -> Option<WindowId> {
        let window = self.pdf_window_for((outline.pdf, outline.window), make)?;
        let kept =
            (self.images.kept.lists.buffers.iter_mut()).find(|kept| kept.buffer == outline.buffer);
        if let Some(kept) = kept {
            kept.window = window;
        }
        Some(window)
    }

    /// The window that shows `pdf`, for a list of it: `last`, the one the list last went to, if
    /// it still does, else any, else, if `make`, one beside the selected one it is shown in now.
    pub(super) fn pdf_window_for(
        &mut self,
        (pdf, last): (BufferId, WindowId),
        make: bool,
    ) -> Option<WindowId> {
        let shows = |id: WindowId| {
            (self.editor.windows()).any(|window| window.id() == id && window.buffer() == pdf)
        };
        let found = if shows(last) {
            Some(last)
        } else {
            (self.editor.windows())
                .find(|window| window.buffer() == pdf)
                .map(oso_core::window::Window::id)
        };
        let window = match found {
            Some(window) => window,
            None if make => match self.editor.other_or_split_below(|_, _| true, false) {
                Ok(window) => {
                    self.editor.show_in(window, pdf);
                    window
                }
                Err(too_small) => {
                    self.editor.message(too_small.to_string());
                    return None;
                }
            },
            None => return None,
        };
        Some(window)
    }

    /// Shows `page`, from 0, in `window`'s view of `pdf`: at once, or as the view opens.
    pub(super) fn show_pdf_page(&mut self, window: WindowId, pdf: BufferId, page: u32) {
        let Some(revision) = self
            .editor
            .buffer(pdf)
            .map(oso_core::buffer::Buffer::revision)
        else {
            return;
        };
        let at = self.images.pdf_at(window, pdf, revision);
        let view = &mut self.images.pdfs[at];
        if view.pages.is_none() {
            let place = Place {
                page,
                fit: view.fit,
                turns: view.turns,
            };
            return view.take_place(Some(place));
        }
        self.change_pdf(window, pdf, PdfChange::Goto(i64::from(page) + 1));
    }

    /// The row of the primary cursor of `window`, the selected one.
    pub(super) fn point_row(&self, window: WindowId) -> usize {
        let (shown, buffer) = self.editor.current();
        if shown.id() != window {
            return 0;
        }
        (buffer.text())
            .offset_to_point(shown.selections.primary().cursor)
            .row
    }

    /// Moves the selected window, `window`, to the entry on `line`, after its indent of `depth`.
    fn move_to_entry(&mut self, window: WindowId, line: usize, depth: u8) {
        let (shown, buffer) = self.editor.current_mut();
        if shown.id() != window {
            return;
        }
        let rows = buffer.text().line_count();
        let start = buffer.text().line_start(line.min(rows.saturating_sub(1)));
        let offset = start + lines::INDENT * usize::from(depth);
        shown.selections = SelectionSet::new(offset.min(buffer.text().len()));
        self.editor.follow_cursor();
    }
}
