//! What the last frame drew over the windows' text in a float that takes no keys from the text under
//! it, so that what a request's rows were read of can leave out those under one (ADR 0182, "Reading").
//!
//! Must not depend on: key presses or requests; a frame notes what it draws, as it draws it.
//!
//! - A float that takes the keys, as a prompt's, a menu's or a buffer float, is not among them: the
//!   editor and the dispatcher say whether one is open.

use oso_core::editor::Editor;
use oso_core::frame::CellRect;

use super::key_list::KeyList;
use super::toast::ToastSpans;
use super::{echo, tiled, toast::leaving};
use crate::app::App;
use tiled::composer::{below::Below, pill::Pill};

/// A float over the windows' text, and the cells it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Over {
    /// The key list after a prefix (ADR 0117), over as much as it lists.
    KeyList,
    /// The mark of the rows below a transcript's view (ADR 0308).
    Below(CellRect),
    /// The pill a hidden draft leaves (ADR 0308).
    Pill(CellRect),
    /// A message's toast, or the keys tell (ADR 0301): it goes with the next key.
    Toast(CellRect),
    /// The search card, while a search is under way (ADR 0301).
    SearchCard(CellRect),
}

/// Puts what the frame draws over the windows' text in `over`, in place of the last frame's.
pub(super) fn note(
    editor: &Editor,
    (belows, pills): (&[Below], &[Pill]),
    (toast, fading, keys): (
        &Option<ToastSpans<'_>>,
        &leaving::Fading<'_>,
        &Option<KeyList<'_>>,
    ),
    over: &mut Vec<Over>,
) {
    over.clear();
    over.extend(keys.as_ref().map(|_| Over::KeyList));
    over.extend(belows.iter().map(|mark| Over::Below(mark.cells)));
    over.extend(pills.iter().map(|pill| Over::Pill(pill.cells)));
    over.extend(toast.as_ref().map(|toast| Over::Toast(toast.outer())));
    // One that fades is still over the text (ADR 0299).
    over.extend(leaving::cells(fading).map(Over::Toast));
    let card = editor.search_card().map(echo::card_cells);
    over.extend(card.map(Over::SearchCard));
}

impl App {
    /// What the last frame drew over the windows' text: what the person sees of it.
    pub(in crate::app) fn drawn_over(&self) -> &[Over] {
        self.view.as_ref().map_or(&[], |view| &view.cells.over)
    }
}
