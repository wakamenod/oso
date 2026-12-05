//! Org's heading levels' colours in the built-in themes (ADR 0228): levels 2 to 8, as level 1
//! is the main text's colour.
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.

use super::{Color, rgb};

/// The heading levels with a colour of their own (ADR 0228): 2 to 8.
pub(super) const ORG_LEVELS: usize = 7;

/// Level `n`'s colour from a theme's table of them, which starts at level 2; past the table,
/// its last.
pub(super) fn org_level(table: &[u32; ORG_LEVELS], n: u8) -> Color {
    rgb(table[usize::from(n.saturating_sub(2)).min(ORG_LEVELS - 1)])
}

/// `dark`'s heading levels 2 to 8: 2 to 6 modus-vivendi's `outline-2` to `outline-6`
/// (modus-themes 5.3.0, as Emacs ships it), as the author's Emacs draws them; 7 and 8 its
/// terminal colours 6 and 13.
pub(super) const DARK_ORG_LEVELS: [u32; ORG_LEVELS] = [
    0xd2b580, 0x82b0ec, 0xfeacd0, 0x88ca9f, 0xff9580, 0x4fd0e0, 0xebb4ff,
];

/// `light`'s: 2 to 6 modus-operandi's `outline-2` to `outline-6`, the theme the author's Emacs
/// switches to; 7 and 8 its terminal colours, made a little darker for the current line's band.
pub(super) const LIGHT_ORG_LEVELS: [u32; ORG_LEVELS] = [
    0x624416, 0x193668, 0x721045, 0x2a5045, 0x7f0000, 0x01595b, 0x811f95,
];

/// `dusk`'s: its terminal colours made lighter, and a bright yellow for level 8.
pub(super) const DUSK_ORG_LEVELS: [u32; ORG_LEVELS] = [
    0xffe490, 0xdce6ff, 0xfbdcff, 0xacf9a4, 0xffdfdc, 0xa2f4f9, 0xfff0b0,
];
