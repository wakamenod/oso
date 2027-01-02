//! `tokyo-night`: the Tokyo Night palette, by Folke Lemaitre, after the theme by Enkia, under the
//! Apache-2.0 licence (ADR 0376, `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.
//!
//! The palette's comment, `#565f89`, is 2.8:1 on the background, so comments are drawn lighter
//! here, in its hue.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const BG: Color = rgb(0x1a1b26);
const FG: Color = rgb(0xc0caf5);
const BG_VISUAL: Color = rgb(0x283457);
const BLUE: Color = rgb(0x7aa2f7);
const BLUE1: Color = rgb(0x2ac3de);
const CYAN: Color = rgb(0x7dcfff);
const GREEN: Color = rgb(0x9ece6a);
const MAGENTA: Color = rgb(0xbb9af7);
const ORANGE: Color = rgb(0xff9e64);
const PURPLE: Color = rgb(0x9d7cd8);
const RED: Color = rgb(0xf7768e);
const YELLOW: Color = rgb(0xe0af68);
const BG_DARK: Color = rgb(0x16161e);
const FG_DARK: Color = rgb(0xa9b1d6);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0x333545, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6, 0x7b82a3,
    0xf8778f, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xb08fed, 0x7dcfff, 0xc0caf5,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0xe0af68, 0x7aa2f7, 0xbb9af7, 0x9ece6a, 0xf7768e, 0x7dcfff, 0xff9e64,
];

/// An annotation's colours by age.
const AGE: [u32; AGES] = [
    0xff4b48, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f, 0x56ff3f,
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x3f99ff, 0x5e87ff, 0x7c80ff,
    0xff3fff,
];

pub(in crate::theme) fn tokyo_night(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => BG,
        BgFloat => BG_DARK,
        BgPrompt => rgb(0x33394f),
        BgKey => rgb(0x2d3650),
        BgMode => rgb(0x293659),
        Accent | SynFunction | FgHunkHeader | FgIconWeb => BLUE,
        Error => rgb(0xfb7a92),
        ErrorMark => RED,
        BgRegion => BG_VISUAL,
        BgEscape => rgb(0x483532),
        BgMatch => rgb(0x4c4036),
        BgCurrent => rgb(0x355770),
        BgSelected => rgb(0x2b3654),
        FgMain | FgLineNumberCurrent | FgFileHeader => FG,
        FgPrompt | Slate | FgIconOther => FG_DARK,
        FgFaint | FgLineNumber | FgMark => rgb(0x8f95b1),
        FgQuestion => rgb(0x93b1f7),
        Escape => rgb(0xffc8a9),
        Warning | Gold | SynEmphasis | FgReplyEmphasis | FgStopped | FgIconAgent => YELLOW,
        FieldOutline => rgb(0x5873ae),
        Teal | SynMacro | SynLink | FgIconSearch => CYAN,
        FgInfo => rgb(0x9cbafa),
        FgReview => rgb(0xb08fed),
        FgIdle => rgb(0xd8a797),
        HeaderOrange => rgb(0xe5a486),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x000000, 0.6),
        FgWhitespace => rgb(0xa1a4b3),
        BgTrailing => rgb(0x462d3b),
        BgCurrentLine => rgb(0x21263a),
        BgOrgBlock => rgb(0x1f202c),
        BgShown => rgb(0x342e4a),
        BgFlash => rgb(0x483d64),
        BgProvisional => rgb(0x2e3f51),
        BgAsk => rgb(0x2c282c),
        FgWrapMark => rgb(0x7cb0da),
        FgMode => rgb(0xdfe4fa),
        FgModeInactive => rgb(0x838aa9),
        BgModeInactive => rgb(0x21232f),
        Divider => rgb(0x62667d),
        SynComment => rgb(0x7b82a3),
        SynString | FgAdded | FgInlineCode | FgIconWrite => GREEN,
        SynKeyword => PURPLE,
        SynType => BLUE1,
        SynConstant | FgIconTask => ORANGE,
        SynHeading => rgb(0xb291ef),
        FgJump | FgJumpNext => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        BgJumpNext => rgb(0x4fe0d0),
        BgAdded => rgb(0x252e27),
        BgRefineAdded => rgb(0x47583d),
        FgRemoved => rgb(0xfa7991),
        BgRemoved => rgb(0x3d2533),
        BgRefineRemoved => rgb(0x6c3d4c),
        BgHeader | BgTell => rgb(0x252a3d),
        FgCommentPerson => rgb(0x79a1f6),
        FgCommentAgent => rgb(0xbd9cf9),
        BgCard => rgb(0x272538),
        BgFiller => rgb(0x222430),
        FgFiller => rgb(0x424556),
        BgChanged => rgb(0x3c3431),
        BgAddedCurrent => rgb(0x2f3c2b),
        BgRemovedCurrent => rgb(0x512e3d),
        BgChangedCurrent => rgb(0x503215),
        FgStoppedBreak => rgb(0xc54964),
        BgSaid => rgb(0x35363e),
        FgTool => MAGENTA,
        FgRunning => rgb(0xaedf7a),
        FgShell => rgb(0xc4a4ff),
        FgBriefMark => rgb(0xad8ce9),
        FgIconRead => rgb(0x6e95e9),
        FgIconShell => rgb(0x9e7dd9),
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(n) => age(&AGE, n),
        AgeBg(_) => BG,
    }
}
