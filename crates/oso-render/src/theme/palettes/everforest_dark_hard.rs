//! `everforest-dark-hard`: the Everforest, dark hard palette, by sainnhe, under the MIT licence
//! (ADR 0376, `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.
//!
//! The palette's comment, `#859289`, is 4.2:1 on the background, so comments are drawn lighter
//! here, in its hue.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const BG0: Color = rgb(0x272e33);
const FG: Color = rgb(0xd3c6aa);
const BG1: Color = rgb(0x2e383c);
const BG_VISUAL: Color = rgb(0x4c3743);
const RED: Color = rgb(0xe67e80);
const ORANGE: Color = rgb(0xe69875);
const YELLOW: Color = rgb(0xdbbc7f);
const GREEN: Color = rgb(0xa7c080);
const AQUA: Color = rgb(0x83c092);
const BLUE: Color = rgb(0x7fbbb3);
const PURPLE: Color = rgb(0xd699b6);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0x414545, 0xe67e80, 0xa7c080, 0xdbbc7f, 0x7fbbb3, 0xd699b6, 0x83c092, 0x9da9a0, 0x8b978f,
    0xfd9293, 0xa5be7e, 0xdbbc7f, 0x80bcb4, 0xdc9fbc, 0x83c092, 0xd3c6aa,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0xdbbc7f, 0x7fbbb3, 0xd699b6, 0xa7c080, 0xe67e80, 0x83c092, 0xe69875,
];

/// An annotation's colours by age.
const AGE: [u32; AGES] = [
    0xff6961, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f, 0x56ff3f,
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x469cff, 0x6f95ff, 0x888fff,
    0xff40ff,
];

pub(in crate::theme) fn everforest_dark_hard(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => BG0,
        BgFloat => BG1,
        BgPrompt => rgb(0x454c46),
        BgKey => rgb(0x414b42),
        BgMode => rgb(0x3b4735),
        Accent => rgb(0xb5cf8e),
        Error => rgb(0xfc9697),
        ErrorMark => rgb(0xce686b),
        BgRegion => BG_VISUAL,
        BgEscape => rgb(0x4d4340),
        BgMatch => rgb(0x585240),
        BgCurrent => rgb(0x144b44),
        BgSelected => rgb(0x3b473a),
        FgMain | FgLineNumberCurrent | FgFileHeader => FG,
        FgPrompt => rgb(0xc0c7c1),
        FgFaint | FgMark => rgb(0x9ca69f),
        FgQuestion => rgb(0x9bc8b5),
        Escape => rgb(0xfee0d3),
        Warning | Gold | SynType | SynEmphasis | FgReplyEmphasis | FgIconAgent => YELLOW,
        FieldOutline => rgb(0x7a8d65),
        Slate => rgb(0xb3bcb5),
        Teal | SynString | SynLink | FgInlineCode | FgIconSearch => AQUA,
        FgInfo => rgb(0xbbdbd7),
        FgReview => rgb(0xdc9fbc),
        FgIdle => rgb(0xcea991),
        HeaderOrange => rgb(0xd8a58a),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x000000, 0.6),
        FgWhitespace => rgb(0xacb6af),
        BgTrailing => rgb(0x4d3e42),
        BgCurrentLine => rgb(0x2e3335),
        BgOrgBlock => rgb(0x32393d),
        BgShown => rgb(0x48414b),
        BgFlash => rgb(0x5e4d5b),
        BgProvisional => rgb(0x394b46),
        BgAsk => rgb(0x373b3a),
        BgTell => rgb(0x3a4448),
        FgLineNumber => rgb(0x97a19a),
        FgWrapMark => rgb(0x82ad8d),
        FgMode => rgb(0xffffff),
        FgModeInactive => rgb(0x949f98),
        BgModeInactive | BgFiller => rgb(0x2f3538),
        Divider => rgb(0x767670),
        SynComment => rgb(0x8b978f),
        SynKeyword | FgStoppedBreak => RED,
        SynFunction | SynMacro | FgAdded | FgIconWrite => GREEN,
        SynConstant | FgCommentAgent | FgIconShell => PURPLE,
        SynHeading | FgRemoved => rgb(0xff9899),
        FgJump | FgJumpNext => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        BgJumpNext => rgb(0x4fe0d0),
        BgAdded => rgb(0x3d4740),
        BgRefineAdded => rgb(0x4a5744),
        BgRemoved => rgb(0x44363b),
        BgRefineRemoved => rgb(0x6c4a4d),
        FgHunkHeader | FgCommentPerson | FgIconRead => BLUE,
        BgHeader => rgb(0x353e3b),
        BgCard => rgb(0x383940),
        FgFiller => rgb(0x515453),
        BgChanged => rgb(0x3b3a2d),
        BgAddedCurrent => rgb(0x303a2f),
        BgRemovedCurrent => rgb(0x584045),
        BgChangedCurrent => rgb(0x4a473b),
        FgStopped => rgb(0xfedea0),
        BgSaid => rgb(0x4d5254),
        FgTool => rgb(0xe7a9c6),
        FgRunning => rgb(0x97b070),
        FgShell => rgb(0xdea1be),
        FgBriefMark => rgb(0xc589a6),
        FgIconWeb => rgb(0x72aea6),
        FgIconTask => ORANGE,
        FgIconOther => rgb(0x9da9a0),
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(n) => age(&AGE, n),
        AgeBg(_) => BG0,
    }
}
