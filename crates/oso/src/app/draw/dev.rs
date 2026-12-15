//! What drawing tells the dev tooling, in dev builds: what a session's composer shows and what a
//! frame's first footer says, for the dev socket (ADR 0308, ADR 0170), and where a frame spent
//! its time (ADR 0023).
//!
//! Must not depend on: sockets or threads; the dev socket and the timings call these.

use std::time::Instant;

use oso_core::editor::Editor;

use super::tiled;
use crate::app::sessions::NativeSessions;

/// What the selected window's session's composer shows, for the dev socket (ADR 0308).
pub(in crate::app) fn composer_said(
    editor: &Editor,
    natives: &NativeSessions,
) -> serde_json::Value {
    tiled::composer::dev_state(editor, natives)
}

/// What a frame's first footer says, for the dev socket (ADR 0170).
pub(in crate::app) fn footer_said(editor: &Editor, natives: &NativeSessions) -> Option<String> {
    tiled::footer::said(editor, natives)
}

/// Where a frame that started at `started` and was handed to the renderer at `rendering` spent
/// its time, and what the renderer did for it, as `times` says (dev builds only).
pub(super) fn frame_spans(
    (started, rendering): (Instant, Instant),
    times: oso_render::FrameTimes,
) -> crate::dev::FrameSpans {
    crate::dev::FrameSpans {
        started,
        rendering,
        prepared: times.prepared,
        acquired: times.acquired,
        presented: times.presented,
        work: crate::dev::FrameWork {
            scene: times.scene,
            rows_shaped: times.rows_shaped,
            rows_reused: times.rows_reused,
            rows_restored: times.rows_restored,
            glyphs: times.glyphs_rasterized,
            bytes: times.bytes_uploaded,
        },
    }
}
