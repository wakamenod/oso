//! `moonfly`: the moonfly palette, by vim-moonfly-colors authors, under the MIT licence (ADR 0376,
//! `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const BLACK: Color = rgb(0x080808);
const WHITE: Color = rgb(0xc6c6c6);
const GREY7: Color = rgb(0x121212);
const GREY0: Color = rgb(0x323437);
const GREY58: Color = rgb(0x949494);
const CRIMSON: Color = rgb(0xff5189);
const CRANBERRY: Color = rgb(0xe65e72);
const ORANGE: Color = rgb(0xde935f);
const YELLOW: Color = rgb(0xe3c78a);
const KHAKI: Color = rgb(0xc6c684);
const GREEN: Color = rgb(0x8cc85f);
const EMERALD: Color = rgb(0x36c692);
const TURQUOISE: Color = rgb(0x79dac8);
const SKY: Color = rgb(0x74b2ff);
const BLUE: Color = rgb(0x80a0ff);
const VIOLET: Color = rgb(0xcf87e8);
const GREY70: Color = rgb(0xb2b2b2);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0x323437, 0xff5d5d, 0x8cc85f, 0xe3c78a, 0x80a0ff, 0xcf87e8, 0x79dac8, 0xc6c6c6, 0x949494,
    0xff6090, 0x36c692, 0xc6c684, 0x74b2ff, 0xae81ff, 0x85dc85, 0xe4e4e4,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0xe3c78a, 0x80a0ff, 0xff5189, 0x8cc85f, 0xff5d5d, 0x79dac8, 0xde935f,
];

/// An annotation's colours by age.
const AGE: [u32; AGES] = [
    0xff3f3f, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f, 0x56ff3f,
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x3f99ff, 0x4e78ff, 0x7272ff,
    0xff3fff,
];

pub(in crate::theme) fn moonfly(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => BLACK,
        BgFloat | BgFiller => GREY7,
        BgPrompt => rgb(0x262a34),
        BgKey => rgb(0x202639),
        BgMode => rgb(0x26304f),
        Accent | FgHunkHeader | FgCommentPerson => BLUE,
        Error => rgb(0xff7874),
        ErrorMark => rgb(0xe24246),
        BgRegion => GREY0,
        BgEscape => rgb(0x332419),
        BgMatch => rgb(0x52421b),
        BgCurrent => rgb(0x315a53),
        BgSelected => rgb(0x273048),
        FgMain | FgLineNumberCurrent | FgFileHeader => WHITE,
        FgPrompt | Slate | FgIconOther => GREY70,
        FgFaint | FgLineNumber | FgModeInactive | SynComment | FgMark => GREY58,
        FgQuestion => rgb(0x9aaee8),
        Escape => rgb(0xffe0cc),
        Warning => rgb(0xebcf92),
        FieldOutline => rgb(0x566ba9),
        Gold | SynEmphasis | FgReplyEmphasis | FgStopped | FgIconAgent => YELLOW,
        Teal | SynLink | FgIconSearch => TURQUOISE,
        FgInfo => rgb(0x85a4ff),
        FgReview | SynKeyword | SynHeading | FgIconShell => VIOLET,
        FgIdle => rgb(0xcaa184),
        HeaderOrange => rgb(0xd19c78),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x000000, 0.6),
        FgWhitespace => rgb(0x98a6a8),
        BgTrailing => rgb(0x391919),
        BgCurrentLine => rgb(0x131313),
        BgOrgBlock => rgb(0x0e0e0e),
        BgShown => rgb(0x302135),
        BgFlash => rgb(0x4e3456),
        BgProvisional => rgb(0x1f322e),
        BgAsk => rgb(0x1c1914),
        BgTell => rgb(0x1a1e2b),
        FgWrapMark => rgb(0x84beb3),
        FgMode => rgb(0xd0d0d0),
        BgModeInactive => rgb(0x111111),
        Divider => rgb(0x5c5d5d),
        SynString | FgInlineCode => KHAKI,
        SynType => EMERALD,
        SynFunction => SKY,
        SynConstant | FgIconTask => ORANGE,
        SynMacro => CRANBERRY,
        FgJump | FgJumpNext => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        BgJumpNext => rgb(0x4fe0d0),
        FgAdded | FgRunning | FgIconWrite => GREEN,
        BgAdded => rgb(0x1d2816),
        BgRefineAdded => rgb(0x354926),
        FgRemoved => rgb(0xff7672),
        BgRemoved => rgb(0x371818),
        BgRefineRemoved => rgb(0x642727),
        BgHeader => rgb(0x151923),
        FgCommentAgent | FgTool | FgShell => CRIMSON,
        BgCard => rgb(0x1c151e),
        FgFiller => rgb(0x393939),
        BgChanged => rgb(0x2e291f),
        BgAddedCurrent => rgb(0x29381e),
        BgRemovedCurrent => rgb(0x4d2020),
        BgChangedCurrent => rgb(0x3e3727),
        FgStoppedBreak => rgb(0xed4d4f),
        BgSaid => rgb(0x1d1e24),
        FgBriefMark => rgb(0xe097f9),
        FgIconRead => rgb(0x8aa8ff),
        FgIconWeb => rgb(0x7b9af9),
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(n) => age(&AGE, n),
        AgeBg(_) => BLACK,
    }
}
