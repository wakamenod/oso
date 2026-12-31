//! What drawing tells the dev tooling, in dev builds: what a session's composer shows and what a
//! frame's first footer says, for the dev socket (ADR 0308, ADR 0170), and where a frame spent
//! its time (ADR 0023). And a frame built while oso shows no window (ADR 0381).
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

/// Whether a frame the surface did not take is built all the same and counts as shown: only in an
/// instance that shows no window (ADR 0381), and only as nothing of the window can be seen. A
/// surface to configure again, or one that failed, is retried as in any other instance.
#[cfg(target_os = "macos")]
pub(super) fn is_unseen<E>(
    shows_nothing: bool,
    acquired: Option<&Result<oso_render::Acquired, E>>,
) -> bool {
    use oso_render::{Acquired, Redraw};
    let skipped = matches!(acquired, Some(Ok(Acquired::NotNow(Redraw::WhenVisible))));
    shows_nothing && skipped
}

/// Builds a frame that [`is_unseen`], for what its panes leave in `cells`, and draws it nowhere.
/// `just release-safety` looks for the log's text, as no release build may count such a frame.
#[cfg(target_os = "macos")]
pub(super) fn build_unseen(
    shown: super::Shows<'_>,
    open_menu: Option<&crate::dispatch::OpenMenu<'_>>,
    statuses: &[(oso_core::window::WindowId, oso_core::editor::Status)],
    cells: &mut super::Cells,
) -> oso_render::Redraw {
    cells.with_origins(shown.0, |cells, _| {
        super::with_frame(shown, open_menu, statuses, cells, |_| ());
    });
    log::trace!("oso-dev-frame-not-shown: a frame was built with no window");
    oso_render::Redraw::NotNeeded
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use oso_render::Acquired::NotNow;
    use oso_render::Redraw::{Needed, NotNeeded, WhenVisible};

    use super::is_unseen;

    /// An instance not asked to show no window never counts a frame it did not present as shown, so
    /// no question, request, plan or row is taken as seen by one (ADR 0381).
    #[test]
    fn only_an_instance_with_no_window_counts_a_frame_nobody_saw() {
        let skipped = [NotNow(WhenVisible), NotNow(Needed), NotNow(NotNeeded)];
        for frame in skipped {
            let hidden = matches!(frame, NotNow(WhenVisible));
            let frame = Ok::<_, ()>(frame);
            assert!(!is_unseen(false, Some(&frame)), "{frame:?}");
            assert_eq!(is_unseen(true, Some(&frame)), hidden, "{frame:?}");
        }
        assert!(!is_unseen(true, Some(&Err(()))) && !is_unseen::<()>(true, None));
    }
}
