//! An annotation's colours by age in the built-in themes (ADR 0209): Emacs's `vc-annotate`
//! colours, and the one past them that no commit has.
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.

use super::{Color, rgb};

/// The ages an annotation tells apart (ADR 0209), and the one past them that no commit has.
pub(super) const AGES: usize = 19;

/// Colour `n` of a theme's table of ages, the last past them.
pub(super) fn age(table: &[u32; AGES], n: u8) -> Color {
    rgb(table[usize::from(n).min(AGES - 1)])
}

/// `dark`'s ages: Emacs's `vc-annotate` colours for a dark background, red the newest, hue by
/// hue to blue the oldest, the two bluest made paler to reach 4.5:1 (the author's choice,
/// 2026-12-01), and magenta for what no commit has.
pub(super) const DARK_AGES: [u32; AGES] = [
    0xff3f3f, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f,
    0x56ff3f, //
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x3f99ff, 0x4e78ff,
    0x7272ff, //
    0xff3fff,
];

/// `light`'s ages: Emacs's `vc-annotate` fills for a light background, the three yellowest made
/// darker to stand apart from the off-white background (the author's choice, 2026-12-01), and
/// magenta for what no commit has.
pub(super) const LIGHT_AGES: [u32; AGES] = [
    0xffcccc, 0xffd8cc, 0xffe4cc, 0xfff0cc, 0xf9f6c8, 0xf1fac8, 0xe8fdca, 0xdeffcc,
    0xd2ffcc, //
    0xccffd2, 0xccffde, 0xccffea, 0xccfff6, 0xccfcff, 0xccf0ff, 0xcce4ff, 0xccd8ff,
    0xccccff, //
    0xffccff,
];

/// `dusk`'s ages: `dark`'s, those that fall short of 4.5:1 on its grey made paler, hue kept.
pub(super) const DUSK_AGES: [u32; AGES] = [
    0xffa0a0, 0xffa386, 0xffa556, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f,
    0x56ff3f, //
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x42c7ff, 0x84beff, 0xa2b8ff,
    0xb4b4ff, //
    0xff93ff,
];
