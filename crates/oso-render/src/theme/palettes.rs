//! The built-in themes' palettes (ADR 0027, ADR 0089, ADR 0376): every name a face map refers to, and
//! the colour each theme gives it.
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.

use super::{Color, rgb, rgba};

mod ages;
mod alucard;
mod amber;
mod catppuccin_mocha;
mod cyberdream;
mod dracula;
mod everforest_dark_hard;
mod flexoki_light;
mod gruvbox_dark_hard;
mod kanagawa_dragon;
mod moonfly;
mod org;
mod oxocarbon;
mod rose_pine;
mod tokyo_night;
mod vague;
use ages::{DARK_AGES, DUSK_AGES, LIGHT_AGES, age};
pub(super) use alucard::alucard;
pub(super) use amber::amber;
pub(super) use catppuccin_mocha::catppuccin_mocha;
pub(super) use cyberdream::cyberdream;
pub(super) use dracula::dracula;
pub(super) use everforest_dark_hard::everforest_dark_hard;
pub(super) use flexoki_light::flexoki_light;
pub(super) use gruvbox_dark_hard::gruvbox_dark_hard;
pub(super) use kanagawa_dragon::kanagawa_dragon;
pub(super) use moonfly::moonfly;
use org::{DARK_ORG_LEVELS, DUSK_ORG_LEVELS, LIGHT_ORG_LEVELS, org_level};
pub(super) use oxocarbon::oxocarbon;
pub(super) use rose_pine::rose_pine;
pub(super) use tokyo_night::tokyo_night;
pub(super) use vague::vague;

