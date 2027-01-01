//! The faces of a header's pill: its own, its name's, and those of what else is on it; and its name, cut
//! where it is too wide. While what is typed goes to a device, the selected window's is orange (ADR
//! 0357, step 4).
//!
//! Must not depend on: the renderer's panes, or where the pill is; only a status is read.

use oso_core::editor::Status;
use oso_core::minibuffer::{cells_of, cut_middle};
use oso_render::Face;

use super::MIN_NAME_CELLS;

/// The word that no cut of a name takes.
const LENT: &str = "lent";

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

/// `name` in `held` cells: whole, or its start and its end, between which it is cut (ADR 0300). What it
/// says of a device that is `lent` to an agent or folded stays whole where that alone has room: what is before it
/// goes first, then the cut takes the device's own name, and then how it is folded goes, then what it is
/// lent for, and never that it is lent.
pub(super) fn cut_name<'a>(name: &'a str, lent: &str, held: usize) -> (&'a str, Option<&'a str>) {
    if cells_of(name) <= held {
        return (name, None);
    }
    // A name that was cut before may have the first of these words alone, or no blanks after them.
    let said = lent.trim_end();
    let first = said.split("  ").next().unwrap_or(said);
    if !said.is_empty()
        && let Some(at) = name.find(said).or_else(|| name.find(first))
    {
        let name = &name[at..];
        if cells_of(name) <= held {
            return (name, None);
        }
        if held > lent.len()
            && let Some(of) = name.strip_prefix(lent)
            && let Some((head, end)) = cut_middle(of, held - lent.len())
        {
            return (&name[..lent.len() + head.len()], Some(end));
        }
        let least = if said.starts_with(LENT) { LENT } else { first };
        let fits = |one: &&str| name.starts_with(one) && held >= one.len();
        if let Some(one) = [said, first, least].into_iter().find(fits) {
            return (&name[..one.len()], None);
        }
    }
    let cut = cut_middle(name, held.max(MIN_NAME_CELLS));
    cut.map_or((name, None), |(head, end)| (head, Some(end)))
}
