//! PDFs in pdf-view-mode in the images host (ADR 0231, step 5b): each window's view of a PDF
//! buffer beside the pictures' views, its pages kept in the same cache by page, those before
//! and after drawn ahead into it, its requests sent through the same opener to the helper in
//! its PDF role, what pdf-view-mode's keys change, its window's modeline's `P3/12`, and what
//! agents learn of it; what the helper read of the PDF beside its pages, its outline and page
//! labels (`lists`), which `o` and `M-g l` use (`outline`, step 5d); and `C-s` and `C-r`'s
//! search through its pages' texts, whose matches its page shows marked (`search`, step 6b),
//! and `M-s o`'s list of the lines that match (`search`, step 6c).
//!
//! Must not depend on: a decoder, or anything that blocks the UI thread; what a view asks and
//! shows is `pages`'.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::editor::{Editor, PdfChange, Recolour};
use oso_core::window::WindowId;
use oso_view::client::{Answer, Ask};

use super::super::super::App;
use super::super::super::draw::ImageShows;
use super::super::cache::{Key, Pixels};
use super::super::pages::{List, PdfView};
use super::{Images, NotAsked, whole};

mod lists;
mod outline;
mod search;

pub(super) use lists::Lists;
pub(super) use search::Searches;

/// The line a PDF's view shows where no helper runs, with the key that opens it elsewhere
/// (ADR 0249).
pub(super) const PDF_NOT_HERE: &str =
    "PDFs are shown on macOS only. C-c C-o opens this one in the system's viewer.";

/// Why a PDF's request never reached the helper.
pub(super) fn pdf_not_asked_line(not_asked: NotAsked) -> &'static str {
    match not_asked {
        NotAsked::NoHelper => "PDFs are not shown: there is no view helper beside oso.",
        NotAsked::Unreadable => "The PDF's file could not be opened.",
    }
}

impl Images {
    /// Whether the request of `slot` is a PDF view's, or one it made ahead.
    pub(super) fn is_pdf_slot(&self, slot: u64) -> bool {
        self.pdfs
            .iter()
            .any(|view| view.slot == slot || view.ahead.slot == slot)
    }

    /// Stops the view, a picture's or a PDF's, whose request of `slot` could not be made, with
    /// `line` saying why.
    pub(super) fn stop(&mut self, slot: u64, line: &str) {
        if let Some(view) = self.view_mut(slot) {
            view.waiting = false;
            view.stopped = Some(line.into());
        } else if let Some(view) = self.pdfs.iter_mut().find(|view| view.slot == slot) {
            view.waiting = false;
            view.stopped = Some(line.into());
        } else if self.float.beside.owns(slot) {
            self.float.beside.stop(slot);
        } else {
            self.thumbs.stop(slot);
        }
    }

    /// Where `window`'s view of the PDF `buffer` is, made, or started again on the same page
    /// and fit if the buffer loaded since. A view takes two slots: its own and its drawing
    /// ahead's.
    fn pdf_at(&mut self, window: WindowId, buffer: BufferId, revision: u64) -> usize {
        let at = self
            .pdfs
            .iter()
            .position(|view| view.window == window && view.buffer == buffer);
        let slot = self.next_slot;
        match at {
            Some(at) if self.pdfs[at].revision == revision => at,
            Some(at) => {
                self.next_slot += 2;
                let view = PdfView::new(window, buffer, slot, revision);
                self.pdfs[at] = view.carrying(&self.pdfs[at]);
                at
            }
            None => {
                self.next_slot += 2;
                self.pdfs.push(PdfView::new(window, buffer, slot, revision));
                self.pdfs.len() - 1
            }
        }
    }