/// The names of a palette's colours. A face map refers to these, and each theme's palette
/// gives every one a colour (ADR 0027's two layers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Name {
    BgMain,
    BgFloat,
    /// A prompt's panel, lit apart from the text so that it is seen at once (ADR 0241).
    BgPrompt,
    /// A quiet key chip, the accent's letters on it (ADR 0326): of a key that keeps its menu open.
    BgKey,
    BgMode,
    /// What has the keys or is theirs to press (ADR 0326): the edge of the window in use, the bar at
    /// the current row or hunk, and a key.
    Accent,
    /// What failed (ADR 0326), apart from a terminal's red.
    Error,
    /// A failed message's mark and edge, fuller than [`Name::Error`], which words are read in
    /// (ADR 0301).
    ErrorMark,
    BgRegion,
    BgEscape,
    BgMatch,
    BgCurrent,
    BgSelected,
    FgMain,
    FgPrompt,
    /// What is looked up and not read (ADR 0354): ids, times, positions. The third strength of text,
    /// at 4.5:1 on the background, the current line, a float and a card, and nowhere else.
    FgFaint,
    /// A question's words, apart from every colour buffer text is drawn in.
    FgQuestion,
    Escape,
    Warning,
    FieldOutline,
    /// A completion's matched characters.
    Gold,
    /// What is said of a candidate.
    Slate,
    /// A completion's count and label.
    Teal,
    /// Information a language server reports (ADR 0138), a blue read on the modelines too, and
    /// a done session's mark (ADR 0131, as amended).
    FgInfo,
    /// The mark of a session ready for review (ADR 0131, as amended): a muted purple, apart
    /// from the space in front's name and a repository's blue.
    FgReview,
    /// An idle session's mark (ADR 0131, as amended): a muted brown, redder than the warning's
    /// amber and greyer than an escape's orange.
    FgIdle,
    /// An orange icon on the selected window's pill (ADR 0355): that brown, lighter in the dark theme,
    /// where it is too faint on the pill's fill.
    HeaderOrange,
    /// The header's pill of a device that has the person's keys, and what is on it (ADR 0357).
    BgDevice,
    FgDevice,
    Shadow,
    /// Whitespace's marks: dim, to notice rather than read.
    FgWhitespace,
    /// Trailing whitespace's fill.
    BgTrailing,
    /// The current line's band.
    BgCurrentLine,
    /// The band behind an Org block (ADR 0228, step 13): a step from the background, and in a
    /// dark theme from the current line's band, which is drawn over it. A light theme's two are
    /// too near for a whole step between, and a band past the current line's would hold its
    /// syntax colours under 7:1.
    BgOrgBlock,
    /// The band of the session `*Spaces*` shows (ADR 0140).
    BgShown,
    /// The cursor flash, at full strength.
    BgFlash,
    /// A dictation's text while Claude fixes it (ADR 0175, step 2).
    BgProvisional,
    /// A request's ground (ADR 0180).
    BgAsk,
    /// A notice's ground (ADR 0393).
    BgTell,
    /// Line numbers, dim, and the current line's, bright.
    FgLineNumber,
    FgLineNumberCurrent,
    /// The wrap mark: dim, as whitespace's marks, in a hue of its own.
    FgWrapMark,
    /// The selected window's modeline text.
    FgMode,
    /// A modeline of a window that is not selected: dimmer than the selected one's.
    FgModeInactive,
    BgModeInactive,
    /// The line between side by side windows.
    Divider,
    /// What highlighting says text is (ADR 0111): oso's own colours, computed in OKLab for each
    /// class with the look of a vivid syntax mapping the author picked, each just light (or dark)
    /// enough for 7:1 on the background and the current line's band. Provisional, until the
    /// author's own syntax theme replaces them. Fields are drawn as text, in `FgMain`.
    SynComment,
    SynString,
    SynKeyword,
    SynType,
    SynFunction,
    SynConstant,
    SynMacro,
    SynHeading,
    SynLink,
    /// Emphasis in Org, and in Markdown where no font slants it (ADR 0351).
    SynEmphasis,
    /// Emphasis in a reply, which holds others' text, so it stands apart from an escape.
    FgReplyEmphasis,
    /// The marks of Markdown and Org, and a reply's bullets (ADR 0351): faint beside the text, at 4.5:1 where text is written and 3:1
    /// on a review's bands.
    FgMark,
    /// A jump's label (ADR 0116): its first key, and the keys after it. Each a strong fill of a
    /// hue no other fill takes, its text at 7:1 on it.
    FgJump,
    BgJump,
    FgJumpNext,
    BgJumpNext,
    /// The letter on a filled key chip, whose fill is the accent (ADR 0326).
    FgMenuKey,
    /// A review's rows (ADR 0122): an added and a removed line's text and band, the stronger
    /// bands of their refined words, the headers' text and band, and the comments' labels, the
    /// person's and an agent's in hues apart, and their band.
    FgAdded,
    BgAdded,
    BgRefineAdded,
    FgRemoved,
    BgRemoved,
    BgRefineRemoved,
    FgHunkHeader,
    FgFileHeader,
    BgHeader,
    FgCommentPerson,
    FgCommentAgent,
    BgCard,
    /// The band behind a pane's filler rows, neutral and faint, and the shade drawn over it,
    /// fainter than any text (ADR 0199).
    BgFiller,
    FgFiller,
    /// The band behind a changed line paired across the sides (ADR 0199), in a hue apart from
    /// the added and removed bands.
    BgChanged,
    /// The current hunk's bands in a review's two panes (ADR 0201), stronger than the others.
    BgAddedCurrent,
    BgRemovedCurrent,
    BgChangedCurrent,
    /// The arrow at the line where a program stands (ADR 0371), and at one with a breakpoint: a yellow and
    /// a red, at least 25 apart in CIE L*.
    FgStopped,
    FgStoppedBreak,
    /// The band behind the person's words in a native session (ADR 0327): a neutral apart from the
    /// current line's, the region's and a code block's.
    BgSaid,
    /// A native session's rows (ADR 0165): a tool's name, inline code and a running mark.
    /// A tool's name is in no hue a reply's text has; inline code is in a string's.
    FgTool,
    FgInlineCode,
    FgRunning,
    /// A shell command in a session's composer (ADR 0374): its edge, its `!` and its word.
    FgShell,
    /// The bar beside what an agent wrote to start a session, and who it is from (ADR 0327).
    FgBriefMark,
    /// A badge and its chip, by what its tool does.
    FgIconRead,
    FgIconWrite,
    FgIconShell,
    FgIconSearch,
    FgIconAgent,
    FgIconWeb,
    FgIconTask,
    FgIconOther,
    /// A terminal's colour 0 to 15 (ADR 0120), from the theme's table of them: 0 black, 1 red,
    /// 2 green, 3 yellow, 4 blue, 5 magenta, 6 cyan, 7 light grey, and 8 to 15 their bright
    /// forms. 1 to 6 and 9 to 14 are read at 7:1 on the background, as highlighted text is.
    /// Provisional, until the author picks from screenshots.
    Terminal(u8),
    /// An annotation's text in the age `n` (ADR 0209): 0 the newest to 17 the oldest, and 18
    /// a line no commit has. A dark theme's colours, at 4.5:1 on the background and the
    /// current line's band; a light theme's text.
    AgeFg(u8),
    /// An Org heading's title at level `n`, 2 to 8 (ADR 0228): level 1 is the text's colour,
    /// in bold. The terminal's hues in the order Org gives its level faces, yellow, blue,
    /// magenta, green, red and cyan, then a bright magenta, or in dusk a bright yellow, where the
    /// magenta would be level 4's; each made just dark (or light) enough to be read as
    /// highlighted text is, at 7:1 on the background.
    OrgLevel(u8),
    /// The fill of an annotation's row in the age `n`: a light theme's pale colours, at the
    /// fills' step from the background; a dark theme's background, which is not drawn.
    AgeBg(u8),
}

