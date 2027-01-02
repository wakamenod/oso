//! `alucard`: the Alucard Classic palette, by Dracula Theme, under the MIT licence (ADR 0376,
//! `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const BACKGROUND: Color = rgb(0xfffbeb);
const FOREGROUND: Color = rgb(0x1f1f1f);
const SELECTION: Color = rgb(0xcfcfde);
const COMMENT: Color = rgb(0x6c664b);
const CYAN: Color = rgb(0x036a96);
const GREEN: Color = rgb(0x14710a);
const ORANGE: Color = rgb(0xa34d14);
const PINK: Color = rgb(0xa3144d);
const PURPLE: Color = rgb(0x644ac9);
const RED: Color = rgb(0xcb3a2a);
const YELLOW: Color = rgb(0x846e15);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0xe6e2d4, 0xcb3a2a, 0x14710a, 0x846e15, 0x644ac9, 0xa3144d, 0x036a96, 0x55513c, 0x6c664b,
    0xa53428, 0x165f0f, 0x6e5d17, 0x5541a4, 0x861643, 0x095a7c, 0x1f1f1f,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0x846e15, 0x644ac9, 0xa3144d, 0x14710a, 0xcb3a2a, 0x036a96, 0xa34d14,
];

/// An annotation's fills by age.
const AGE: [u32; AGES] = [
    0xffcccc, 0xffd8cc, 0xffe4cc, 0xfff0cc, 0xf9f6c8, 0xf1fac8, 0xe8fdca, 0xdeffcc, 0xd2ffcc,
    0xccffd2, 0xccffde, 0xccffea, 0xccfff6, 0xccfcff, 0xccf0ff, 0xcce4ff, 0xccd8ff, 0xccccff,
    0xffccff,
];

pub(in crate::theme) fn alucard(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => BACKGROUND,
        BgFloat => rgb(0xf0ecdb),
        BgPrompt => rgb(0xe5e0db),
        BgKey | BgShown => rgb(0xe8e0e6),
        BgMode => rgb(0xddd4e8),
        Accent | FgReview | SynConstant | FgHunkHeader | FgCommentPerson | FgIconShell => PURPLE,
        Error => rgb(0xb42718),
        ErrorMark => RED,
        BgRegion => SELECTION,
        BgEscape => rgb(0xf1e1cb),
        BgMatch => rgb(0xede4be),
        BgCurrent => rgb(0x9fbcbf),
        BgSelected => rgb(0xe2d9e5),
        FgMain | FgLineNumberCurrent | FgMode | FgFileHeader => FOREGROUND,
        FgPrompt | Slate | FgIconOther => rgb(0x55513c),
        FgFaint | FgLineNumber | FgMark => rgb(0x6b654a),
        FgQuestion => rgb(0x4c3b8e),
        Escape => rgb(0x7c3100),
        Warning => rgb(0x705c03),
        FieldOutline => rgb(0xb3a5da),
        Gold => rgb(0x745f00),
        Teal | SynType | SynLink | FgIconSearch => CYAN,
        FgInfo => rgb(0x573db3),
        FgIdle => rgb(0x804f26),
        HeaderOrange => rgb(0x8c4e20),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x1a1f33, 0.18),
        FgWhitespace => rgb(0x494329),
        BgTrailing => rgb(0xf7dece),
        BgCurrentLine => rgb(0xf7f3e1),
        BgOrgBlock | BgFiller => rgb(0xf8f4e4),
        BgFlash => rgb(0xddc7f7),
        BgProvisional => rgb(0xd9e5de),
        BgAsk => rgb(0xf7f1dd),
        BgTell => rgb(0xe7e0e3),
        FgWrapMark => rgb(0x2e6877),
        FgModeInactive | SynComment => COMMENT,
        BgModeInactive => rgb(0xf7f4e4),
        Divider => rgb(0x949185),
        SynString | SynEmphasis | FgReplyEmphasis | FgStopped | FgInlineCode => YELLOW,
        SynKeyword | SynHeading | FgCommentAgent => PINK,
        SynFunction | SynMacro | FgIconWrite => GREEN,
        FgJump | FgJumpNext => rgb(0xffffff),
        BgJump => rgb(0x9c1a80),
        BgJumpNext => rgb(0x005c5a),
        FgAdded => rgb(0x0f6e04),
        BgAdded => rgb(0xe5f2c3),
        BgRefineAdded => rgb(0xc3d8b2),
        FgRemoved => rgb(0xb72315),
        BgRemoved => rgb(0xffeee4),
        BgRefineRemoved => rgb(0xf1c5b5),
        BgHeader => rgb(0xf2ece8),
        BgCard => rgb(0xf3eee8),
        FgFiller => rgb(0xc5c2b4),
        BgChanged => rgb(0xefe9d0),
        BgAddedCurrent => rgb(0xd3e1c1),
        BgRemovedCurrent => rgb(0xf4d2c2),
        BgChangedCurrent => rgb(0xdfd9ba),
        FgStoppedBreak => rgb(0x6f0300),
        BgSaid => rgb(0xe3e0d6),
        FgTool => rgb(0xb52a5b),
        FgRunning => rgb(0x086100),
        FgShell => rgb(0x7f4654),
        FgBriefMark => rgb(0x5739b8),
        FgIconRead => rgb(0x593cbb),
        FgIconAgent => rgb(0x836d13),
        FgIconWeb => rgb(0x6f57d7),
        FgIconTask => ORANGE,
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(_) => FOREGROUND,
        AgeBg(n) => age(&AGE, n),
    }
}
