//! `gruvbox-dark-hard`: the Gruvbox, dark hard palette, by morhetz, from the port by NpX, under the
//! MIT licence (ADR 0376, `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.
//!
//! The palette's comment, `#928374`, is 4.5:1 on the background, so comments are drawn lighter
//! here, in its hue.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const DARK0_HARD: Color = rgb(0x1d2021);
const LIGHT1: Color = rgb(0xebdbb2);
const DARK3: Color = rgb(0x665c54);
const BRIGHT_RED: Color = rgb(0xfb4934);
const BRIGHT_GREEN: Color = rgb(0xb8bb26);
const BRIGHT_YELLOW: Color = rgb(0xfabd2f);
const BRIGHT_BLUE: Color = rgb(0x83a598);
const BRIGHT_PURPLE: Color = rgb(0xd3869b);
const BRIGHT_AQUA: Color = rgb(0x8ec07c);
const BRIGHT_ORANGE: Color = rgb(0xfe8019);
const LIGHT3: Color = rgb(0xbdae93);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0x1d2021, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984, 0x928374,
    0xfe7763, 0xb8bb26, 0xfabd2f, 0x86a89b, 0xd88a9f, 0x8ec07c, 0xebdbb2,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0xfabd2f, 0x83a598, 0xd3869b, 0xb8bb26, 0xfb4934, 0x8ec07c, 0xfe8019,
];

/// An annotation's colours by age.
const AGE: [u32; AGES] = [
    0xff5650, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f, 0x56ff3f,
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x3f99ff, 0x648cff, 0x8085ff,
    0xff3fff,
];

pub(in crate::theme) fn gruvbox_dark_hard(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => DARK0_HARD,
        BgFloat => rgb(0x312d2b),
        BgPrompt => rgb(0x484230),
        BgKey => rgb(0x493f24),
        BgMode => rgb(0x473500),
        Accent => rgb(0xe8ad19),
        Error => rgb(0xfe9385),
        ErrorMark => rgb(0xd93f2d),
        BgRegion => DARK3,
        BgEscape => rgb(0x4a331f),
        BgMatch => rgb(0x5d4028),
        BgCurrent => rgb(0x306941),
        BgSelected => rgb(0x433610),
        FgMain | FgLineNumberCurrent | FgFileHeader => LIGHT1,
        FgPrompt => rgb(0xe5d6bb),
        FgFaint | FgLineNumber | FgMark => rgb(0xaca095),
        FgQuestion => rgb(0xa7b8a1),
        Escape => rgb(0xfff8f4),
        Warning | Gold | SynType | SynEmphasis | FgReplyEmphasis | FgIconAgent => BRIGHT_YELLOW,
        FieldOutline => rgb(0xad862a),
        Slate => rgb(0xbeaf94),
        Teal | SynMacro | SynLink | FgIconSearch => BRIGHT_AQUA,
        FgInfo => rgb(0xc0d1ca),
        FgReview => rgb(0xd78a9f),
        FgIdle => rgb(0xe19550),
        HeaderOrange => rgb(0xea8e3e),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x000000, 0.6),
        FgWhitespace => rgb(0xbcb0a5),
        BgTrailing => rgb(0x492825),
        BgCurrentLine => rgb(0x2e2a28),
        BgOrgBlock => rgb(0x232625),
        BgShown => rgb(0x413439),
        BgFlash => rgb(0x5d444c),
        BgProvisional => rgb(0x344033),
        BgAsk => rgb(0x312e22),
        BgTell => rgb(0x343939),
        FgWrapMark => rgb(0xa3b791),
        FgMode => rgb(0xfdfcf8),
        FgModeInactive => rgb(0x9b8d7f),
        BgModeInactive => rgb(0x262828),
        Divider => rgb(0x6e6a5c),
        SynComment => rgb(0x938475),
        SynString | SynFunction | FgAdded | FgInlineCode | FgIconWrite => BRIGHT_GREEN,
        SynKeyword => BRIGHT_RED,
        SynConstant | FgCommentAgent | FgShell | FgIconShell => BRIGHT_PURPLE,
        SynHeading | FgRemoved => rgb(0xff7965),
        FgJump | FgJumpNext => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        BgJumpNext => rgb(0x4fe0d0),
        BgAdded => rgb(0x373a22),
        BgRefineAdded => rgb(0x525523),
        BgRemoved => rgb(0x442623),
        BgRefineRemoved => rgb(0x6f2f28),
        FgHunkHeader | FgCommentPerson | FgIconRead => BRIGHT_BLUE,
        BgHeader => rgb(0x353123),
        BgCard => rgb(0x2f2a2d),
        BgFiller => rgb(0x272928),
        FgFiller => rgb(0x4a4943),
        BgChanged => rgb(0x332c16),
        BgAddedCurrent => rgb(0x2c2e08),
        BgRemovedCurrent => rgb(0x5a2b26),
        BgChangedCurrent => rgb(0x443711),
        FgStopped => rgb(0xfbbe31),
        FgStoppedBreak => rgb(0xf4402c),
        BgSaid => rgb(0x41423f),
        FgTool | FgBriefMark => rgb(0xe496ab),
        FgRunning => rgb(0xa8aa00),
        FgIconWeb => rgb(0x8fb2a5),
        FgIconTask => BRIGHT_ORANGE,
        FgIconOther => LIGHT3,
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(n) => age(&AGE, n),
        AgeBg(_) => DARK0_HARD,
    }
}
