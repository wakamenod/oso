//! `rose-pine`: the Rosé Pine palette, by Rosé Pine, under the MIT licence (ADR 0376,
//! `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const BASE: Color = rgb(0x191724);
const TEXT: Color = rgb(0xe0def4);
const SURFACE: Color = rgb(0x1f1d2e);
const SUBTLE: Color = rgb(0x908caa);
const LOVE: Color = rgb(0xeb6f92);
const GOLD: Color = rgb(0xf6c177);
const ROSE: Color = rgb(0xebbcba);
const PINE: Color = rgb(0x31748f);
const FOAM: Color = rgb(0x9ccfd8);
const IRIS: Color = rgb(0xc4a7e7);
const LEAF: Color = rgb(0x95b1ac);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0x373543, 0xeb6f92, 0x31748f, 0xf6c177, 0x9ccfd8, 0xc4a7e7, 0xebbcba, 0x908caa, 0x908caa,
    0xe987a8, 0x78acc7, 0xf1c792, 0xabd2de, 0xcab3ea, 0xe9c3c7, 0xe0def4,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0xf6c177, 0x4184a0, 0xebbcba, 0x95b1ac, 0xeb6f92, 0x9ccfd8, 0xf6c177,
];

/// An annotation's colours by age.
const AGE: [u32; AGES] = [
    0xff4241, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f, 0x56ff3f,
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x3f99ff, 0x5a83ff, 0x797cff,
    0xff3fff,
];

pub(in crate::theme) fn rose_pine(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => BASE,
        BgFloat => SURFACE,
        BgPrompt => rgb(0x3e394c),
        BgKey | BgShown => rgb(0x3b344b),
        BgMode => rgb(0x413653),
        Accent | FgReview | SynMacro | FgIconShell => IRIS,
        Error => rgb(0xff96b0),
        ErrorMark | FgRemoved => LOVE,
        BgRegion => rgb(0x332d41),
        BgEscape => rgb(0x453935),
        BgMatch => rgb(0x504239),
        BgCurrent => rgb(0x506470),
        BgSelected => rgb(0x3c334e),
        FgMain | FgLineNumberCurrent | FgFileHeader => TEXT,
        FgPrompt => rgb(0xc8c5de),
        FgFaint | FgLineNumber | FgModeInactive | SynComment | FgMark | FgIconOther => SUBTLE,
        FgQuestion => rgb(0x87b5d0),
        Escape => rgb(0xffe7b4),
        Warning => rgb(0xe1ad63),
        FieldOutline => rgb(0x8875a3),
        Gold | SynString | SynConstant | SynEmphasis | FgReplyEmphasis | FgStopped
        | FgInlineCode => GOLD,
        Slate => rgb(0xa6a3bb),
        Teal | SynType | SynLink | FgAdded | FgIconSearch => FOAM,
        FgInfo => rgb(0xa6c3cf),
        FgIdle => rgb(0xc8a98e),
        HeaderOrange => rgb(0xd7b186),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x000000, 0.6),
        FgWhitespace => rgb(0xb6b2d1),
        BgTrailing => rgb(0x43293a),
        BgCurrentLine => rgb(0x242138),
        BgOrgBlock => rgb(0x1f1d2a),
        BgFlash => rgb(0x554968),
        BgProvisional => rgb(0x333c48),
        BgAsk => rgb(0x292227),
        BgTell => rgb(0x2d2f3c),
        FgWrapMark => rgb(0x90bbd5),
        FgMode => rgb(0xeae9f8),
        BgModeInactive => rgb(0x22202d),
        Divider => rgb(0x656373),
        SynKeyword => PINE,
        SynFunction | FgCommentAgent | FgShell => ROSE,
        SynHeading => rgb(0x66a9c6),
        FgJump | FgJumpNext => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        BgJumpNext => rgb(0x4fe0d0),
        BgAdded => rgb(0x10343e),
        BgRefineAdded => rgb(0x465661),
        BgRemoved => rgb(0x412839),
        BgRefineRemoved => rgb(0x67384d),
        FgHunkHeader => rgb(0x5799b5),
        BgHeader => rgb(0x2c2739),
        FgCommentPerson => rgb(0x5597b3),
        BgCard => rgb(0x2a2538),
        BgFiller => rgb(0x23212e),
        FgFiller => rgb(0x454352),
        BgChanged => rgb(0x382e2c),
        BgAddedCurrent => rgb(0x053158),
        BgRemovedCurrent => rgb(0x541a3c),
        BgChangedCurrent => rgb(0x4b270e),
        FgStoppedBreak => rgb(0xd75d81),
        BgSaid => rgb(0x3d3c44),
        FgTool => rgb(0xdaacaa),
        FgRunning | FgIconWrite => LEAF,
        FgBriefMark => rgb(0xd5b7f9),
        FgIconRead => rgb(0x5193af),
        FgIconAgent => rgb(0xebb76e),
        FgIconWeb => rgb(0x0e96c1),
        FgIconTask => rgb(0xf9c47a),
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(n) => age(&AGE, n),
        AgeBg(_) => BASE,
    }
}