/// Colour `n` of a theme's terminal table, `n` modulo 16.
fn terminal(table: &[u32; 16], n: u8) -> Color {
    rgb(table[usize::from(n % 16)])
}

/// `dark`'s terminal colours. From its palette: 3 the completion's gold, 8 the line numbers' grey
/// and 15 the modeline's white.
const DARK_TERMINAL: [u32; 16] = [
    0x2b2e3b, 0xff8f87, 0x8fd17a, 0xf7c96e, 0x82a8ff, 0xd99af0, 0x4fd0e0, 0xc4c8d4, //
    0x767c93, 0xffaaa4, 0xa8eb94, 0xffe08a, 0xa8c4ff, 0xebb4ff, 0x8ce8f0, 0xffffff,
];

/// `light`'s terminal colours. From its palette: 0 the text, 3 the warning's brown, 7 the
/// border's grey, 8 the line numbers' and 15 the float's fill.
const LIGHT_TERMINAL: [u32; 16] = [
    0x15161b, 0x9c1c1c, 0x1a5c1a, 0x6e4600, 0x1a46ad, 0x8a1f8a, 0x005a5c, 0xc2c6d4, //
    0x6e7385, 0xa31f1a, 0x205e18, 0x634800, 0x2848b8, 0x86259a, 0x005e66, 0xeff0f5,
];

/// `dusk`'s terminal colours, pale to reach 7:1 on its grey. From its palette: 3 the
/// warning's yellow and 8 the divider's grey.
const DUSK_TERMINAL: [u32; 16] = [
    0x2a2a33, 0xffcac6, 0xa8f5a0, 0xffdd6f, 0xc4d4ff, 0xf9c8ff, 0x9ef0f5, 0xd8dbe6, //
    0x8c8fa3, 0xffd6d3, 0xc4ffbc, 0xfff0b0, 0xd6e2ff, 0xfbd6ff, 0xbff8fb, 0xffffff,
];

/// The orange of the ring around a device that has the person's keys and of its header's pill, the
/// same in every theme, as the frame it is around is black in each; and the ink on it.
const DEVICE: Color = rgb(0xff9d4d);
const ON_DEVICE: Color = rgb(0x16171b);