    /// Makes `change` to `window`'s view of the PDF `buffer`, where a line is `cell`, or says
    /// why not; nothing before a frame has shown it. A turn is made in every window that shows
    /// the buffer, as pdf-tools' rotation is the buffer's.
    fn change_pdf(
        &mut self,
        (window, buffer): (WindowId, BufferId),
        change: PdfChange,
        cell: (u32, u32),
    ) -> Result<(), String> {
        match change {
            PdfChange::Rotate(_) => {
                let mut views = self.pdfs.iter_mut().filter(|view| view.buffer == buffer);
                return views.try_for_each(|view| view.change(change.clone(), cell));
            }
            PdfChange::Recolour(recolour) => {
                self.kept.toggle_recolour(buffer, recolour);
                return Ok(());
            }
            PdfChange::ToRegister(name) => return self.register_pdf((window, buffer), name, false),
            PdfChange::JumpToRegister(name) => {
                return self.register_pdf((window, buffer), name, true);
            }
            _ => {}
        }
        let view = self
            .pdfs
            .iter_mut()
            .find(|view| view.window == window && view.buffer == buffer);
        view.map_or(Ok(()), |view| view.change(change, cell))
    }

    /// The view of `pair`, a window and a PDF buffer at its revision, of the file at `path`, in
    /// the frame being made, whose text area is `area`: what it shows, its page taken from the
    /// cache if the cache holds the one it would ask for, and else what to ask, with its slot. A
    /// new view takes its file's saved place first, once the places are read.
    pub(super) fn draw_pdf(
        &mut self,
        (window, buffer, revision): (WindowId, BufferId, u64),
        path: &Path,
        area: (u32, u32),
        now: Instant,
    ) -> (ImageShows, Option<(u64, Ask)>) {
        let at = self.pdf_at(window, buffer, revision);
        let texting = (self.pdfs.iter())
            .any(|view| view.buffer == buffer && matches!(view.listing, Some(List::Text(_))));
        let Self {
            pdfs, cache, kept, ..
        } = self;
        let view = &mut pdfs[at];
        view.seen = true;
        if view.unplaced()
            && let Ok(place) = kept.place_of(path)
        {
            view.take_place(place);
        }
        kept.lists.give(view);
        kept.searches.give(view, texting);
        let mut ask = view.next_ask(area, now);
        if let Some(Ask::Decode {
            max_width,
            max_height,
            frame,
        }) = ask
        {
            let key = Key {
                buffer,
                revision,
                asked: (max_width, max_height),
                frame,
            };
            if let Some((pixels, version)) = cache.get(key) {
                let answer = Answer::Pixels {
                    width: pixels.width,
                    height: pixels.height,
                    frame,
                    delay_ms: 0,
                    rgba: pixels.rgba,
                };
                view.answered(answer, version);
                ask = None;
            }
        }
        if let (Some((asked, page)), Some(_)) = (view.asked, &view.picture) {
            cache.drawn(Key {
                buffer,
                revision,
                asked,
                frame: page,
            });
        }
        let ask = ask.map(|ask| (view.slot, ask));
        // Once it asks nothing of its own, the pages before and after it.
        if ask.is_none() {
            let holds = |asked, frame| {
                cache.holds(Key {
                    buffer,
                    revision,
                    asked,
                    frame,
                })
            };
            let slot = view.ahead.slot;
            let ask = view.next_ahead(holds).map(|ask| (slot, ask));
            return (marked(view, &kept.searches, kept.recolour(buffer)), ask);
        }
        (marked(view, &kept.searches, kept.recolour(buffer)), ask)
    }

    /// Takes in the answer to the request of `slot`, a PDF view's or one it made ahead, its
    /// pixels kept in the cache.
    pub(super) fn pdf_answered(&mut self, slot: u64, answer: Answer) {
        if let Some(view) = self.pdfs.iter_mut().find(|view| view.ahead.slot == slot) {
            let (buffer, revision) = (view.buffer, view.revision);
            let key = |(asked, frame)| Key {
                buffer,
                revision,
                asked,
                frame,
            };
            if let Some((asked, (width, height), rgba)) = view.answered_ahead(answer) {
                let pixels = Pixels {
                    width,
                    height,
                    rgba,
                    delay_ms: 0,
                };
                self.cache.put(key(asked), pixels);
            }
            return;
        }
        let Some(view) = self.pdfs.iter_mut().find(|view| view.slot == slot) else {
            return;
        };
        // An outline or labels go to the host, whatever came: the page stays as it is.
        if let Some(list) = view.listing.take() {
            view.waiting = false;
            let read = (view.buffer, view.revision);
            if let List::Text(page) = list {
                return self.kept.searches.answered((read.0, read.1, page), answer);
            }
            return self.kept.lists.answered(read, list, answer);
        }
        let version = match (&answer, view.asked) {
            (
                Answer::Pixels {
                    width,
                    height,
                    frame,
                    rgba,
                    ..
                },
                Some((asked, _)),
            ) => {
                let key = Key {
                    buffer: view.buffer,
                    revision: view.revision,
                    asked,
                    frame: *frame,
                };
                let pixels = Pixels {
                    width: *width,
                    height: *height,
                    rgba: Arc::clone(rgba),
                    delay_ms: 0,
                };
                self.cache.put(key, pixels)
            }
            _ => self.cache.new_version(),
        };
        view.answered(answer, version);
    }

