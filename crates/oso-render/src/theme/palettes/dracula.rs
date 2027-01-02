//! `dracula`: the Dracula Classic palette, by Dracula Theme, under the MIT licence (ADR 0376,
//! `third-party.md`).
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.
//!
//! The constants are the palette's colours by its own names, unchanged. Every other colour is
//! oso's, worked out from them.
//!
//! The palette's comment, `#6272a4`, is 3.0:1 on the background, so comments are drawn lighter
//! here, in its hue.

use super::ages::{AGES, age};
use super::org::{ORG_LEVELS, org_level};
use super::{Color, DEVICE, Name, ON_DEVICE, rgb, rgba, terminal};

const BACKGROUND: Color = rgb(0x282a36);
const FOREGROUND: Color = rgb(0xf8f8f2);
const SELECTION: Color = rgb(0x44475a);
const CYAN: Color = rgb(0x8be9fd);
const GREEN: Color = rgb(0x50fa7b);
const ORANGE: Color = rgb(0xffb86c);
const PINK: Color = rgb(0xff79c6);
const PURPLE: Color = rgb(0xbd93f9);
const RED: Color = rgb(0xff5555);
const YELLOW: Color = rgb(0xf1fa8c);

/// A terminal's colours, 0 to 15.
const TERMINAL: [u32; 16] = [
    0x474952, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xbfc3d9, 0x8390b7,
    0xff9995, 0x75fa95, 0xf3faa2, 0xcaa9f7, 0xfd95d0, 0xa3ecfb, 0xf8f8f2,
];

/// Org's heading levels 2 to 8.
const ORG: [u32; ORG_LEVELS] = [
    0xf1fa8c, 0xbd93f9, 0xff79c6, 0x50fa7b, 0xff5555, 0x8be9fd, 0xf9b266,
];

/// An annotation's colours by age.
const AGE: [u32; AGES] = [
    0xff635b, 0xff6c3f, 0xff993f, 0xffc63f, 0xfff33f, 0xddff3f, 0xb0ff3f, 0x83ff3f, 0x56ff3f,
    0x3fff56, 0x3fff83, 0x3fffb0, 0x3fffdd, 0x3ff3ff, 0x3fc6ff, 0x3f99ff, 0x6b92ff, 0x868cff,
    0xff3fff,
];

pub(in crate::theme) fn dracula(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain | FgMenuKey => BACKGROUND,
        BgFloat | BgFiller => rgb(0x32343f),
        BgPrompt => rgb(0x4b485c),
        BgKey | BgShown => rgb(0x463f5d),
        BgMode => rgb(0x4d4069),
        Accent => rgb(0xccaaff),
        Error => rgb(0xff9a96),
        ErrorMark | FgStoppedBreak => RED,
        BgRegion => SELECTION,
        BgEscape => rgb(0x534641),
        BgMatch => rgb(0x5a5e4c),
        BgCurrent => rgb(0x246981),
        BgSelected => rgb(0x493f62),
        FgMain | FgLineNumberCurrent | FgMode | FgFileHeader => FOREGROUND,
        FgPrompt => rgb(0xd0d4ea),
        FgFaint | FgLineNumber | FgMark => rgb(0x94a0c1),
        FgQuestion => rgb(0xd2b6f7),
        Escape => rgb(0xffd8a8),
        Warning => rgb(0xdde577),
        FieldOutline => rgb(0x896eb5),
        Gold | SynString | SynEmphasis | FgReplyEmphasis | FgStopped | FgInlineCode
        | FgIconAgent => YELLOW,
        Slate | FgIconOther => rgb(0xbfc3d9),
        Teal | SynType | SynLink | FgIconSearch => CYAN,
        FgInfo => rgb(0xd7befb),
        FgReview => rgb(0xc6a0fe),
        FgIdle => rgb(0xe2bd9d),
        HeaderOrange => rgb(0xecbb8d),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Shadow => rgba(0x000000, 0.6),
        FgWhitespace => rgb(0xaab6d8),
        BgTrailing => rgb(0x53333c),
        BgCurrentLine => rgb(0x2d2f3e),
        BgOrgBlock => rgb(0x333541),
        BgFlash => rgb(0x5c4f7a),
        BgProvisional => rgb(0x3c505e),
        BgAsk => rgb(0x353839),
        BgTell => rgb(0x403f52),
        FgWrapMark => rgb(0x88c5e1),
        FgModeInactive => rgb(0x8f9bbe),
        BgModeInactive => rgb(0x31333e),
        Divider => rgb(0x73747a),
        SynComment => rgb(0x8390b7),
        SynKeyword | FgCommentAgent => PINK,
        SynFunction | SynMacro | FgAdded | FgIconWrite => GREEN,
        SynConstant | FgHunkHeader | FgCommentPerson | FgIconRead => PURPLE,
        SynHeading => rgb(0xff8bcc),
        FgJump | FgJumpNext => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        BgJumpNext => rgb(0x4fe0d0),
        BgAdded => rgb(0x314940),
        BgRefineAdded => rgb(0x326d49),
        FgRemoved => rgb(0xff938c),
        BgRemoved => rgb(0x4e2f39),
        BgRefineRemoved => rgb(0x783a41),
        BgHeader => rgb(0x38364b),
        BgCard => rgb(0x37344a),
        FgFiller => rgb(0x52535d),
        BgChanged => rgb(0x4d423f),
        BgAddedCurrent => rgb(0x054e31),
        BgRemovedCurrent => rgb(0x64363f),
        BgChangedCurrent => rgb(0x45342a),
        BgSaid => rgb(0x53555d),
        FgTool => rgb(0xec68b5),
        FgRunning => rgb(0x37e86a),
        FgShell => rgb(0xf44ddd),
        FgBriefMark => rgb(0xad83e8),
        FgIconShell => rgb(0xb086eb),
        FgIconWeb => rgb(0xc7a2fe),
        FgIconTask => ORANGE,
        Terminal(n) => terminal(&TERMINAL, n),
        OrgLevel(n) => org_level(&ORG, n),
        AgeFg(n) => age(&AGE, n),
        AgeBg(_) => BACKGROUND,
    }
}
