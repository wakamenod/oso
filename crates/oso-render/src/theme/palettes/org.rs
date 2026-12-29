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

/// `dark`'s heading levels 2 to 8: 2 to 6 from its own gold, accent, function pink, added green and
/// error red (ADR 0228, as amended), each apart from an escape's orange; 7 and 8 its terminal
/// colours 6 and 13.
pub(super) const DARK_ORG_LEVELS: [u32; ORG_LEVELS] = [
    0xc2bd4d, 0x82adff, 0xffaebc, 0x5fd18c, 0xff929c, 0x4fd0e0, 0xebb4ff,
];

/// `light`'s: 2 to 6 from its own colours of the same names, darker; 7 and 8 its terminal colours,
/// made a little darker for the current line's band.
pub(super) const LIGHT_ORG_LEVELS: [u32; ORG_LEVELS] = [
    0x544921, 0x002898, 0x770b30, 0x0f551d, 0x721d1d, 0x01595b, 0x811f95,
];

/// `dusk`'s: its terminal colours made lighter, and a bright yellow for level 8.
pub(super) const DUSK_ORG_LEVELS: [u32; ORG_LEVELS] = [
    0xffe490, 0xdce6ff, 0xfbdcff, 0xacf9a4, 0xffdfdc, 0xa2f4f9, 0xfff0b0,
];