/// Near-black, with a high-contrast foreground: the default.
#[expect(clippy::too_many_lines, reason = "one arm for each colour")]
pub(super) fn dark(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain => rgb(0x0d0e12),
        BgFloat => rgb(0x181a22),
        BgPrompt => rgb(0x343a52),
        BgKey => rgb(0x283050),
        // The selected window's modeline in blue, far apart from the others' (ADR 0112).
        BgMode => rgb(0x2c3f6e),
        Accent => rgb(0x71a4ff),
        Error => rgb(0xff8a82),
        ErrorMark => rgb(0xf4473f),
        BgRegion => rgb(0x26365c),
        BgEscape => rgb(0x3a2718),
        BgMatch => rgb(0x3a2e10),
        // The current match in teal, apart from the others' amber by hue.
        BgCurrent => rgb(0x00566a),
        BgSelected => rgb(0x1e3366),
        FgMain => rgb(0xeceef4),
        FgPrompt => rgb(0xa6b0d0),
        FgFaint => rgb(0x8790b2),
        FgQuestion => rgb(0xb8dcff),
        Escape => rgb(0xfab06e),
        Warning => rgb(0xf5c84c),
        FieldOutline => rgb(0x5a76c2),
        Gold => rgb(0xf7c96e),
        Slate => rgb(0x9fabd2),
        FgInfo => rgb(0x6cc4ff),
        FgReview => rgb(0xc08cec),
        FgIdle => rgb(0xcc9278),
        HeaderOrange => rgb(0xd9a48c),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Teal => rgb(0x5ad6ae),
        FgWhitespace => rgb(0x9aa0b8),
        BgTrailing => rgb(0x3a1b22),
        BgCurrentLine => rgb(0x181a22),
        BgOrgBlock => rgb(0x131418),
        BgShown => rgb(0x2a2140),
        BgFlash => rgb(0x4a2a5a),
        BgProvisional => rgb(0x15323a),
        BgAsk => rgb(0x211c12),
        BgTell => rgb(0x1b2236),
        FgLineNumber => rgb(0x767c93),
        FgLineNumberCurrent => rgb(0xd8dbe6),
        FgWrapMark => rgb(0x6aa6c4),
        FgMode => rgb(0xffffff),
        FgModeInactive => rgb(0x8e95ad),
        BgModeInactive => rgb(0x15171e),
        Divider => rgb(0x60667e),
        Shadow => rgba(0x000000, 0.6),
        SynComment => rgb(0xb2b0aa),
        SynString => rgb(0xa1a7eb),
        SynKeyword => rgb(0xc695e0),
        SynType => rgb(0x3cbd93),
        SynFunction => rgb(0xe48eb4),
        SynConstant => rgb(0x00bbe2),
        SynMacro => rgb(0xfd84bf),
        SynHeading => rgb(0xe69292),
        SynLink => rgb(0x0bbcb9),
        SynEmphasis | FgReplyEmphasis => rgb(0xbbaa0c),
        FgMark => rgb(0x7d8399),
        // A bright magenta and a bright cyan, far from the escape's orange and the matches' fills.
        FgJump => rgb(0x0d0e12),
        BgJump => rgb(0xff6ad5),
        FgJumpNext => rgb(0x0d0e12),
        BgJumpNext => rgb(0x4fe0d0),
        FgMenuKey => rgb(0x0d0e12),
        // Dark green, red and amber bands, as saturated as highlighted text at 6:1 on them
        // allows, so that the other hunks' are seen beside the background (ADR 0201), under
        // green and red text.
        FgAdded => rgb(0x6ee09a),
        BgAdded => rgb(0x022e12),
        BgRefineAdded => rgb(0x24553a),
        FgRemoved => rgb(0xff9aa6),
        BgRemoved => rgb(0x420818),
        BgRefineRemoved => rgb(0x66283a),
        FgHunkHeader => rgb(0x9ccfff),
        FgFileHeader => rgb(0xffffff),
        BgHeader => rgb(0x1b2236),
        FgCommentPerson => rgb(0xa9d4ff),
        FgCommentAgent => rgb(0xf2c2ff),
        BgCard => rgb(0x1d1b2a),
        BgFiller => rgb(0x17181e),
        FgFiller => rgb(0x40434f),
        BgChanged => rgb(0x382200),
        BgAddedCurrent => rgb(0x10402a),
        BgRemovedCurrent => rgb(0x5c1a28),
        BgChangedCurrent => rgb(0x4a3700),
        FgStopped => rgb(0xf5c84c),
        FgStoppedBreak => rgb(0xf4473f),
        BgSaid => rgb(0x25262b),
        FgBriefMark => rgb(0xdcb6ff),
        FgTool => rgb(0xff9ccf),
        FgShell => rgb(0xff74c4),
        FgInlineCode => rgb(0xa1a7eb),
        FgRunning => rgb(0xa8e03c),
        FgIconRead => rgb(0x8ab4ff),
        FgIconWrite => rgb(0x86cf86),
        FgIconShell => rgb(0xc9a0ff),
        FgIconSearch => rgb(0x62d3c0),
        FgIconAgent => rgb(0xf0c45c),
        FgIconWeb => rgb(0x6fd0f5),
        FgIconTask => rgb(0xf0a060),
        FgIconOther => rgb(0xb9bfce),
        Terminal(n) => terminal(&DARK_TERMINAL, n),
        OrgLevel(n) => org_level(&DARK_ORG_LEVELS, n),
        AgeFg(n) => age(&DARK_AGES, n),
        AgeBg(_) => dark(BgMain),
    }
}

