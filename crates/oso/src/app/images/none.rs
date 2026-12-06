//! Pictures where oso has no client of the view helper yet, Windows (ADR 0231): each tiled
//! window that shows an image-mode buffer says that pictures are not shown there, and agents
//! learn only its kind and mode.
//!
//! Must not depend on: the view helper or its client, which this system does not build.

use std::time::Instant;

use oso_core::editor::Editor;
use oso_core::frame::PixelGrid;

use super::super::App;
use super::super::draw::{ImageDrawn, ImageShows};

/// The line each image-mode window shows.
const NOT_HERE: &str = "Images are not yet shown on this system.";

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
            if buffer.is_image() && !buffer.is_secret() && !buffer.withheld_from_agents() {
                entry["kind"] = serde_json::json!("image");
                entry["mode"] = serde_json::json!(buffer.mode().name());
            }
        }
    }
}

impl App {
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
            if self
                .editor
                .buffer(buffer)
                .is_some_and(|buffer| buffer.is_image())
            {
                out.push(ImageDrawn {
                    window: *window,
                    shows: ImageShows::Line(NOT_HERE.into()),
                });
            }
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
