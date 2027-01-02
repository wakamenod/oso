//! `vague`: the vague palette, by Alberto Hernandez, under the MIT licence (ADR 0376,
//! `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.
//!
//! The palette's comment, `#606079`, is 3.0:1 on the background, so comments are drawn lighter
//! here, in its hue.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const BG: Color = rgb(0x141415);
const FG: Color = rgb(0xcdcdcd);
const INACTIVE_BG: Color = rgb(0x1c1c24);
const VISUAL: Color = rgb(0x333738);
const PROPERTY: Color = rgb(0xc3c3d5);
const BUILTIN: Color = rgb(0xb4d4cf);
const FUNC: Color = rgb(0xc48282);
const STRING: Color = rgb(0xe8b589);
const NUMBER: Color = rgb(0xe0a363);
const CONSTANT: Color = rgb(0xaeaed1);
const PARAMETER: Color = rgb(0xbb9dbd);
const ERROR: Color = rgb(0xd8647e);
const WARNING: Color = rgb(0xf3be7c);
const HINT: Color = rgb(0x7e98e8);
const KEYWORD: Color = rgb(0x6e94b2);
const TYPE: Color = rgb(0x9bb4bc);
const PLUS: Color = rgb(0x7fa563);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0x303031, 0xd8647e, 0x7fa563, 0xf3be7c, 0x6e94b2, 0xbb9dbd, 0xaeaed1, 0xc3c3d5, 0x7d7d91,
    0xde8296, 0x90ae7a, 0xebc18e, 0x83a1b8, 0xbfa8c1, 0xb5b5d0, 0xcdcdcd,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0xf3be7c, 0x7e98e8, 0xbb9dbd, 0x7fa563, 0xd8647e, 0xb4d4cf, 0xe0a363,
];

/// An annotation's colours by age.
const AGE: [u32; AGES] = [
    0xff3f3f, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f, 0x56ff3f,
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x3f99ff, 0x537dff, 0x7475ff,
    0xff3fff,
];

#[expect(clippy::too_many_lines, reason = "one arm for each colour")]
pub(in crate::theme) fn vague(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => BG,
        BgFloat => INACTIVE_BG,
        BgPrompt => rgb(0x2f3337),
        BgKey => rgb(0x262e34),
        BgMode => rgb(0x293640),
        Accent => rgb(0x6ea1c9),
        Error => rgb(0xfb839c),
        ErrorMark => ERROR,
        BgRegion => VISUAL,
        BgEscape => rgb(0x3d3125),
        BgMatch => rgb(0x5c401f),
        BgCurrent => rgb(0x4c5a58),
        BgSelected => rgb(0x2b353e),
        FgMain | FgLineNumberCurrent | FgFileHeader => FG,
        FgPrompt | Slate | FgIconOther => PROPERTY,
        FgFaint | FgLineNumber | FgMark => rgb(0x8b8b9d),
        FgQuestion => rgb(0x96aaea),
        Escape => rgb(0xffe7d0),
        Warning => rgb(0xfdc886),
        FieldOutline => rgb(0x4b6478),
        Gold | SynEmphasis | FgReplyEmphasis | FgIconAgent => WARNING,
        Teal | SynMacro | SynLink | FgIconSearch => BUILTIN,
        FgInfo => rgb(0x91a7eb),
        FgReview | SynConstant | FgIconShell => CONSTANT,
        FgIdle => rgb(0xd3b196),
        HeaderOrange => rgb(0xd7ad85),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x000000, 0.6),
        FgWhitespace => rgb(0xb4a5a3),
        BgTrailing => rgb(0x3b242a),
        BgCurrentLine => rgb(0x1e1d2c),
        BgOrgBlock => rgb(0x1a1a1b),
        BgShown => rgb(0x33333b),
        BgFlash => rgb(0x4a4a57),
        BgProvisional => rgb(0x343a3a),
        BgAsk => rgb(0x28231e),
        BgTell => rgb(0x262933),
        FgWrapMark => rgb(0x6ebacd),
        FgMode => rgb(0xd2d2d2),
        FgModeInactive => rgb(0x828295),
        BgModeInactive => rgb(0x1c1c1d),
        Divider => rgb(0x626262),
        SynComment => rgb(0x7d7d91),
        SynString | FgInlineCode => STRING,
        SynKeyword => KEYWORD,
        SynType => TYPE,
        SynFunction => FUNC,
        SynHeading => rgb(0x7aa0be),
        FgJump | FgJumpNext => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        BgJumpNext => rgb(0x4fe0d0),
        FgAdded => rgb(0x80a664),
        BgAdded => rgb(0x1c2d11),
        BgRefineAdded => rgb(0x384530),
        FgRemoved => rgb(0xec7790),
        BgRemoved => rgb(0x392027),
        BgRefineRemoved => rgb(0x5d323c),
        FgHunkHeader | FgCommentPerson => HINT,
        BgHeader => rgb(0x1e2226),
        FgCommentAgent | FgShell => PARAMETER,
        BgCard => rgb(0x232328),
        BgFiller => rgb(0x1d1d1e),
        FgFiller => rgb(0x404041),
        BgChanged => rgb(0x3a3127),
        BgAddedCurrent => rgb(0x2d3626),
        BgRemovedCurrent => rgb(0x4b2a32),
        BgChangedCurrent => rgb(0x302314),
        FgStopped => rgb(0xf5c07e),
        FgStoppedBreak => rgb(0xd3607a),
        BgSaid => rgb(0x232b2c),
        FgTool => rgb(0xb99bbb),
        FgRunning | FgIconWrite => PLUS,
        FgBriefMark => rgb(0x9e9ec0),
        FgIconRead => rgb(0x738cdb),
        FgIconWeb => rgb(0x7f99e9),
        FgIconTask => NUMBER,
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(n) => age(&AGE, n),
        AgeBg(_) => BG,
    }
}