/// Near-white, with a near-black foreground: `dark`'s pair.
#[expect(clippy::too_many_lines, reason = "one arm for each colour")]
pub(super) fn light(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain => rgb(0xfbfbf8),
        BgFloat => rgb(0xeff0f5),
        BgPrompt => rgb(0xd8deec),
        BgKey => rgb(0xffffff),
        BgMode => rgb(0xb8cdf2),
        Accent => rgb(0x265bc0),
        Error => rgb(0xa72126),
        ErrorMark => rgb(0xd3222a),
        BgRegion => rgb(0xc8d6f5),
        BgEscape => rgb(0xf7e2cf),
        BgMatch => rgb(0xf6e6b4),
        BgCurrent => rgb(0x8fdcd0),
        BgSelected => rgb(0xccdcff),
        FgMain => rgb(0x15161b),
        FgPrompt => rgb(0x46507a),
        FgFaint => rgb(0x646a82),
        FgQuestion => rgb(0x1a3a8c),
        Escape => rgb(0x8a3f00),
        Warning => rgb(0x6e4600),
        FieldOutline => rgb(0x4a6cc4),
        Gold => rgb(0x623c00),
        Slate => rgb(0x46507a),
        FgInfo => rgb(0x004c99),
        FgReview => rgb(0x6243b0),
        FgIdle | HeaderOrange => rgb(0x70403a),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Teal => rgb(0x006b52),
        FgWhitespace => rgb(0x5f6577),
        BgTrailing => rgb(0xf5d6d6),
        BgCurrentLine => rgb(0xeeefe8),
        BgOrgBlock => rgb(0xf3f3f0),
        BgShown => rgb(0xe9dcf5),
        BgFlash => rgb(0xebc9ef),
        BgProvisional => rgb(0xc4e6e6),
        BgAsk => rgb(0xf8eed2),
        BgTell => rgb(0xe6ebf7),
        FgLineNumber => rgb(0x6e7385),
        FgLineNumberCurrent => rgb(0x272a33),
        FgWrapMark => rgb(0x2f6684),
        FgMode => rgb(0x0b0c10),
        FgModeInactive => rgb(0x5a6178),
        BgModeInactive => rgb(0xeef0f4),
        Divider => rgb(0x858a9b),
        Shadow => rgba(0x1a1f33, 0.18),
        SynComment => rgb(0x444345),
        SynString => rgb(0x3837c0),
        SynKeyword => rgb(0x5536a9),
        SynType => rgb(0x384d6b),
        SynFunction => rgb(0x882757),
        SynConstant => rgb(0x002ee0),
        SynMacro => rgb(0x900636),
        SynHeading => rgb(0x76273f),
        SynLink => rgb(0x06525e),
        SynEmphasis => rgb(0x6d4802),
        FgReplyEmphasis => rgb(0x504f2e),
        FgMark => rgb(0x6f6d60),
        // A deep magenta and a deep teal, white on them.
        FgJump => rgb(0xffffff),
        BgJump => rgb(0x9c1a80),
        FgJumpNext => rgb(0xffffff),
        BgJumpNext => rgb(0x005c5a),
        FgMenuKey => rgb(0xffffff),
        FgAdded => rgb(0x0b5a26),
        BgAdded => rgb(0xc2fee2),
        BgRefineAdded => rgb(0x8cdc98),
        FgRemoved => rgb(0x8a1424),
        BgRemoved => rgb(0xffe5ee),
        BgRefineRemoved => rgb(0xf5c0c6),
        FgHunkHeader => rgb(0x1d4a8f),
        FgFileHeader => rgb(0x0b0c10),
        BgHeader => rgb(0xe6ebf7),
        FgCommentPerson => rgb(0x123f8a),
        FgCommentAgent => rgb(0x6a1b84),
        BgCard => rgb(0xf0eef8),
        BgFiller => rgb(0xefefeb),
        FgFiller => rgb(0xb8b8b0),
        BgChanged => rgb(0xfeecb0),
        BgAddedCurrent => rgb(0xa8f0a8),
        BgRemovedCurrent => rgb(0xffc9d4),
        BgChangedCurrent => rgb(0xffdc60),
        FgStopped => rgb(0xaa7c00),
        FgStoppedBreak => rgb(0x84101a),
        BgSaid => rgb(0xddddda),
        FgBriefMark => rgb(0x6a1b84),
        FgTool => rgb(0xbf1a5e),
        FgShell => rgb(0xc4137f),
        FgInlineCode => rgb(0x3837c0),
        FgRunning => rgb(0x2e7a1c),
        FgIconRead => rgb(0x1a46ad),
        FgIconWrite => rgb(0x1f6b1f),
        FgIconShell => rgb(0x6a2bb0),
        FgIconSearch => rgb(0x006458),
        FgIconAgent => rgb(0x6a4a00),
        FgIconWeb => rgb(0x005a80),
        FgIconTask => rgb(0x8f3f00),
        FgIconOther => rgb(0x4a5060),
        Terminal(n) => terminal(&LIGHT_TERMINAL, n),
        OrgLevel(n) => org_level(&LIGHT_ORG_LEVELS, n),
        AgeFg(_) => light(FgMain),
        AgeBg(n) => age(&LIGHT_AGES, n),
    }
}

