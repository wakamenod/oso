//! What a frame takes in around it: before it is built, the loads, the terminals' snapshots and
//! the sessions, and what the windows of web pages and pictures show; after it, the page views
//! a float covered and what is drawn over the pages' views, and the first frame's time (ADR 0258: taken in after the drawable came).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use super::App;

impl App {
    /// Before a frame: gives it the windows web pages' views cover, and what shows there
    /// (ADR 0206, B3c), and the icons and the count of the list of pages, while its float is open.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn give_page_draws(&mut self) {
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let mut pages = std::mem::take(&mut view.cells.pages);
        let mut icons = std::mem::take(view.cells.float_icons());
        self.page_draws(&mut pages);
        self.page_list_icons(&mut icons);
        let (count, none) = self.page_list_count();
        let count = count.to_owned();
        if let Some(view) = self.view.as_mut() {
            view.cells.pages = pages;
            *view.cells.float_icons() = icons;
            view.cells.take_list_count(&count, none);
        }
    }

    /// After the first frame: how long it took, from the window and from the start.
    pub(super) fn note_first_frame(&mut self) {
        if let Some(started) = self.view.as_mut().and_then(|view| view.started.take()) {
            log::debug!("first frame {:?} after the window", started.elapsed());
        }
        if let Some(started) = self.started.take() {
            log::debug!("first frame {:?} after start", started.elapsed());
        }
    }

    /// Before a frame: gives it the windows that show image-mode buffers, and what they show
    /// (ADR 0231), asking for the pictures they need.
    pub(super) fn give_image_draws(&mut self) {
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let grid = view.render_state.pixel_grid();
        let mut images = std::mem::take(&mut view.cells.images);
        self.image_draws(grid, &mut images);
        if let Some(view) = self.view.as_mut() {
            view.cells.images = images;
        }
    }

    /// After a frame: what turns or lights up in it asks for the next one while it is in view: a
    /// server that starts (ADR 0354), and what runs in a transcript (ADR 0355).
    pub(super) fn what_turns_was_drawn(&mut self) {
        let (says, turns) = self.view.as_ref().map_or((false, false), |view| {
            let turns = super::tiled::signs::turns(&view.cells.windows);
            (view.cells.start.says, turns)
        });
        self.start_drawn(says);
        self.marks_drawn(turns);
    }

    /// After a frame: the page windows a float covered in it hide their pages' views, and each
    /// page's dim and chip are what the frame's statuses say (ADR 0313).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn take_covered_pages(&mut self) {
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let covered = std::mem::take(&mut view.cells.covered);
        self.pages_covered(&covered);
        if let Some(view) = self.view.as_mut() {
            view.cells.covered = covered;
        }
        self.dress_pages();
    }

    /// Before a frame is built: takes in what the loads, the terminals and the sessions have
    /// by now, and what the windows of pages and pictures show.
    pub(super) fn take_in_for_frame(&mut self) {
        self.poll_loads();
        // Rows that a wheel or a load brought into view (ADR 0384).
        self.editor.line_up_tables();
        // At most one snapshot per terminal per frame (ADR 0120, Q4); one more may wait.
        if self.take_terminal_snapshots() {
            self.request_redraw();
        }
        // Sessions' ages move on with a frame drawn anyway (ADR 0121, Q4).
        self.age_sessions();
        self.note_pane_focus();
        self.note_placeholder();
        self.note_references();
        self.editor.note_references_drawn();
        self.note_says();
        self.note_doing();
        // A load, a reload or a key may have given the line count another digit (ADR 0097).
        self.editor.fit_gutter();
        // What this frame shows of a request, from the state it is built of (ADR 0182).
        self.note_frame_of_requests();
        // Where a web page's view covers a window's text, and what shows there (ADR 0206).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.give_page_draws();
        // Which letter of a server that starts is lit (ADR 0354). No header says it until the
        // frame is drawn.
        let lit = self.light_start();
        if let Some(view) = self.view.as_mut() {
            view.cells.start = super::tiled::Start { lit, says: false };
        }
        // How far an update of oso's is (ADR 0212).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        {
            let shown = self.turn_update_mark();
            if let Some(view) = self.view.as_mut() {
                view.cells.update = shown;
            }
        }
        // What the windows that show pictures draw (ADR 0231), and a transcript's thumbnails.
        self.give_image_draws();
        self.give_thumb_draws();
    }
}
