//! `amber`: near-black under warm text, oso's own palette (ADR 0376), held to every floor of
//! `dark`'s.
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0x2e2b23, 0xf0836a, 0xa9c46c, 0xecc55c, 0x8fb4d8, 0xec9ab4, 0x74c2ae, 0xbfae8a, 0xafa286,
    0xf1846b, 0xa9c46c, 0xecc55c, 0x8fb4d8, 0xc6a0d8, 0x74c2ae, 0xeee3c8,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0xecc55c, 0x8fb4d8, 0xe896b0, 0xa9c46c, 0xf5886f, 0x74c2ae, 0xf0a050,
];

/// An annotation's colours by age.
const AGE: [u32; AGES] = [
    0xff3f3f, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f, 0x56ff3f,
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x3f99ff, 0x4e78ff, 0x7272ff,
    0xff3fff,
];

#[expect(clippy::too_many_lines, reason = "one arm for each colour")]
pub(in crate::theme) fn amber(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => rgb(0x0c0a06),
        BgFloat => rgb(0x18140c),
        BgPrompt => rgb(0x39301e),
        BgKey => rgb(0x392c11),
        BgMode => rgb(0x4a3609),
        Accent | SynKeyword | SynHeading => rgb(0xeeb63e),
        Error => rgb(0xf1846b),
        ErrorMark => rgb(0xf0836a),
        BgRegion => rgb(0x113739),
        BgEscape => rgb(0x3a2815),
        BgMatch => rgb(0x483614),
        BgCurrent => rgb(0x2c5045),
        BgSelected => rgb(0x473715),
        FgMain | FgLineNumberCurrent | FgMode | FgFileHeader => rgb(0xeee3c8),
        FgPrompt | Slate | FgIconOther => rgb(0xbfae8a),
        FgFaint | FgLineNumber => rgb(0xac9f83),
        FgQuestion => rgb(0xb0c4d2),
        Escape => rgb(0xffb8a6),
        Warning => rgb(0xf1ca63),
        FieldOutline => rgb(0x9f7a2a),
        Gold => rgb(0xedc65d),
        Teal | SynLink | FgIconSearch => rgb(0x74c2ae),
        FgInfo => rgb(0x97b9db),
        FgReview | FgIconShell => rgb(0xc6a0d8),
        FgIdle => rgb(0xdba76b),
        HeaderOrange => rgb(0xe1a461),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x000000, 0.6),
        FgWhitespace => rgb(0xbd9f5c),
        BgTrailing => rgb(0x3a221a),
        BgCurrentLine => rgb(0x1a160e),
        BgOrgBlock => rgb(0x13110c),
        BgShown => rgb(0x312830),
        BgFlash => rgb(0x4d3e50),
        BgProvisional => rgb(0x212f28),
        BgAsk => rgb(0x201b0e),
        BgTell => rgb(0x1f2224),
        FgWrapMark => rgb(0x86af98),
        FgModeInactive | FgMark => rgb(0xafa286),
        BgModeInactive => rgb(0x16140f),
        Divider => rgb(0x625d51),
        SynComment => rgb(0xb2a589),
        SynString | FgInlineCode => rgb(0xc8c070),
        SynType => rgb(0x8cc4a4),
        SynFunction => rgb(0xfcde9c),
        SynConstant | FgIconTask => rgb(0xf0a050),
        SynMacro => rgb(0xd8a0c0),
        SynEmphasis | FgReplyEmphasis | FgStopped | FgIconAgent => rgb(0xecc55c),
        FgJump | FgJumpNext => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        BgJumpNext => rgb(0x4fe0d0),
        FgAdded | FgIconWrite => rgb(0xa9c46c),
        BgAdded => rgb(0x1f220f),
        BgRefineAdded => rgb(0x414929),
        FgRemoved => rgb(0xff977f),
        BgRemoved => rgb(0x381d13),
        BgRefineRemoved => rgb(0x60372b),
        FgHunkHeader | FgCommentPerson => rgb(0x8fb4d8),
        BgHeader => rgb(0x251d0c),
        FgCommentAgent => rgb(0xec9ab4),
        BgCard => rgb(0x1f191b),
        BgFiller => rgb(0x171510),
        FgFiller => rgb(0x3f3b33),
        BgChanged => rgb(0x2f2712),
        BgAddedCurrent => rgb(0x333820),
        BgRemovedCurrent => rgb(0x4c2c22),
        BgChangedCurrent => rgb(0x463b1c),
        FgStoppedBreak => rgb(0xd0664e),
        BgSaid => rgb(0x302d26),
        FgTool => rgb(0xf493b3),
        FgRunning => rgb(0xa5c067),
        FgShell => rgb(0xf09eb8),
        FgBriefMark => rgb(0xc99ddd),
        FgIconRead => rgb(0x8eb3d7),
        FgIconWeb => rgb(0x9ac0e5),
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(n) => age(&AGE, n),
        AgeBg(_) => rgb(0x0c0a06),
    }
}
