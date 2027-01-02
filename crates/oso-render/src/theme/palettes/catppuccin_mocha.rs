//! `catppuccin-mocha`: the Catppuccin Mocha palette, by Catppuccin, under the MIT licence (ADR
//! 0376, `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const BASE: Color = rgb(0x1e1e2e);
const TEXT: Color = rgb(0xcdd6f4);
const MANTLE: Color = rgb(0x181825);
const SURFACE1: Color = rgb(0x45475a);
const OVERLAY2: Color = rgb(0x9399b2);
const RED: Color = rgb(0xf38ba8);
const PEACH: Color = rgb(0xfab387);
const YELLOW: Color = rgb(0xf9e2af);
const GREEN: Color = rgb(0xa6e3a1);
const TEAL: Color = rgb(0x94e2d5);
const BLUE: Color = rgb(0x89b4fa);
const MAUVE: Color = rgb(0xcba6f7);
const PINK: Color = rgb(0xf5c2e7);
const LAVENDER: Color = rgb(0xb4befe);
const SUBTEXT1: Color = rgb(0xbac2de);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0x383a4c, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xbac2de, 0x9399b2,
    0xff96b3, 0xa6e3a1, 0xf9e2af, 0x8cb7fd, 0xcba6f7, 0x94e2d5, 0xcdd6f4,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0xf9e2af, 0x89b4fa, 0xf5c2e7, 0xa6e3a1, 0xf38ba8, 0x94e2d5, 0xfab387,
];

/// An annotation's colours by age.
const AGE: [u32; AGES] = [
    0xff5d56, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f, 0x56ff3f,
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x3f99ff, 0x678fff, 0x8388ff,
    0xff3fff,
];

pub(in crate::theme) fn catppuccin_mocha(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => BASE,
        BgFloat => MANTLE,
        BgPrompt => rgb(0x3e4057),
        BgKey => rgb(0x3c3e58),
        BgMode => rgb(0x424565),
        Accent => LAVENDER,
        Error => rgb(0xff96b3),
        ErrorMark => RED,
        BgRegion => SURFACE1,
        BgEscape => rgb(0x4a3c40),
        BgMatch => rgb(0x73423b),
        BgCurrent => rgb(0x29656c),
        BgSelected => rgb(0x424561),
        FgMain | FgLineNumberCurrent | FgFileHeader => TEXT,
        FgPrompt => rgb(0xc3c8da),
        FgFaint | FgLineNumber | FgMark => rgb(0x949ab3),
        FgQuestion => rgb(0xa3c2fa),
        Escape => rgb(0xffd03e),
        Warning | Gold | SynType | SynEmphasis | FgReplyEmphasis | FgStopped | FgIconAgent => {
            YELLOW
        }
        FieldOutline => rgb(0x8086b5),
        Slate | FgIconOther => SUBTEXT1,
        Teal | SynLink | FgIconSearch => TEAL,
        FgInfo => rgb(0xafcdfd),
        FgReview | SynKeyword | SynMacro | FgIconShell => MAUVE,
        FgIdle => rgb(0xddbaae),
        HeaderOrange => rgb(0xe7b8a1),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x000000, 0.6),
        FgWhitespace => rgb(0xa9afc8),
        BgTrailing => rgb(0x493446),
        BgCurrentLine => rgb(0x2b2c3e),
        BgOrgBlock => rgb(0x232434),
        BgShown => rgb(0x413956),
        BgFlash => rgb(0x5b4e74),
        BgProvisional => rgb(0x36454f),
        BgAsk => rgb(0x32303a),
        BgTell => rgb(0x32364b),
        FgWrapMark => rgb(0x94c5c7),
        FgMode => rgb(0xf9fafe),
        FgModeInactive | SynComment => OVERLAY2,
        BgModeInactive => rgb(0x262637),
        Divider => rgb(0x66697e),
        SynString | FgAdded | FgInlineCode | FgIconWrite => GREEN,
        SynFunction | FgHunkHeader | FgCommentPerson | FgIconRead => BLUE,
        SynConstant | FgIconTask => PEACH,
        SynHeading => rgb(0xd0abfc),
        FgJump | FgJumpNext => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        BgJumpNext => rgb(0x4fe0d0),
        BgAdded => rgb(0x1c434d),
        BgRefineAdded => rgb(0x4c6155),
        FgRemoved => rgb(0xff9fb9),
        BgRemoved => rgb(0x493148),
        BgRefineRemoved => rgb(0x6d465b),
        BgHeader => rgb(0x2e3045),
        FgCommentAgent | FgTool => PINK,
        BgCard => rgb(0x2f2c42),
        BgFiller => rgb(0x272738),
        FgFiller => rgb(0x46485b),
        BgChanged => rgb(0x423e43),
        BgAddedCurrent => rgb(0x3f4e4a),
        BgRemovedCurrent => rgb(0x5a3d50),
        BgChangedCurrent => rgb(0x594744),
        FgStoppedBreak => rgb(0xe67f9c),
        BgSaid => rgb(0x383838),
        FgRunning => rgb(0x96d291),
        FgShell => rgb(0xf7c4e9),
        FgBriefMark => rgb(0xbb96e6),
        FgIconWeb => rgb(0x7da7ec),
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(n) => age(&AGE, n),
        AgeBg(_) => BASE,
    }
}
