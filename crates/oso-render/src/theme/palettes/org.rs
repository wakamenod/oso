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

/// `dark`'s heading levels 2 to 8: its terminal colours 3, 4, 5, 2, 1, 6 and 13, which are read
/// at 7:1 already, the yellow turned toward green and the red toward pink until they stand
/// apart from an escape's orange, as highlighted text does.
pub(super) const DARK_ORG_LEVELS: [u32; ORG_LEVELS] = [
    0xd2d877, 0x82a8ff, 0xd99af0, 0x8fd17a, 0xfe8d96, 0x4fd0e0, 0xebb4ff,
];

/// `light`'s: its terminal colours, made a little darker for the current line's band, and the
/// yellow and red turned from the orange as `dark`'s are.
pub(super) const LIGHT_ORG_LEVELS: [u32; ORG_LEVELS] = [
    0x535202, 0x1a46ad, 0x881d88, 0x1a5c1a, 0x981743, 0x01595b, 0x811f95,
];

/// `dusk`'s: its terminal colours made lighter, and a bright yellow for level 8.
pub(super) const DUSK_ORG_LEVELS: [u32; ORG_LEVELS] = [
    0xffe490, 0xdce6ff, 0xfbdcff, 0xacf9a4, 0xffdfdc, 0xa2f4f9, 0xfff0b0,
];
