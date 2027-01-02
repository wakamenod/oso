//! `kanagawa-dragon`: the Kanagawa Dragon palette, by Tommaso Laurenzi, under the MIT licence (ADR
//! 0376, `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.
//!
//! The palette's comment, `#737c73`, is 4.2:1 on the background, so comments are drawn lighter
//! here, in its hue.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const DRAGON_BLACK_3: Color = rgb(0x181616);
const DRAGON_WHITE: Color = rgb(0xc5c9c5);
const DRAGON_BLACK_0: Color = rgb(0x0d0c0c);
const WAVE_BLUE_1: Color = rgb(0x223249);
const DRAGON_RED: Color = rgb(0xc4746e);
const DRAGON_ORANGE: Color = rgb(0xb6927b);
const DRAGON_YELLOW: Color = rgb(0xc4b28a);
const DRAGON_GREEN_2: Color = rgb(0x8a9a7b);
const DRAGON_AQUA: Color = rgb(0x8ea4a2);
const DRAGON_BLUE_2: Color = rgb(0x8ba4b0);
const DRAGON_VIOLET: Color = rgb(0x8992a7);
const OLD_WHITE: Color = rgb(0xc8c093);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0x0d0c0c, 0xc4746e, 0x8a9a7b, 0xc4b28a, 0x8ba4b0, 0xa292a3, 0x8ea4a2, 0xc8c093, 0xa6a69c,
    0xf57784, 0x87a987, 0xe6c384, 0x7fb4ca, 0xa39ab9, 0x7aa89f, 0xc5c9c5,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0xc4b28a, 0x8ba4b0, 0xa292a3, 0x8a9a7b, 0xc4746e, 0x8ea4a2, 0xb6927b,
];

/// An annotation's colours by age.
const AGE: [u32; AGES] = [
    0xff3f3f, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f, 0x56ff3f,
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x3f99ff, 0x5680ff, 0x7678ff,
    0xff3fff,
];

#[expect(clippy::too_many_lines, reason = "one arm for each colour")]
pub(in crate::theme) fn kanagawa_dragon(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => DRAGON_BLACK_3,
        BgFloat => DRAGON_BLACK_0,
        BgPrompt => rgb(0x343637),
        BgKey => rgb(0x2f3235),
        BgMode => rgb(0x30373b),
        Accent | SynFunction | FgHunkHeader => DRAGON_BLUE_2,
        Error | FgRemoved => rgb(0xdb8982),
        ErrorMark | SynMacro => DRAGON_RED,
        BgRegion => WAVE_BLUE_1,
        BgEscape => rgb(0x382f2a),
        BgMatch => rgb(0x453822),
        BgCurrent => rgb(0x4a5251),
        BgSelected => rgb(0x303538),
        FgMain | FgLineNumberCurrent | FgFileHeader => DRAGON_WHITE,
        FgPrompt => rgb(0xcdc598),
        FgFaint => rgb(0xaab0aa),
        FgQuestion => rgb(0xa1b3b9),
        Escape => rgb(0xffdec9),
        Warning | Gold | SynEmphasis | FgReplyEmphasis => DRAGON_YELLOW,
        FieldOutline => rgb(0x63727a),
        Slate | FgIconOther => OLD_WHITE,
        Teal | SynType | SynLink | FgIconSearch => DRAGON_AQUA,
        FgInfo => rgb(0x99b7c6),
        FgReview => rgb(0x949db2),
        FgIdle => rgb(0xb7a07f),
        HeaderOrange => rgb(0xbba082),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x000000, 0.6),
        FgWhitespace => rgb(0xadb3ad),
        BgTrailing => rgb(0x3a2928),
        BgCurrentLine => rgb(0x22211f),
        BgOrgBlock => rgb(0x1d1b1b),
        BgShown => rgb(0x2f2f33),
        BgFlash => rgb(0x404149),
        BgProvisional => rgb(0x303232),
        BgAsk => rgb(0x272420),
        BgTell => rgb(0x2a2d2f),
        FgLineNumber | FgMark => rgb(0x9da39d),
        FgWrapMark => rgb(0x68ac9b),
        FgMode => rgb(0xdaddda),
        FgModeInactive => rgb(0x7f887f),
        BgModeInactive => rgb(0x201e1e),
        Divider => rgb(0x646463),
        SynComment => rgb(0x7a837a),
        SynString | FgInlineCode | FgIconWrite => DRAGON_GREEN_2,
        SynKeyword | FgIconShell => DRAGON_VIOLET,
        SynConstant | FgIconTask => DRAGON_ORANGE,
        SynHeading => rgb(0x969fb4),
        FgJump | FgJumpNext => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        BgJumpNext => rgb(0x4fe0d0),
        FgAdded => rgb(0x91a57e),
        BgAdded => rgb(0x21221d),
        BgRefineAdded => rgb(0x3f4338),
        BgRemoved => rgb(0x401f1e),
        BgRefineRemoved => rgb(0x583937),
        BgHeader => rgb(0x252627),
        FgCommentPerson => rgb(0x8ca5b1),
        FgCommentAgent => rgb(0x99829a),
        BgCard => rgb(0x232224),
        BgFiller => rgb(0x211f1f),
        FgFiller => rgb(0x434241),
        BgChanged => rgb(0x35312a),
        BgAddedCurrent => rgb(0x34372f),
        BgRemovedCurrent => rgb(0x48302f),
        BgChangedCurrent => rgb(0x46330b),
        FgStopped => rgb(0xdecca4),
        FgStoppedBreak => rgb(0xc3746e),
        BgSaid => rgb(0x2f2d2d),
        FgTool => rgb(0xaa96ac),
        FgRunning => rgb(0x96ab82),
        FgShell => rgb(0xc6b5c7),
        FgBriefMark => rgb(0x7b91c7),
        FgIconRead => rgb(0x7aa7bc),
        FgIconAgent => rgb(0xc2b088),
        FgIconWeb => rgb(0x96aeba),
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(n) => age(&AGE, n),
        AgeBg(_) => DRAGON_BLACK_3,
    }
}
