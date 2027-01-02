//! The face map the built-in themes share (ADR 0027, ADR 0089): each face's foreground and
//! background by name. The order a theme keeps its table in is [`super::order`]'s.
//!
//! Must not depend on: `atlas`, `grid`, `rows`, `scene`, `shape`, `text` or the GPU.

use super::palettes::Name;
use crate::pane::Face;

/// The face map the themes share: each face's foreground and background, by name.
#[expect(
    clippy::too_many_lines,
    reason = "one arm for each face, as `order::index` has"
)]
pub(super) fn faces(face: Face) -> (Name, Name) {
    use Name::*;
    match face {
        Face::Text => (FgMain, BgMain),
        Face::Escape => (Escape, BgMain),
        Face::Boxed => (Escape, BgEscape),
        // The glyphs on the cursor take the background's colour, on a box of the text's.
        Face::Cursor => (BgMain, FgMain),
        Face::Modeline | Face::HeaderName => (FgMode, BgMode),
        Face::HeaderDevice => (FgDevice, BgDevice),
        Face::Warning => (Warning, BgMain),
        Face::Preedit => (FgMain, FgMain),
        Face::Float => (FgMain, BgFloat),
        // Derived from the fills when the theme is resolved (ADR 0299).
        Face::FloatEdge => (BgFloat, BgFloat),
        Face::Prompt => (FgPrompt, BgFloat),
        Face::Question => (FgQuestion, BgFloat),
        Face::Field => (FieldOutline, BgMain),
        Face::Key => (Accent, BgKey),
        Face::Region => (FgMain, BgRegion),
        // A completion's float is filled with the text's background (ADR 0076).
        Face::CompletionSelected => (FgMain, BgSelected),
        Face::CompletionMatch | Face::CompletionNameMatch => (Gold, BgMain),
        Face::CompletionAnnotation => (Slate, BgMain),
        Face::CompletionBinding => (Accent, BgMain),
        Face::CompletionPrompt => (Slate, BgMain),
        Face::SearchMatch => (FgMain, BgMatch),
        Face::SearchCurrent => (FgMain, BgCurrent),
        // An outline in the prompt's dim colour, drawn as a fill (ADR 0091).
        Face::SecondaryCursor => (FgMain, FgPrompt),
        Face::Whitespace => (FgWhitespace, BgMain),
        Face::TrailingWhitespace => (FgMain, BgTrailing),
        Face::CurrentLine => (FgMain, BgCurrentLine),
        Face::Flash => (FgMain, BgFlash),
        Face::LineNumber => (FgLineNumber, BgMain),
        Face::LineNumberCurrent => (FgLineNumberCurrent, BgMain),
        Face::WrapMark => (FgWrapMark, BgMain),
        Face::ModelineInactive => (FgModeInactive, BgModeInactive),
        Face::HeaderFaint | Face::CompletionCount => (FgFaint, BgMain),
        Face::CompletionName => (FgMain, BgMain),
        // A line, drawn as a fill.
        Face::Divider => (Divider, Divider),
        // A foreground only: the text's background is behind it (ADR 0111).
        Face::SyntaxComment => (SynComment, BgMain),
        Face::SyntaxString => (SynString, BgMain),
        Face::SyntaxKeyword => (SynKeyword, BgMain),
        Face::SyntaxType => (SynType, BgMain),
        Face::SyntaxFunction => (SynFunction, BgMain),
        Face::SyntaxConstant => (SynConstant, BgMain),
        // Fields are drawn as text.
        Face::SyntaxProperty => (FgMain, BgMain),
        Face::SyntaxMacro => (SynMacro, BgMain),
        // Told by their weight and slant, not by a colour (ADR 0351).
        Face::SyntaxHeading | Face::SyntaxEmphasis => (FgMain, BgMain),
        Face::SyntaxLink => (SynLink, BgMain),
        Face::SyntaxMarkup => (FgMark, BgMain),
        // Drawn over the text, each in a fill of its own (ADR 0116).
        Face::JumpLabel => (FgJump, BgJump),
        Face::JumpLabelNext => (FgJumpNext, BgJumpNext),
        // A menu's float is a completion's panel, on the text's background (ADR 0117).
        // A key that answers a question or a request is on a filled chip (ADR 0326).
        Face::MenuKey => (FgMenuKey, Accent),
        Face::MenuTitle => (FgPrompt, BgMain),
        Face::MenuNote => (Slate, BgMain),
        // A review's rows (ADR 0122): each text face on its band, which the window fills behind
        // the rows in view. The refined words' bands are fills only, behind their line's text.
        Face::DiffAdded => (FgAdded, BgAdded),
        Face::DiffRemoved => (FgRemoved, BgRemoved),
        Face::DiffRefineAdded => (FgAdded, BgRefineAdded),
        Face::DiffRefineRemoved => (FgRemoved, BgRefineRemoved),
        Face::DiffHunkHeader => (FgHunkHeader, BgHeader),
        Face::DiffFileHeader => (FgFileHeader, BgHeader),
        Face::ReviewCommentPerson => (FgCommentPerson, BgCard),
        Face::ReviewCommentAgent => (FgCommentAgent, BgCard),
        Face::ReviewOutdated => (Slate, BgCard),
        // A pane's filler rows hold no text: a band, faint beside the text's background, and a
        // shade over it, fainter still (ADR 0199).
        Face::DiffFiller => (FgFiller, BgFiller),
        // A changed line paired across the sides (ADR 0199): a band only, in a hue of its own.
        Face::DiffChanged => (FgMain, BgChanged),
        // The current hunk's, stronger, in a review's two panes (ADR 0201).
        Face::DiffAddedCurrent => (FgMain, BgAddedCurrent),
        Face::DiffRemovedCurrent => (FgMain, BgRemovedCurrent),
        Face::DiffChangedCurrent => (FgMain, BgChangedCurrent),
        Face::DiffCurrentMark => (Accent, BgMain),
        // One colour each, on the text's background (ADR 0120).
        Face::TerminalColor0 => (Terminal(0), BgMain),
        Face::TerminalColor1 => (Terminal(1), BgMain),
        Face::TerminalColor2 => (Terminal(2), BgMain),
        Face::TerminalColor3 => (Terminal(3), BgMain),
        Face::TerminalColor4 => (Terminal(4), BgMain),
        Face::TerminalColor5 => (Terminal(5), BgMain),
        Face::TerminalColor6 => (Terminal(6), BgMain),
        Face::TerminalColor7 => (Terminal(7), BgMain),
        Face::TerminalColor8 => (Terminal(8), BgMain),
        Face::TerminalColor9 => (Terminal(9), BgMain),
        Face::TerminalColor10 => (Terminal(10), BgMain),
        Face::TerminalColor11 => (Terminal(11), BgMain),
        Face::TerminalColor12 => (Terminal(12), BgMain),
        Face::TerminalColor13 => (Terminal(13), BgMain),
        Face::TerminalColor14 => (Terminal(14), BgMain),
        Face::TerminalColor15 => (Terminal(15), BgMain),
        Face::SessionAlert
        | Face::SessionWorking
        | Face::SessionDone
        | Face::SessionFailed
        | Face::SessionReview
        | Face::SessionIdle
        | Face::SessionQuiet => (session(face), BgMain),
        // The space in front, by its name (ADR 0326, as amended).
        Face::SessionFront => (Accent, BgMain),
        // The spaces pane's levels (ADR 0140): a space's name as a heading, a repository's in a
        // terminal's blue as a listing's directories; a space's row on a review's header band,
        // the front worktree's on the current line's, the session shown's on a purple of its own, and
        // the row at point, while the pane is
        // selected, on a selected candidate's, with a bar in an accent in its first cell.
        Face::SessionSpace => (SynHeading, BgMain),
        Face::SessionRepository => (Terminal(12), BgMain),
        Face::SessionHeader => (FgMain, BgHeader),
        Face::SessionFrontTint => (FgMain, BgCurrentLine),
        // The session shown's row: a band in the hue of the front's name, clearer than the
        // tint and apart from point's blue.
        Face::SessionShown => (FgMain, BgShown),
        Face::SessionPoint => (FgMain, BgSelected),
        Face::SessionPointBar => (Accent, Accent),
        // A waiting row's mark and name on the lit beat of its blink (ADR 0140, as amended):
        // inverse video of the alert's amber, the text's background on a fill of it.
        Face::SessionAlertLit => (BgMain, Warning),
        // The modeline's `● REC` (ADR 0175) in a failed session's red, so that the person sees
        // the microphone is on.
        Face::Dictation => (Terminal(9), BgMain),
        // A dictation's text while Claude fixes it (step 2): a fill no other face uses.
        Face::DictationProvisional => (FgMain, BgProvisional),
        // A permission card (ADR 0180), in amber as a warning is, apart from every other dock.
        Face::Request => (FgMain, BgAsk),
        // A request's (ADR 0353): on the card's background, with no band.
        Face::RequestTitle => (Warning, BgAsk),
        // A notice (ADR 0393): a request's form, in the blue of a session that is done.
        Face::Tell => (FgMain, BgTell),
        Face::TellTitle => (FgInfo, BgTell),
        Face::TellFailed => (Error, BgTell),
        // A native session's rows (ADR 0165): the person's words on a neutral band, and the bar
        // beside them in the text's colour (ADR 0327); a tool's name and a running mark in hues no
        // reply's text has; a badge on a chip of its own.
        Face::SessionPrompt => (FgMain, BgSaid),
        Face::SessionPromptMark => (FgMain, BgSaid),
        // An agent's, its bar and who it is from in a violet.
        Face::SessionBrief => (FgMain, BgMain),
        Face::SessionBriefMark => (FgBriefMark, BgMain),
        Face::SessionTool => (FgTool, BgMain),
        Face::SessionFaint => (FgFaint, BgMain),
        Face::SessionCode => (FgInlineCode, BgMain),
        Face::SessionBullet => (FgMark, BgMain),
        // A grid's lines, as quiet as a gutter's numbers.
        Face::SessionTable => (FgLineNumber, BgMain),
        // A reply's styles (ADR 0165): bold text is in the text's colour, and so is emphasis but
        // where no font slants it (ADR 0351).
        Face::SessionHeading | Face::SessionStrong => (FgMain, BgMain),
        Face::SessionStrongCode => (FgInlineCode, BgMain),
        Face::SessionEmphasis => (FgReplyEmphasis, BgMain),
        Face::SessionLink => (SynLink, BgMain),
        Face::RunPlace => (FgInfo, BgMain),
        // Org's text (ADR 0228): oso's palettes in Org's shapes. Each heading level in a hue of
        // its own, the first in the text's colour; its marks and bullets as faint as Markdown's,
        // and its code as a reply's (ADR 0351); a heading's DONE and tags quiet, in a prompt's
        // colour; the rest in the syntax colours, bold, italic and underlined text as a reply's.
        Face::OrgHeading1 => (FgMain, BgMain),
        Face::OrgHeading2 => (OrgLevel(2), BgMain),
        Face::OrgHeading3 => (OrgLevel(3), BgMain),
        Face::OrgHeading4 => (OrgLevel(4), BgMain),
        Face::OrgHeading5 => (OrgLevel(5), BgMain),
        Face::OrgHeading6 => (OrgLevel(6), BgMain),
        Face::OrgHeading7 => (OrgLevel(7), BgMain),
        Face::OrgHeading8 => (OrgLevel(8), BgMain),
        Face::OrgMeta | Face::OrgBullet => (FgMark, BgMain),
        Face::OrgTitle => (SynConstant, BgMain),
        Face::OrgProperty => (SynComment, BgMain),
        Face::OrgVerbatim | Face::OrgCode => (FgInlineCode, BgMain),
        Face::OrgStrong => (FgMain, BgMain),
        Face::OrgEmphasis => (SynEmphasis, BgMain),
        Face::OrgUnderline => (FgMain, BgMain),
        Face::OrgStrike => (FgMain, BgMain),
        Face::OrgTable => (SynString, BgMain),
        Face::OrgTodo => (SynHeading, BgMain),
        Face::OrgDone => (FgPrompt, BgMain),
        Face::OrgTag => (FgPrompt, BgMain),
        Face::OrgDate => (SynFunction, BgMain),
        Face::OrgCheckbox => (SynLink, BgMain),
        Face::OrgBlock => (FgMain, BgOrgBlock),
        // Dim, as Org's quiet labels (ADR 0229).
        Face::FoldPlaceholder => (FgPrompt, BgMain),
        // As dim, and italic (ADR 0369).
        Face::InlayHint => (FgPrompt, BgMain),
        Face::SessionThinking => (FgPrompt, BgMain),
        Face::SessionRunning => (FgRunning, BgMain),
        Face::SessionIconRead => (FgIconRead, BgMain),
        Face::SessionIconWrite => (FgIconWrite, BgMain),
        Face::SessionIconShell => (FgIconShell, BgMain),
        Face::SessionIconSearch => (FgIconSearch, BgMain),
        Face::SessionIconAgent => (FgIconAgent, BgMain),
        Face::SessionIconWeb => (FgIconWeb, BgMain),
        Face::SessionIconTask => (FgIconTask, BgMain),
        Face::SessionIconOther => (FgIconOther, BgMain),
        // A listing's names in a terminal's colours as `ls --color` gives them, which every
        // theme has apart from its text, even one with few syntax colours; its header as a
        // heading and its details as quiet as a session's (ADR 0134).
        Face::DiredHeader => (SynHeading, BgMain),
        Face::DiredDirectory => (Terminal(12), BgMain),
        Face::DiredSymlink => (Terminal(14), BgMain),
        Face::DiredBrokenSymlink => (Error, BgMain),
        Face::DiredExecutable => (Terminal(10), BgMain),
        Face::DiredSpecial => (Terminal(11), BgMain),
        Face::DiredDetails => (FgPrompt, BgMain),
        // A mark and a marked name in the warning's colour, as dired's marks stand out.
        Face::DiredMark | Face::DiredMarked => (Warning, BgMain),
        // A flag and a flagged name in a terminal's red, as dired's are in its error colour.
        Face::DiredFlagged => (Terminal(9), BgMain),
        // A git status's headings in the text's colour, its branches in a terminal's blue and green,
        // its counts quiet and its ids faint (ADR 0127, ADR 0354).
        Face::GitSectionHeading => (FgMain, BgMain),
        Face::GitBranchHead | Face::GitBranchLocal => (Terminal(12), BgMain),
        Face::GitBranchRemote => (Terminal(10), BgMain),
        Face::GitHash => (FgFaint, BgMain),
        Face::GitDetail => (FgPrompt, BgMain),
        // What a commit's line holds past its length, as magit's overlong summary, in the
        // warning's colour.
        Face::GitCommitOverlong => (Warning, BgMain),
        // A graph's lanes in a terminal's bright colours, which every theme has apart from its
        // text, as `git log --graph --color` draws them, then the warning's and the info's; a tag
        // in gold, as magit's, the completion match's colour, which each theme makes dark enough
        // on its own background, a light one's a deep amber (step 4).
        Face::GitLane0 => (Terminal(12), BgMain),
        Face::GitLane1 => (Terminal(10), BgMain),
        Face::GitLane2 => (Terminal(13), BgMain),
        Face::GitLane3 => (Terminal(14), BgMain),
        Face::GitLane4 => (Terminal(11), BgMain),
        Face::GitLane5 => (Terminal(9), BgMain),
        Face::GitLane6 => (Warning, BgMain),
        Face::GitLane7 => (FgInfo, BgMain),
        Face::GitTag => (Gold, BgMain),
        // What a graph's filter matched in gold, as what a completion matched (step 4c).
        Face::GitMatch => (Gold, BgMain),
        // An annotation's ages as Emacs's `vc-annotate` draws them, red the newest to blue the
        // oldest, magenta what no commit has: in a dark theme the text's colour, its fill the
        // background, and in a light one the text's own colour on a pale fill of the row
        // (ADR 0209).
        Face::GitAge0 => (AgeFg(0), AgeBg(0)),
        Face::GitAge1 => (AgeFg(1), AgeBg(1)),
        Face::GitAge2 => (AgeFg(2), AgeBg(2)),
        Face::GitAge3 => (AgeFg(3), AgeBg(3)),
        Face::GitAge4 => (AgeFg(4), AgeBg(4)),
        Face::GitAge5 => (AgeFg(5), AgeBg(5)),
        Face::GitAge6 => (AgeFg(6), AgeBg(6)),
        Face::GitAge7 => (AgeFg(7), AgeBg(7)),
        Face::GitAge8 => (AgeFg(8), AgeBg(8)),
        Face::GitAge9 => (AgeFg(9), AgeBg(9)),
        Face::GitAge10 => (AgeFg(10), AgeBg(10)),
        Face::GitAge11 => (AgeFg(11), AgeBg(11)),
        Face::GitAge12 => (AgeFg(12), AgeBg(12)),
        Face::GitAge13 => (AgeFg(13), AgeBg(13)),
        Face::GitAge14 => (AgeFg(14), AgeBg(14)),
        Face::GitAge15 => (AgeFg(15), AgeBg(15)),
        Face::GitAge16 => (AgeFg(16), AgeBg(16)),
        Face::GitAge17 => (AgeFg(17), AgeBg(17)),
        Face::GitUncommitted => (AgeFg(18), AgeBg(18)),
        // A test's verdicts in a terminal's bright colours, which every theme has apart from its
        // text, as jejeje.el draws them: AC green, WA red, TLE yellow, RE magenta; a skip and
        // oso's own lines quiet (ADR 0191).
        Face::JejejeAc => (Terminal(10), BgMain),
        Face::JejejeWa => (Terminal(9), BgMain),
        Face::JejejeTle => (Terminal(11), BgMain),
        Face::JejejeRe => (Terminal(13), BgMain),
        Face::JejejeSkip | Face::JejejeDetail => (FgPrompt, BgMain),
        // A plan limit's bar in `*usage*` (ADR 0208), as ecc draws it: green while there is room,
        // in a terminal's bright colour, which every theme has apart from its text, the warning's
        // amber past 70%, and the error's red past 90%.
        Face::UsageBar => (Terminal(10), BgMain),
        Face::UsageWarning => (Warning, BgMain),
        Face::UsageCritical => (Error, BgMain),
        // Dim, as an outdated comment's note, on the comments' band (ADR 0122, step 12).
        Face::ReviewSent => (Slate, BgCard),
        Face::ReviewDecided => (Teal, BgHeader),
        // A language server's diagnostics (ADR 0138): a wavy line, a sign and a count, each in
        // the foreground, in red, amber and blue, as Flymake and VS Code draw them. A
        // warning's is the warning face's amber.
        Face::DiagnosticError => (Error, BgMain),
        Face::DiagnosticWarning => (Warning, BgMain),
        Face::DiagnosticInfo => (FgInfo, BgMain),
        // A failed message's mark and its toast's edge, in a fuller red than words (ADR 0301).
        Face::EchoError | Face::Breakpoint => (ErrorMark, BgMain),
        // Where a program under the debugger stands (ADR 0371).
        Face::StoppedLine => (FgMain, BgChangedCurrent),
        Face::StoppedArrow => (FgStopped, BgMain),
        Face::StoppedArrowBreak => (FgStoppedBreak, BgMain),
        Face::CallerLine => (FgMain, BgSaid),
        // The key list's rows, and a menu's keys and titles, are on a list's surface (ADR 0117, ADR 0299).
        Face::KeyListPrefix | Face::KeyListKey => (Accent, BgFloat),
        Face::KeyListGroup => (FgMain, BgFloat),
        // A card's edge (ADR 0298), on the text's background: its foreground is derived from the
        // theme's colours in `edges.rs`, this stands for it in nothing drawn. The one in use's is
        // the accent (ADR 0326).
        Face::PaneEdge => (FgMain, BgMain),
        Face::PaneEdgeFocused => (Accent, BgMain),
        Face::ComposerShell => (FgShell, BgMain),
        // The icons' hues (ADR 0355): a terminal's bright colours, which every theme has apart from
        // its text, and an orange and a sky blue that it has for a session's states.
        Face::IconRed => (Terminal(9), BgMain),
        Face::IconOrange => (FgIdle, BgMain),
        Face::HeaderIconOrange => (HeaderOrange, BgMain),
        Face::IconYellow => (Terminal(11), BgMain),
        Face::IconGreen => (Terminal(10), BgMain),
        Face::IconCyan => (Terminal(14), BgMain),
        Face::IconSky => (FgInfo, BgMain),
        Face::IconBlue => (Terminal(12), BgMain),
        Face::IconMagenta => (Terminal(13), BgMain),
        // A date prompt's calendar (ADR 0193), on the completion float's background, the
        // text's: today in the info's blue and the default in the warning's amber, which no other
        // part of it uses, and the selected day on a candidate's bar, as a list's selected row.
        Face::CalendarToday => (FgInfo, BgMain),
        Face::CalendarDefault => (Warning, BgMain),
        Face::CalendarSelected => (FgMain, BgSelected),
    }
}

/// A session's state's colour (ADR 0131, as amended), by what it means: amber for what needs
/// the person, green for work under way, red for a failure, purple for work to review, blue for
/// work done, brown for an idle session, and quiet in a prompt's dim colour, each on the text's
/// background.
fn session(face: Face) -> Name {
    match face {
        Face::SessionAlert => Name::Warning,
        Face::SessionWorking => Name::Terminal(10),
        Face::SessionDone => Name::FgInfo,
        Face::SessionFailed => Name::Error,
        Face::SessionReview => Name::FgReview,
        Face::SessionIdle => Name::FgIdle,
        _ => Name::FgPrompt,
    }
}
