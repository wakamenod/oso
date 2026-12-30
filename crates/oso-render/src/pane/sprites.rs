//! Which characters and blanks of a text view are drawn as pictures.
//!
//! Must not depend on: the GPU, or how a row is shaped or drawn. Plain data.

use oso_core::frame::CellRect;

use super::Face;
use crate::sprite::Icon;

/// Which marks of a text view are drawn as images (ADR 0231), and what is
/// drawn over its blanks (ADR 0355) and around its places to fill in (ADR 0379). None, by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sprites<'a> {
    /// Whether a fold's placeholder `▼` is.
    pub placeholders: bool,
    /// The bytes of the buffer, at the view's revision, where a mark its producer placed
    /// starts, in order: each is drawn as an image if [`Sprite::of`](crate::Sprite::of) has one for its
    /// character. The same character anywhere else, as in a name, stays text, so a mark that
    /// is drawn is one the producer placed.
    pub marks: &'a [usize],
    /// Those of `marks` that turn, in order: each is drawn as the spinner at `step`, whatever its
    /// character's own image is.
    pub turning: &'a [usize],
    /// The step of the spinner that they show. Another step shapes no row again.
    pub step: u8,
    /// The bytes where an option's box its producer placed starts, or the arrow before the chosen
    /// one, in order, as in an agent's questions (ADR 0310, as amended; ADR 0353): each is drawn as an image if `Sprite::of_box` has one
    /// for its character.
    pub boxes: &'a [usize],
    /// The bytes of blanks an icon is drawn over, in order, each with its colour (ADR 0355): the
    /// text holds a space there and one after it, which the icon spills into, so copying gives
    /// blanks, and no character of a text ever draws as an icon here.
    pub icons: &'a [(usize, Icon, Face)],
    /// The frame's cells where the size of a change is drawn as a slim bar (ADR 0355), each with how
    /// long its added part and its removed part are, in eighths of a cell: the first filled, the
    /// second an outline, a gap of an eighth between them.
    pub changes: &'a [(CellRect, [u16; 2])],
    /// The frame's cells of a snippet's stops not yet reached (ADR 0379), each drawn with a thin
    /// outline over the text, in the foreground of [`Face::Field`]. One with no columns is a thin
    /// upright box where its text would start.
    pub stops: &'a [CellRect],
}
