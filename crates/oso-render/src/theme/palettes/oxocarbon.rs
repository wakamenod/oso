//! `oxocarbon`: the oxocarbon palette, by Riccardo Mazzarini, under the MIT licence (ADR 0376,
//! `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.
//!
//! The palette's comment, `#525252`, is 2.3:1 on the background, so comments are drawn lighter
//! here, in its hue.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const BASE00: Color = rgb(0x161616);
const BASE02: Color = rgb(0x393939);
const BASE04: Color = rgb(0xd0d0d0);
const BASE07: Color = rgb(0x08bdba);
const BASE08: Color = rgb(0x3ddbd9);
const BASE09: Color = rgb(0x78a9ff);
const BASE10: Color = rgb(0xee5396);
const BASE12: Color = rgb(0xff7eb6);
const BASE13: Color = rgb(0x42be65);
const BASE14: Color = rgb(0xbe95ff);
const BASE15: Color = rgb(0x82cfff);
const BASE01: Color = rgb(0x262626);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0x323232, 0xee5396, 0x42be65, 0xff7eb6, 0x78a9ff, 0xbe95ff, 0x3ddbd9, 0xd0d0d0, 0x7f7f7f,
    0xf87db2, 0x61c27d, 0xf590bc, 0x8bb2f5, 0xc2a2f5, 0x5dd9d7, 0xd0d0d0,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0xff7eb6, 0x78a9ff, 0xff7eb6, 0x42be65, 0xee5396, 0x3ddbd9, 0xff7eb6,
];

/// An annotation's colours by age.
const AGE: [u32; AGES] = [
    0xff3f3f, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f, 0x56ff3f,
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x3f99ff, 0x557fff, 0x7577ff,
    0xff3fff,
];

pub(in crate::theme) fn oxocarbon(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => BASE00,
        BgFloat => BASE01,
        BgPrompt => rgb(0x323740),
        BgKey => rgb(0x2a3345),
        BgMode => rgb(0x2c3c58),
        Accent | SynKeyword | SynType | SynHeading | FgHunkHeader | FgCommentPerson => BASE09,
        Error => rgb(0xff79ae),
        ErrorMark => rgb(0xeb5093),
        BgRegion => BASE02,
        BgEscape => rgb(0x452b36),
        BgMatch => rgb(0x5e2440),
        BgCurrent => rgb(0x165c5b),
        BgSelected => rgb(0x2f3c53),
        FgMain | FgLineNumberCurrent | FgFileHeader | FgIconOther => BASE04,
        FgPrompt | Slate => rgb(0xcfcfcf),
        FgFaint | FgMark => rgb(0x8d8d8d),
        FgQuestion => rgb(0x97b7ef),
        Escape => rgb(0xffafce),
        Warning => rgb(0xda9bb3),
        FieldOutline => rgb(0x5676ad),
        Gold | SynEmphasis | FgReplyEmphasis | FgCommentAgent | FgShell | FgIconTask => BASE12,
        Teal | SynFunction | SynLink | FgIconSearch => BASE08,
        FgInfo => rgb(0x8cb6ff),
        FgReview | SynString | FgInlineCode | FgIconShell => BASE14,
        FgIdle => rgb(0xefa8c7),
        HeaderOrange => rgb(0xf197be),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x000000, 0.6),
        FgWhitespace => rgb(0xa2a2a2),
        BgTrailing => rgb(0x412230),
        BgCurrentLine => rgb(0x20201f),
        BgOrgBlock => rgb(0x1b1b1b),
        BgShown => rgb(0x382f45),
        BgFlash => rgb(0x514268),
        BgProvisional => rgb(0x1e3d3d),
        BgAsk => rgb(0x2b1f24),
        BgTell => rgb(0x272c37),
        FgLineNumber => rgb(0x8c8c8c),
        FgWrapMark => rgb(0x6bb3b2),
        FgMode => rgb(0xe1e1e1),
        FgModeInactive => rgb(0x858586),
        BgModeInactive => rgb(0x1e1e1e),
        Divider => rgb(0x636363),
        SynComment => rgb(0x7f7f7f),
        SynConstant => BASE15,
        SynMacro => BASE07,
        FgJump | FgJumpNext => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        BgJumpNext => rgb(0x4fe0d0),
        FgAdded | FgRunning | FgIconWrite => BASE13,
        BgAdded => rgb(0x142c1b),
        BgRefineAdded => rgb(0x254f31),
        FgRemoved => rgb(0xff67a6),
        BgRemoved => rgb(0x3f202d),
        BgRefineRemoved => rgb(0x662d45),
        BgHeader => rgb(0x212630),
        BgCard => rgb(0x27232d),
        BgFiller => rgb(0x1f1f1f),
        FgFiller => rgb(0x424141),
        BgChanged => rgb(0x392c31),
        BgAddedCurrent => rgb(0x1c3b25),
        BgRemovedCurrent => rgb(0x52273a),
        BgChangedCurrent => rgb(0x50283a),
        FgStopped => rgb(0xffc0d8),
        FgStoppedBreak => BASE10,
        BgSaid => rgb(0x2d2c2b),
        FgTool => rgb(0xed6ea6),
        FgBriefMark => rgb(0xae85ee),
        FgIconRead => rgb(0x6c9df3),
        FgIconAgent => rgb(0xf071a9),
        FgIconWeb => rgb(0x7aaafe),
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(n) => age(&AGE, n),
        AgeBg(_) => BASE00,
    }
}
