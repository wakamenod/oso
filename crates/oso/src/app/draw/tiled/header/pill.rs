//! The faces of a header's pill: its own, its name's, and those of what else is on it. While what is
//! typed goes to a device, the selected window's is orange (ADR 0357, step 4).
//!
//! Must not depend on: the renderer's panes, or where the pill is; only a status is read.

use oso_core::editor::Status;
use oso_render::Face;

/// The faces of a header's pill, its name and the rest. A window not selected has its name as quiet
/// as the rest (ADR 0326).
pub(super) fn faces(status: &Status) -> (Face, Face, Face) {
    if status.device_keys && status.selected {
        (Face::HeaderDevice, Face::HeaderDevice, Face::Text)
    } else if status.selected {
        (Face::Modeline, Face::HeaderName, Face::Text)
    } else {
        (Face::Float, Face::Prompt, Face::Prompt)
    }
}

/// The face of a pill's own marks and blanks, whose name is in `name_face`.
pub(super) fn regular(name_face: Face) -> Face {
    match name_face {
        Face::HeaderName => Face::Modeline,
        other => other,
    }
}

/// The face of the rest of a pill's name: quieter than the name, but on the orange, where that would
/// be too faint.
pub(super) fn quieter(on_pill: Face) -> Face {
    match on_pill {
        Face::HeaderDevice => on_pill,
        _ => Face::Prompt,
    }
}
