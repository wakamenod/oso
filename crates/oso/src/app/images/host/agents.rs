//! What agents learn of the pictures image-mode shows (ADR 0231, steps 4a to 4d): each image
//! buffer's kind and mode, what its file's header says, how a window shows it, its animation,
//! and how many of its pictures oso keeps decoded.
//!
//! Must not depend on: the viewer; it only reads the views, the animations and the cache.

use oso_core::buffer::BufferId;
use oso_view::message::Format;

use super::super::animation::Animation;
use super::super::view::{Info, View};
use super::Images;

/// A format's name as the modeline gives it, `png`.
fn format_name(format: Format) -> &'static str {
    match format {
        Format::Png => "png",
        Format::Jpeg => "jpeg",
        Format::Gif => "gif",
        Format::Webp => "webp",
        Format::Bmp => "bmp",
        Format::Svg => "svg",
        Format::Heic => "heic",
        Format::Tiff => "tiff",
        Format::Pdf => "pdf",
    }
}

impl Images {
    /// A view of `buffer` that read its picture's header.
    pub(super) fn info(&self, buffer: BufferId) -> Option<(Info, &View)> {
        let mut views = self.views.iter().filter(|view| view.buffer == buffer);
        let view = views.find(|view| view.info.is_some())?;
        Some((view.info?, view))
    }

    /// Adds to each buffer of the agent channel's `state` that shows a picture, unless it may
    /// hold secrets or is withheld from agents, `kind` and what its header says: its mode, its
    /// format, its size, its frames, and how a window shows it: its size there, its turn in
    /// degrees, its flip and its scroll; its animation's frame, from 1, whether it plays and its
    /// speed; and `cached`, how many of its pictures oso keeps decoded.
    pub(in crate::app) fn add_to_state(
        &self,
        editor: &oso_core::editor::Editor,
        state: &mut serde_json::Value,
    ) {
        let Some(buffers) = state["buffers"].as_array_mut() else {
            return;
        };
        for entry in buffers {
            let Some(id) = entry["id"].as_u64() else {
                continue;
            };
            let Some((id, buffer)) = editor.buffers().find(|(each, _)| each.get() == id) else {
                continue;
            };
            if !buffer.is_viewed() || buffer.is_secret() || buffer.withheld_from_agents() {
                continue;
            }
            if buffer.is_pdf() {
                entry["mode"] = serde_json::json!(buffer.mode().name());
                self.add_pdf(id, entry);
                continue;
            }
            entry["kind"] = serde_json::json!("image");
            entry["mode"] = serde_json::json!(buffer.mode().name());
            if let Some((info, view)) = self.info(id) {
                let shown = view.picture.as_ref().and(view.shown());
                let animation = self.animations.of(id);
                entry["image"] = serde_json::json!({
                    "format": format_name(info.format),
                    "width": info.width,
                    "height": info.height,
                    "frames": info.frames,
                    "orientation": info.orientation,
                    "frame": animation.map_or(1, |animation| animation.frame + 1),
                    "playing": animation.is_some_and(Animation::playing),
                    "speed": animation.map_or(1.0, |animation| animation.speed.factor()),
                    "cached": self.cache.count(id, view.revision),
                    "shown": shown.map(|shown| serde_json::json!({
                        "width": shown.width,
                        "height": shown.height,
                        "rotation": u32::from(shown.turns) * 90,
                        "flipped": shown.flipped,
                        "scroll": { "x": shown.scroll.0, "y": shown.scroll.1 },
                    })),
                });
            }
        }
    }
}