/// The M2 steps' dark grey, with the float's colours as ADR 0075 and ADR 0076 picked them.
/// Where those missed a floor, the nearest colour that meets it, its hue kept (ADR 0089).
#[expect(clippy::too_many_lines, reason = "one arm for each colour")]
pub(super) fn dusk(name: Name) -> Color {
    use Name::*;
    match name {
        BgMain => rgb(0x3f3f4b),
        BgFloat => rgb(0x474959),
        // Darker than the text, as a lighter fill would bring the prompt's words under 4.5:1.
        BgPrompt => rgb(0x4f5265),
        // Darker than the panel, as a lighter chip would bring its key under 4.5:1.
        BgKey => rgb(0x33343f),
        BgMode => rgb(0x44507a),
        Accent => rgb(0xa2caff),
        Error => rgb(0xffb1a8),
        ErrorMark => rgb(0xff7a70),
        BgRegion => rgb(0x3f5375),
        BgEscape => rgb(0x6b452b),
        BgMatch => rgb(0x613f10),
        BgCurrent => rgb(0x005c4c),
        BgSelected => rgb(0x233670),
        FgMain => rgb(0xf3f3f6),
        FgPrompt => rgb(0xbfc7df),
        // A blue-green: a blue of the quiet text's hue is too near it at 4.5:1. Any lighter is no fainter.
        FgFaint => rgb(0x90c3ca),
        // A pale green: no buffer text is drawn in it.
        FgQuestion => rgb(0xc8f7c0),
        Escape => rgb(0xf4ba83),
        Warning => rgb(0xffdd6f),
        FieldOutline => rgb(0x6f86bd),
        Gold => rgb(0xffe490),
        Slate => rgb(0xb0badf),
        FgInfo => rgb(0xa8dcff),
        FgReview => rgb(0xd4bdfd),
        FgIdle | HeaderOrange => rgb(0xe3c0b4),
        BgDevice => DEVICE,
        FgDevice => ON_DEVICE,
        Teal => rgb(0x5fd7af),
        FgWhitespace => rgb(0xa3a7bd),
        BgTrailing => rgb(0x5d3a46),
        BgCurrentLine => rgb(0x4a4a52),
        BgOrgBlock => rgb(0x37373f),
        BgShown => rgb(0x5a4a72),
        BgFlash => rgb(0x603c6c),
        BgProvisional => rgb(0x1f5058),
        BgAsk => rgb(0x33302a),
        BgTell => rgb(0x2e3247),
        FgLineNumber => rgb(0xb0b3c4),
        FgLineNumberCurrent => rgb(0xf3f3f6),
        FgWrapMark => rgb(0x94cde6),
        FgMode => rgb(0xf3f3f6),
        FgModeInactive => rgb(0xb8bccc),
        BgModeInactive => rgb(0x35353f),
        Divider => rgb(0x8c8fa3),
        Shadow => rgba(0x08090e, 0.55),
        SynComment => rgb(0xf3f3f6),
        SynString => rgb(0xf3f3f6),
        SynKeyword => rgb(0xf3f3f6),
        SynType => rgb(0x8efede),
        SynFunction => rgb(0xf3f3f6),
        SynConstant => rgb(0xb0fdf4),
        SynMacro => rgb(0xf3f3f6),
        SynHeading => rgb(0xf3f3f6),
        SynLink => rgb(0x76fffb),
        SynEmphasis | FgReplyEmphasis => rgb(0xe2fb68),
        FgMark => rgb(0xb7b9c9),
        // As `dark`'s, a little lighter on the grey.
        FgJump => rgb(0x1a1a22),
        BgJump => rgb(0xff7ae0),
        FgJumpNext => rgb(0x1a1a22),
        BgJumpNext => rgb(0x5ee8d6),
        FgMenuKey => rgb(0x1a1a22),
        // Bands darker than the grey, so that its pale text keeps 7:1 on them.
        FgAdded => rgb(0xbff5cc),
        BgAdded => rgb(0x24392c),
        BgRefineAdded => rgb(0x2d5540),
        FgRemoved => rgb(0xffc4cb),
        BgRemoved => rgb(0x452630),
        BgRefineRemoved => rgb(0x6a2f3d),
        FgHunkHeader => rgb(0xb4dcff),
        FgFileHeader => rgb(0xffffff),
        BgHeader => rgb(0x2e3247),
        FgCommentPerson => rgb(0xbfe0ff),
        FgCommentAgent => rgb(0xffbcf0),
        BgCard => rgb(0x35303f),
        BgFiller => rgb(0x36363f),
        FgFiller => rgb(0x5c5c6a),
        BgChanged => rgb(0x3c2c16),
        BgAddedCurrent => rgb(0x2a5a38),
        BgRemovedCurrent => rgb(0x64183a),
        BgChangedCurrent => rgb(0x4e3600),
        FgStopped => rgb(0xffec9c),
        FgStoppedBreak => rgb(0xff7a70),
        BgSaid => rgb(0x2a2a31),
        FgBriefMark => rgb(0xe4c0ff),
        FgTool => rgb(0xffaade),
        FgShell => rgb(0xff8ed0),
        FgInlineCode => rgb(0xc4f2ff),
        FgRunning => rgb(0xa8f07c),
        FgIconRead => rgb(0xc4d4ff),
        FgIconWrite => rgb(0xb4ecb0),
        FgIconShell => rgb(0xe2c8ff),
        FgIconSearch => rgb(0x9eeadc),
        FgIconAgent => rgb(0xffe08a),
        FgIconWeb => rgb(0xa5e2ff),
        FgIconTask => rgb(0xffcb9c),
        FgIconOther => rgb(0xd8dbe6),
        Terminal(n) => terminal(&DUSK_TERMINAL, n),
        OrgLevel(n) => org_level(&DUSK_ORG_LEVELS, n),
        AgeFg(n) => age(&DUSK_AGES, n),
        AgeBg(_) => dusk(BgMain),
    }
}