    /// Drops the PDF views whose window or buffer is gone, and lets go of the pages of those
    /// not shown.
    pub(super) fn forget_unseen_pdfs(&mut self, editor: &Editor) {
        self.pdfs.retain(|view| {
            editor.buffer(view.buffer).is_some()
                && editor.windows().any(|window| window.id() == view.window)
        });
        self.kept
            .forget_registers(|buffer| editor.buffer(buffer).is_some());
        let current = |buffer, revision| {
            (editor.buffer(buffer)).is_some_and(|buffer| buffer.revision() == revision)
        };
        let asking = |slot| {
            self.pdfs
                .iter()
                .any(|view| view.slot == slot && view.listing.is_some())
        };
        let alive = |buffer| editor.buffer(buffer).is_some();
        self.kept.lists.forget(current, alive, asking);
        self.kept.searches.forget(alive);
        for view in self.pdfs.iter_mut().filter(|view| !view.seen) {
            if view.picture.take().is_some() {
                view.asked = None;
            }
        }
    }

    /// When a PDF view asks again to fit its window's new size, the earliest.
    pub(super) fn pdf_refit_at(&self) -> Option<Instant> {
        self.pdfs.iter().filter_map(PdfView::refit_at).min()
    }

    /// The lighter `buffer`'s modeline shows after its mode for its recolour, as pdf-tools'
    /// minor modes' are: `Mid` or `Thm`, or nothing.
    fn recolour_lighter(&self, buffer: BufferId) -> &'static str {
        match self.kept.recolour(buffer) {
            Some(Recolour::Midnight) => "Mid",
            Some(Recolour::Themed) => "Thm",
            None => "",
        }
    }

    /// What `window`'s modeline notes for the PDF `buffer` it shows: `P3/12` once counted.
    fn page_note(&self, window: WindowId, buffer: BufferId) -> String {
        self.pdfs
            .iter()
            .find(|view| view.window == window && view.buffer == buffer)
            .map(PdfView::note)
            .unwrap_or_default()
    }

    /// Adds to the agent channel's `entry` for the PDF `buffer` what its views say: its page
    /// count, the page a window shows, from 1, how it fits, its size there as turned, how far
    /// it is scrolled and how far turned clockwise, in degrees, how many labels `M-g l` lists
    /// once they are read (step 5d), and while a search is open, how many matches the page
    /// shown has and which is current (step 6b).
    pub(super) fn add_pdf(&self, buffer: BufferId, entry: &mut serde_json::Value) {
        entry["kind"] = serde_json::json!("pdf");
        let Some(view) = self
            .pdfs
            .iter()
            .find(|view| view.buffer == buffer && view.pages.is_some())
        else {
            return;
        };
        let shown = view
            .shown_size()
            .map(|(width, height)| serde_json::json!({ "width": width, "height": height }));
        let (x, y) = view.scrolled();
        entry["pdf"] = serde_json::json!({
            "pages": view.pages,
            "page": view.page + 1,
            "fit": view.fit.name(),
            "cached": self.cache.count(buffer, view.revision),
            "shown": shown,
            "scroll": { "x": x, "y": y },
            "rotation": u32::from(view.turns) * 90,
            "labels": self.kept.lists.labels(buffer, view.revision).map(|labels| labels.len()),
            "search": self.kept.searches.counts(buffer, view.page),
            "recolour": self.kept.recolour(buffer).map(recolour_name),
        });
    }
}

