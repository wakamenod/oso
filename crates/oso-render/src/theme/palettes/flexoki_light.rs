//! `flexoki-light`: the Flexoki light palette, by Steph Ango, under the MIT licence (ADR 0376,
//! `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const PAPER: Color = rgb(0xfffcf0);
const BLACK: Color = rgb(0x100f0f);
const BASE_150: Color = rgb(0xdad8ce);
const BASE_500: Color = rgb(0x878580);
const BASE_700: Color = rgb(0x575653);
const RED_600: Color = rgb(0xaf3029);
const ORANGE_600: Color = rgb(0xbc5215);
const GREEN_600: Color = rgb(0x66800b);
const CYAN_600: Color = rgb(0x24837b);
const BLUE_600: Color = rgb(0x205ea6);
const PURPLE_600: Color = rgb(0x5e409d);
const MAGENTA_600: Color = rgb(0xa02f6f);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0xe4e1d7, 0xaf3029, 0x66800b, 0xad8301, 0x205ea6, 0xa02f6f, 0x24837b, 0x575653, 0x84827d,
    0xaf3029, 0x566d00, 0x806000, 0x205ea6, 0x5e409d, 0x017169, 0x100f0f,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0x9d7706, 0x205ea6, 0xa02f6f, 0x66800b, 0xaf3029, 0x24837b, 0xbc5215,
];

/// An annotation's fills by age.
const AGE: [u32; AGES] = [
    0xffcccc, 0xffd8cc, 0xffe4cc, 0xfff0cc, 0xf9f6c8, 0xf1fac8, 0xe8fdca, 0xdeffcc, 0xd2ffcc,
    0xccffd2, 0xccffde, 0xccffea, 0xccfff6, 0xccfcff, 0xccf0ff, 0xcce4ff, 0xccd8ff, 0xccccff,
    0xffccff,
];

pub(in crate::theme) fn flexoki_light(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => PAPER,
        BgFloat => rgb(0xf5f3e8),
        BgPrompt => rgb(0xdfe1dc),
        BgKey => rgb(0xdee4e5),
        BgMode => rgb(0xd7e5ee),
        Accent | SynType | FgHunkHeader | FgCommentPerson | FgIconWeb => BLUE_600,
        Error | ErrorMark | FgRemoved => RED_600,
        BgRegion => BASE_150,
        BgEscape => rgb(0xf5e2cf),
        BgMatch => rgb(0xfee59e),
        BgCurrent => rgb(0xa6c4be),
        BgSelected | BgTell => rgb(0xdbe4e9),
        FgMain | FgLineNumberCurrent | FgMode | FgFileHeader => BLACK,
        FgPrompt | Slate | FgIconOther => BASE_700,
        FgFaint | FgLineNumber | FgMark => rgb(0x6f6d69),
        FgQuestion => rgb(0x1a4271),
        Escape => rgb(0x813200),
        Warning | Gold => rgb(0x806000),
        FieldOutline => rgb(0x92afcc),
        Teal => rgb(0x147971),
        FgInfo => rgb(0x1f5ba1),
        FgReview | SynConstant | FgIconShell => PURPLE_600,
        FgIdle => rgb(0x8f5431),
        HeaderOrange => rgb(0x9b5126),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x1a1f33, 0.18),
        FgWhitespace => rgb(0x6b604a),
        BgTrailing => rgb(0xf3ddd2),
        BgCurrentLine => rgb(0xf7f5ea),
        BgOrgBlock => rgb(0xf8f5e9),
        BgShown => rgb(0xe8e1e5),
        BgFlash => rgb(0xd7c9de),
        BgProvisional => rgb(0xdce8dc),
        BgAsk => rgb(0xf9f4e0),
        FgWrapMark => rgb(0x376f68),
        FgModeInactive => rgb(0x706e6a),
        BgModeInactive => rgb(0xf7f4e8),
        Divider => rgb(0x949289),
        SynComment => BASE_500,
        SynString | SynLink => CYAN_600,
        SynKeyword => GREEN_600,
        SynFunction => ORANGE_600,
        SynMacro | FgCommentAgent | FgShell => MAGENTA_600,
        SynHeading | FgAdded => rgb(0x566d00),
        SynEmphasis | FgReplyEmphasis => rgb(0x9d7706),
        FgJump | FgJumpNext => rgb(0xffffff),
        BgJump => rgb(0x9c1a80),
        BgJumpNext => rgb(0x005c5a),
        BgAdded => rgb(0xf3f4dd),
        BgRefineAdded => rgb(0xd8dcb6),
        BgRemoved => rgb(0xf4dfd4),
        BgRefineRemoved => rgb(0xe9c3b9),
        BgHeader => rgb(0xedefea),
        BgCard => rgb(0xf3eeea),
        BgFiller => rgb(0xf6f3e8),
        FgFiller => rgb(0xc4c1b7),
        BgChanged => rgb(0xfff4c2),
        BgAddedCurrent => rgb(0xe2e5c5),
        BgRemovedCurrent => rgb(0xfef1ec),
        BgChangedCurrent => rgb(0xeee3c0),
        FgStopped => rgb(0xa87f00),
        FgStoppedBreak => rgb(0x910c0e),
        BgSaid => rgb(0xcac7bd),
        FgTool => rgb(0x8f1d60),
        FgInlineCode => rgb(0x218179),
        FgRunning => rgb(0x587000),
        FgBriefMark => rgb(0x50318c),
        FgIconRead => rgb(0x115299),
        FgIconWrite => rgb(0x607900),
        FgIconSearch => rgb(0x1b7d75),
        FgIconAgent => rgb(0x8d6a00),
        FgIconTask => rgb(0xba5011),
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(_) => BLACK,
        AgeBg(n) => age(&AGE, n),
    }
}
