//! `cyberdream`: the cyberdream palette, by Scott McKendry, under the MIT licence (ADR 0376,
//! `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const BG: Color = rgb(0x16181a);
const FG: Color = rgb(0xffffff);
const BG_ALT: Color = rgb(0x1e2124);
const BG_HIGHLIGHT: Color = rgb(0x3c4048);
const GREY: Color = rgb(0x7b8496);
const BLUE: Color = rgb(0x5ea1ff);
const GREEN: Color = rgb(0x5eff6c);
const CYAN: Color = rgb(0x5ef1ff);
const RED: Color = rgb(0xff6e5e);
const YELLOW: Color = rgb(0xf1ff5e);
const PINK: Color = rgb(0xff5ea0);
const ORANGE: Color = rgb(0xffbd5e);
const PURPLE: Color = rgb(0xbd5eff);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0x393b3c, 0xff6e5e, 0x5eff6c, 0xf1ff5e, 0x5ea1ff, 0xbd5eff, 0x5ef1ff, 0xc4c9d4, 0x7b8496,
    0xff8e81, 0x81ff8c, 0xf4ff81, 0x81b6ff, 0xd394ff, 0x81f4ff, 0xffffff,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0xf1ff5e, 0x5ea1ff, 0xff5ea0, 0x5eff6c, 0xff6e5e, 0x5ef1ff, 0xffbd5e,
];

/// An annotation's colours by age.
const AGE: [u32; AGES] = [
    0xff4543, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f, 0x56ff3f,
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x3f99ff, 0x5b84ff, 0x7a7dff,
    0xff3fff,
];

pub(in crate::theme) fn cyberdream(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => BG,
        BgFloat => BG_ALT,
        BgPrompt => rgb(0x333c48),
        BgKey => rgb(0x243348),
        BgMode => rgb(0x2a4364),
        Accent => rgb(0x68a7ff),
        Error => rgb(0xfe988a),
        ErrorMark | FgStoppedBreak => RED,
        BgRegion => BG_HIGHLIGHT,
        BgEscape => rgb(0x453928),
        BgMatch => rgb(0x4d5229),
        BgCurrent => rgb(0x266971),
        BgSelected => rgb(0x293c56),
        FgMain | FgLineNumberCurrent | FgMode | FgFileHeader => FG,
        FgPrompt => rgb(0xc5cad5),
        FgFaint | FgLineNumber => rgb(0xa5abb8),
        FgQuestion => rgb(0x96c2ff),
        Escape => rgb(0xffdeb3),
        Warning | Gold | SynEmphasis | FgReplyEmphasis | FgStopped | FgIconAgent => YELLOW,
        FieldOutline => rgb(0x4571af),
        Slate | FgIconOther => rgb(0xc4c9d4),
        Teal | SynMacro | SynLink | FgIconSearch => CYAN,
        FgInfo => rgb(0x81b6ff),
        FgReview => rgb(0xcb88ff),
        FgIdle => rgb(0xe4c293),
        HeaderOrange => rgb(0xedc181),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x000000, 0.6),
        FgWhitespace => rgb(0xb3bac9),
        BgTrailing => rgb(0x452928),
        BgCurrentLine => rgb(0x21252d),
        BgOrgBlock => rgb(0x1d1f21),
        BgShown => rgb(0x372648),
        BgFlash => rgb(0x50306a),
        BgProvisional => rgb(0x244348),
        BgAsk => rgb(0x2a2d20),
        BgTell => rgb(0x252e3a),
        FgWrapMark => rgb(0x6ac5d5),
        FgModeInactive => rgb(0x80899a),
        BgModeInactive => rgb(0x202224),
        Divider => rgb(0x6a6b6c),
        SynComment => GREY,
        SynString | FgAdded | FgInlineCode | FgIconWrite => GREEN,
        SynKeyword | SynHeading | FgIconTask => ORANGE,
        SynType | FgIconShell => PURPLE,
        SynFunction | FgHunkHeader | FgCommentPerson | FgIconRead => BLUE,
        SynConstant | FgCommentAgent | FgShell => PINK,
        FgMark => rgb(0xa4aab7),
        FgJump | FgJumpNext => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        BgJumpNext => rgb(0x4fe0d0),
        BgAdded => rgb(0x223f28),
        BgRefineAdded => rgb(0x2e6736),
        FgRemoved => rgb(0xff7a6a),
        BgRemoved => rgb(0x422625),
        BgRefineRemoved => rgb(0x6c3833),
        BgHeader => rgb(0x1e2733),
        BgCard => rgb(0x271f31),
        BgFiller => rgb(0x222425),
        FgFiller => rgb(0x454648),
        BgChanged => rgb(0x383a30),
        BgAddedCurrent => rgb(0x093513),
        BgRemovedCurrent => rgb(0x562e2b),
        BgChangedCurrent => rgb(0x373c0c),
        BgSaid => rgb(0x2e3236),
        FgTool => rgb(0xea74a0),
        FgRunning => rgb(0x85f889),
        FgBriefMark => rgb(0xb46fe9),
        FgIconWeb => rgb(0x5294f1),
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(n) => age(&AGE, n),
        AgeBg(_) => BG,
    }
}