/// What `view` shows, with the matches `searches` marks on its page, coloured again as
/// `recolour` says.
fn marked(view: &PdfView, searches: &Searches, recolour: Option<Recolour>) -> ImageShows {
    let mut shows = view.shows();
    if let ImageShows::Picture(_, _, marks, coloured) = &mut shows {
        *coloured = recolour;
        let shown = (view.window, view.buffer, view.revision);
        searches.mark(shown, view.picture_page(), marks);
    }
    shows
}

/// What agents read of `recolour`.
fn recolour_name(recolour: Recolour) -> &'static str {
    match recolour {
        Recolour::Midnight => "midnight",
        Recolour::Themed => "themed",
    }
}

impl App {
    /// Makes what pdf-view-mode's key asked of `window`'s view of the PDF `buffer`, a line the
    /// height of a cell as the last frame laid them out, or says why not, and draws a frame
    /// for it.
    pub(in crate::app) fn change_pdf(
        &mut self,
        window: WindowId,
        buffer: BufferId,
        change: PdfChange,
    ) {
        if let PdfChange::Outline(act) = change {
            return self.outline_act(window, buffer, act);
        }
        if let PdfChange::Search(asked) = change {
            return self.pdf_search(window, buffer, asked);
        }
        if let PdfChange::Occur(act) = change {
            return self.occur_act(window, buffer, act);
        }
        let cell = self.view.as_ref().map_or((0, 0), |view| {
            let grid = view.render_state.pixel_grid();
            let (origin, cell) = (grid.cell(0, 0), grid.cell(1, 1));
            (whole(cell[0] - origin[0]), whole(cell[1] - origin[1]))
        });
        let recoloured = matches!(change, PdfChange::Recolour(_));
        if let Err(why) = self.images.change_pdf((window, buffer), change, cell) {
            self.editor.message(why);
        }
        if recoloured {
            let lighter = self.images.recolour_lighter(buffer);
            self.editor.set_mode_note(buffer, lighter.into());
        }
        if let Some(path) = self.editor.buffer(buffer).and_then(|buffer| buffer.path()) {
            let path = path.to_path_buf();
            self.images.note_place((window, buffer), &path);
        }
        self.note_pdfs();
        self.request_redraw();
    }

    /// Goes on with the search under way; says in each window's modeline which page of its PDF
    /// shows, where that changed; shows the outlines read since `o` asked; and keeps `M-g l`'s
    /// list the selected PDF's labels.
    pub(super) fn note_pdfs(&mut self) {
        self.sync_pdf_search();
        self.sync_pdf_occur();
        let notes: Vec<(WindowId, String)> = self
            .editor
            .windows()
            .map(|window| {
                let id = window.id();
                (id, self.images.page_note(id, window.buffer()))
            })
            .filter(|(id, note)| self.editor.view_note(*id) != note)
            .collect();
        for (window, note) in notes {
            self.editor.set_view_note(window, note);
        }
        self.show_read_outlines();
        self.list_pdf_labels();
    }

    /// Keeps `M-g l`'s list the labels of the PDF the selected window shows, once read, and
    /// empty until then, so that its prompt never lists another PDF's. While another buffer is
    /// selected, such as the prompt's own, the list stays as it is.
    fn list_pdf_labels(&mut self) {
        let (_, buffer) = self.editor.current();
        if !buffer.is_pdf() {
            return;
        }
        let (id, revision) = (self.editor.window().buffer(), buffer.revision());
        let labels =
            (self.images.kept.lists.labels(id, revision)).map_or_else(|| Arc::from([]), Arc::clone);
        let listed = self.editor.listed_candidates(crate::commands::PDF_LABELS);
        let same = Arc::ptr_eq(&listed, &labels) || (listed.is_empty() && labels.is_empty());
        if !same {
            self.editor.set_listed(crate::commands::PDF_LABELS, labels);
        }
    }
}
