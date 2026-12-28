//! The icon before a header's name (ADR 0355): what the window shows, as the lists of files and
//! buffers say it, as large as the name.
//!
//! Must not depend on: a status, or how a row is laid out.
//!
//! - With `[ui] marks = "text"` there is none.
//! - It is part of the name's cells, so a narrow row drops all else first, then cuts the name and
//!   keeps the icon.
//! - A web page's is before what says whether the page is secure, and goes before the site does
//!   ([`page`](super::page)).

use oso_core::editor::Editor;
use oso_core::frame::WindowRegions;
use oso_core::window::WindowId;
use oso_render::{Face, Icon, Span};

use super::name::Larger;
use super::update::AT_UPDATE;
use super::{AT_DONE, AT_ICON, AT_ICON_GAP, AT_MARK, AT_WAITING, HEADER_SPANS};
use crate::app::draw::icons;

/// The cells an icon takes before a name: itself, the cell it spills into, and one between.
pub(super) const CELLS: usize = 3;

/// What is after the icon's own cell.
const AFTER: &str = "  ";

/// An icon and its colour on a pill that is not the selected window's.
pub(in crate::app::draw::tiled) type Shown = (Icon, Face);

/// What a window's header is laid out in: its regions, how large its name is, and its icon.
pub(in crate::app::draw::tiled) struct Place {
    pub(super) regions: WindowRegions,
    pub(super) larger: Option<Larger>,
    pub(super) icon: Option<Shown>,
}

impl Place {
    /// That of the window `id` in `regions`, with an icon if marks are drawn `as_images`.
    pub(in crate::app::draw::tiled) fn of(
        editor: &Editor,
        (id, regions): &(WindowId, WindowRegions),
        as_images: bool,
    ) -> Self {
        Self {
            regions: super::over_text(editor, *id, regions),
            larger: Larger::of(editor, regions),
            icon: as_images.then(|| of(editor, *id)).flatten(),
        }
    }
}

/// The icon of what the window `id` draws, if it has one: as its name does, it follows what `C-x b`
/// previews there (ADR 0232).
fn of(editor: &Editor, id: WindowId) -> Option<Shown> {
    if let Some(name) = editor.excerpt_name(id) {
        return Some(icons::of_file(name));
    }
    let (_, buffer, _) = editor.drawn_window(id)?;
    Some(icons::of_buffer(buffer))
}

/// Puts `icon` in its places in `spans`, on the selected window's pill if `selected`; what is after
/// it is in `on_pill`.
pub(super) fn put(
    spans: &mut [Span<'_>; HEADER_SPANS],
    icon: Option<Shown>,
    (selected, on_pill): (bool, Face),
) {
    let Some((icon, face)) = icon else {
        return;
    };
    let text = icon.text();
    let face = match on_pill {
        Face::HeaderDevice => on_pill,
        _ => on_pill_of(face, selected),
    };
    spans[AT_ICON] = Span { text, face };
    spans[AT_ICON_GAP] = Span {
        text: AFTER,
        face: on_pill,
    };
}

/// The face of an icon that is in `face` in a list, on a pill.
fn on_pill_of(face: Face, selected: bool) -> Face {
    match face {
        // Stronger on the selected window's fill.
        Face::IconOrange if selected => Face::HeaderIconOrange,
        // The quiet words' of a list; a pill has its own.
        Face::CompletionAnnotation => Face::Prompt,
        other => other,
    }
}

/// The spans of a header's row that begin with a mark or an icon drawn as an image, each its row and
/// its index: the sessions' marks; the pill's mark if it is `locked`, whose `%` draws as a lock; the
/// icon if it `has_icon`; and an update's mark if one `turns`. A modified buffer's `●` stays text: as
/// a mark it is a session's done.
pub(super) fn marks((locked, has_icon): (bool, bool), turns: bool) -> &'static [(usize, usize)] {
    const ALL: &[(usize, usize)] = &[
        (0, AT_MARK),
        (0, AT_ICON),
        (0, AT_WAITING),
        (0, AT_DONE),
        (0, AT_UPDATE),
    ];
    const LOCKED: &[(usize, usize)] =
        &[(0, AT_MARK), (0, AT_WAITING), (0, AT_DONE), (0, AT_UPDATE)];
    let marks = match (locked, has_icon) {
        (true, true) => ALL,
        (true, false) => LOCKED,
        (false, true) => &ALL[1..],
        (false, false) => &ALL[2..],
    };
    &marks[..marks.len() - usize::from(!turns)]
}

#[cfg(test)]
mod tests;
