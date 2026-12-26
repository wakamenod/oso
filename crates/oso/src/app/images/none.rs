//! Pictures where oso has no client of the view helper, a system other than Unix and Windows
//! (ADR 0231, ADR 0251): each tiled window that shows an image-mode or pdf-view-mode buffer says
//! that they are not shown there, as does the picture viewer's float (ADR 0325), and agents learn
//! only its kind and mode.
//!
//! Must not depend on: the view helper or its client, which this system does not build.

use std::time::Instant;

use oso_core::editor::Editor;
use oso_core::frame::PixelGrid;

use super::super::App;
use super::super::draw::{ImageDrawn, ImageShows};

/// The line each image-mode window shows.
const NOT_HERE: &str = "Images are not yet shown on this system.";

/// The line each pdf-view-mode window shows (ADR 0231, step 5), with its key (ADR 0249).
const PDF_NOT_HERE: &str =
    "PDFs are shown on macOS only. C-c C-o opens this one in the system's viewer.";

/// Why a request never reached the helper; no request is made here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(dead_code, reason = "no request is made here")]
pub enum NotAsked {
    NoHelper,
    Unreadable,
}

/// Nothing to keep: no picture is decoded here.
#[derive(Default)]
pub(in crate::app) struct Images {}

impl Images {
    /// No PDF's page shows here, so no place is read or kept.
    pub(in crate::app) fn new(_directory: Option<std::path::PathBuf>) -> Self {
        Self::default()
    }

    /// No PDF's place is kept here.
    pub(in crate::app) fn flush_places(&mut self) -> Option<std::sync::mpsc::Receiver<()>> {
        None
    }

    /// Adds `kind` and `mode` to each buffer of the agent channel's `state` that shows a
    /// picture, unless it may hold secrets or is withheld from agents.
    pub(in crate::app) fn add_to_state(&self, editor: &Editor, state: &mut serde_json::Value) {
        let Some(buffers) = state["buffers"].as_array_mut() else {
            return;
        };
        for entry in buffers {
            let Some(id) = entry["id"].as_u64() else {
                continue;
            };
            let Some((_, buffer)) = editor.buffers().find(|(each, _)| each.get() == id) else {
                continue;
            };
            if buffer.is_viewed() && !buffer.is_secret() && !buffer.withheld_from_agents() {
                let kind = if buffer.is_pdf() { "pdf" } else { "image" };
                entry["kind"] = serde_json::json!(kind);
                entry["mode"] = serde_json::json!(buffer.mode().name());
            }
        }
    }
}

impl Images {
    /// No thumbnail's size is read here (ADR 0231, step 8).
    pub(in crate::app) const fn thumb_size(
        &self,
        _path: &std::path::Path,
    ) -> Option<(u64, Option<(u32, u32)>)> {
        None
    }

    /// No size is read here, so none changes.
    pub(in crate::app) const fn thumbs_changed(&self) -> u64 {
        0
    }

    /// No thumbnail is decoded here.
    pub(in crate::app) const fn fit_thumb(&mut self, _serial: u64, _fit: (u32, u32)) {}

    /// No inline image's size is read here (ADR 0246, PR 8): none shows.
    pub(in crate::app) const fn inline_size(
        &self,
        _owner: u64,
        _path: &std::path::Path,
    ) -> super::super::inline_images::InlineSize {
        super::super::inline_images::InlineSize::Failed
    }

    /// No inline image is decoded here.
    pub(in crate::app) const fn inline_decoded(
        &self,
        _owner: u64,
        _path: &std::path::Path,
    ) -> bool {
        false
    }

    /// No inline image is kept here.
    pub(in crate::app) const fn forget_inline(&mut self, _owner: u64) {}

    /// No picture is decoded ahead here.
    pub(in crate::app) fn view_beside(&mut self, _paths: Vec<std::path::PathBuf>) {}
}

impl App {
    /// No thumbnail is shown here: the kept pictures' sizes are not read.
    pub(in crate::app) fn pictures_kept(
        &mut self,
        _key: crate::sessions::worker::SessionKey,
        _names: Vec<String>,
        _lost: Vec<String>,
    ) {
    }

    /// No inline image's size is read here.
    pub(in crate::app) fn want_inline(&mut self, _owner: u64, _paths: Vec<std::path::PathBuf>) {}

    /// No thumbnail has pixels here.
    pub(in crate::app) fn thumb_draws(
        &self,
        _shown: u64,
        out: &mut std::collections::HashMap<u64, super::super::draw::ThumbDrawn>,
    ) {
        out.clear();
    }

    /// No thumbnail's pixels are asked for here.
    pub(in crate::app) fn thumbs_seen(&mut self, _seen: &[u64]) {}

    /// Before a frame: each tiled window that shows an image-mode buffer, with its line.
    pub(in crate::app) fn image_draws(&mut self, _grid: PixelGrid, out: &mut Vec<ImageDrawn>) {
        out.clear();
        let behind = self.editor.preview_behind();
        for (window, _) in self.editor.frame().windows() {
            let Some(own) = self.editor.windows().find(|shown| shown.id() == *window) else {
                continue;
            };
            let buffer = match behind {
                Some((previewed, buffer)) if previewed == *window => buffer,
                _ => own.buffer(),
            };
            let Some(buffer) = self.editor.buffer(buffer) else {
                continue;
            };
            let line = if buffer.is_pdf() {
                PDF_NOT_HERE
            } else if buffer.is_image() {
                NOT_HERE
            } else {
                continue;
            };
            out.push(ImageDrawn {
                window: *window,
                shows: ImageShows::Line(line.into()),
                float: false,
            });
        }
        let (window, buffer) = self.editor.current();
        if self.editor.buffer_float_layout().is_some() && buffer.is_image() {
            out.push(ImageDrawn {
                window: window.id(),
                shows: ImageShows::Line(NOT_HERE.into()),
                float: true,
            });
        }
    }

    /// No viewer answers here.
    pub(in crate::app) fn viewed(&mut self) {}

    /// What image-mode's keys asked of a view changes nothing here, as no picture shows; `n`
    /// and `p` visit as anywhere.
    pub(in crate::app) fn sync_images(&mut self) {
        self.take_view_requests();
    }

    /// No request is made here.
    pub(in crate::app) fn not_viewed(&mut self, _slot: u64, _not_asked: NotAsked) {}

    /// No PDF's page shows here, so pdf-view-mode's keys change nothing.
    pub(in crate::app) fn change_pdf(
        &mut self,
        _window: oso_core::window::WindowId,
        _buffer: oso_core::buffer::BufferId,
        _change: oso_core::editor::PdfChange,
    ) {
    }

    /// No picture is fitted again here.
    pub(in crate::app) fn image_refit_deadline(&self) -> Option<Instant> {
        None
    }

    /// No picture is fitted again here.
    pub(in crate::app) fn image_refit_due(&mut self) {}

    /// No animation plays here.
    pub(in crate::app) fn image_frame_deadline(&self) -> Option<Instant> {
        None
    }

    /// No animation plays here.
    pub(in crate::app) fn image_frame_due(&mut self) {}
}
