//! The faces a pane's parts are drawn in (ADR 0089). What highlighted text and each cell style
//! take is beside it, in highlights.rs.
//!
//! Must not depend on: `atlas`, `cells`, `grid`, `rows`, `scene`, `shape`, `text` or the
//! GPU.

/// What a piece of the screen means. The current theme gives it its colours (ADR 0089).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// Text, on the background behind everything else.
    Text,
    /// The label of an escape (`^M`, `\xFF`), not to be mistaken for text
    /// that reads the same.
    Escape,
    /// The label of a boxed code point (`U+202E`), and its box. Also a cluster
    /// the renderer shapes only in part, past its budget of characters.
    Boxed,
    /// The cursor box, and the glyphs on it.
    Cursor,
    /// The outline of a cursor other than the primary, dimmer than the cursor box, over
    /// glyphs as they are (ADR 0091). Only its background is drawn.
    SecondaryCursor,
    /// A modeline, and its text: the selected window's.
    Modeline,
    /// The modeline of a window that is not selected, and its text, dimmer (ADR 0112).
    ModelineInactive,
    /// The selected window's name in its header's pill, on [`Self::Modeline`]'s fill, in bold
    /// (ADR 0354).
    HeaderName,
    /// What is looked up in a window's header: the position and where the window belongs, faint
    /// (ADR 0354).
    HeaderFaint,
    /// The line between side by side windows, down the middle of its column (ADR 0112).
    Divider,
    /// A warning that must be seen, on whatever is behind it.
    Warning,
    /// Text an input method is composing, and its underline (ADR 0069). It is
    /// shaped apart from the text around it.
    Preedit,
    /// A float's text, on its own background (ADR 0072).
    Float,
    /// The one-pixel edge around every float's panel (ADR 0299), derived from each theme's
    /// fills.
    FloatEdge,
    /// What a prompt says before its answer, dim on the float's background.
    Prompt,
    /// What a question asks, in a colour no buffer text is drawn in (ADR 0089).
    Question,
    /// An input field in a float: the text's background, and its outline in the foreground
    /// (ADR 0075).
    Field,
    /// A key to press with no chip of its own, such as those on a float's edge, in the accent
    /// (ADR 0326).
    Key,
    /// The region between a mark and its cursor (ADR 0071). Only its background
    /// is drawn, behind the text, which keeps its own face.
    Region,
    /// The selected candidate's row in a float: its box's background, behind the text, which
    /// keeps its own faces (ADR 0076).
    CompletionSelected,
    /// What the input matched in a candidate.
    CompletionMatch,
    /// What is said of a candidate at the end of its row.
    CompletionAnnotation,
    /// A key sequence after a candidate, such as a command's binding.
    CompletionBinding,
    /// A completion's label, at the start of its answer's row, and a group's title in its list,
    /// quiet (ADR 0354).
    CompletionPrompt,
    /// What is faint in a list: its count, at the end of its answer's row (ADR 0354), and the
    /// binding and the fact of a row that is not selected (ADR 0076).
    CompletionCount,
    /// The selected candidate's name, in bold (ADR 0354).
    CompletionName,
    /// What the input matched in it, in bold too.
    CompletionNameMatch,
    /// An isearch match in view, drawn as the region is (ADR 0082).
    SearchMatch,
    /// The current isearch match, which stands out from the others.
    SearchCurrent,
    /// A whitespace mark: `»`, `□` or `·` (ADR 0097). Used by nothing else, so a mark is
    /// never taken for text that reads the same.
    Whitespace,
    /// Trailing whitespace's fill, behind the text.
    TrailingWhitespace,
    /// The band on the primary cursor's row, at the back of the fills.
    CurrentLine,
    /// The cursor flash after a large jump, over the fills, at a strength that fades.
    Flash,
    /// A line's number in the gutter (ADR 0097).
    LineNumber,
    /// The primary cursor's line's number, brighter than the others.
    LineNumberCurrent,
    /// The mark `↩` in the last column of a view row that continues (ADR 0100). Used by
    /// nothing else, so it is never taken for text that reads the same.
    WrapMark,
    /// Text that highlighting says is a comment (ADR 0111). A syntax face is a foreground on
    /// the text's background, and a glyph takes one only where it would be [`Face::Text`].
    SyntaxComment,
    /// A string or a character, with its escapes.
    SyntaxString,
    /// A keyword, or a label.
    SyntaxKeyword,
    /// A type, or a constructor.
    SyntaxType,
    /// A function or a method.
    SyntaxFunction,
    /// A constant, a number or a boolean.
    SyntaxConstant,
    /// A field, or a key in TOML.
    SyntaxProperty,
    /// A macro or an attribute.
    SyntaxMacro,
    /// A heading in Markdown, in the text's colour, drawn bold (ADR 0351).
    SyntaxHeading,
    /// Emphasis in Markdown, in the text's colour, drawn in italic (ADR 0351).
    SyntaxEmphasis,
    /// A link or a reference in Markdown.
    SyntaxLink,
    /// The marks of Markdown, fainter than any text that is read (ADR 0351).
    SyntaxMarkup,
    /// The first key of a jump's label (ADR 0116): a strong fill no other face uses, with its
    /// text at 7:1, so a label is never taken for an escape, a match or text.
    JumpLabel,
    /// The keys of a jump's label after its first, in a fill of their own, as strong.
    JumpLabelNext,
    /// A key that answers a question or a request, and its chip, filled with the accent
    /// (ADR 0326).
    MenuKey,
    /// The title of the key list after a prefix, on the panel, and the quiet words of a message.
    MenuTitle,
    /// A menu's notes, rules, `… N more`, the prefix argument and an unavailable head, dim on
    /// the panel.
    MenuNote,
    /// A line a review's diff puts in (ADR 0122): its text, and the band behind its row.
    DiffAdded,
    /// A line a review's diff takes out, and its band.
    DiffRemoved,
    /// The words that changed within an added line: a stronger band, behind the text.
    DiffRefineAdded,
    /// The words that changed within a removed line.
    DiffRefineRemoved,
    /// A hunk's header, on the headers' band.
    DiffHunkHeader,
    /// A file's header, and the band behind every header row.
    DiffFileHeader,
    /// The label of the person's comment, and the band behind every comment's rows.
    ReviewCommentPerson,
    /// The label of an agent's comment, in a hue of its own, on the comments' band.
    ReviewCommentAgent,
    /// What says a comment is outdated, dim.
    ReviewOutdated,
    /// A comment of the person's sent to the agent: its bar, label and text, dim on the
    /// comments' band (ADR 0122, step 12).
    ReviewSent,
    /// What says a hunk was accepted, rejected or viewed, on the headers' band (ADR 0122,
    /// step 5).
    ReviewDecided,
    /// The band behind a pane's filler rows, which hold nothing and line it up with the other
    /// pane (ADR 0122, step 11).
    DiffFiller,
    /// The band behind a changed line paired with a line of the other side (ADR 0199): the
    /// words refinement marks in it keep their sides' bands, over it.
    DiffChanged,
    /// The current hunk's bands in a review's two panes (ADR 0201): an added line's, a removed
    /// line's and a changed line's, stronger than the other hunks', which keep the bands above.
    /// Text keeps its syntax colours on them, held to 4.5:1 rather than 7:1.
    DiffAddedCurrent,
    DiffRemovedCurrent,
    DiffChangedCurrent,
    /// The current hunk's bar at the left edge of a review's two panes' gutters (ADR 0201),
    /// on the gutter's background.
    DiffCurrentMark,
    /// What needs the person (ADR 0131, as amended): a needs-input mark, in amber.
    SessionAlert,
    /// The modeline's `● REC` while a dictation records (ADR 0175), in a failed session's red.
    Dictation,
    /// The fill behind a dictation's text while Claude fixes it (ADR 0175, step 2): a faint
    /// tint of its own, behind the text, which keeps its colour.
    DictationProvisional,
    /// The ground of what waits for the person in a native session (ADR 0180, ADR 0353), apart
    /// from the text's and a float's.
    Request,
    /// A request's title on [`Face::Request`], and the bar at its card's left (ADR 0353), in
    /// attention's amber.
    RequestTitle,
    /// The ground of a notice, which waits for no answer (ADR 0393), apart from a request's.
    Tell,
    /// A notice's title on [`Face::Tell`], and the bar at its left, in the blue of a session that is done.
    TellTitle,
    /// The mark and the word of a notice that something failed, in an error's red, on the same ground.
    TellFailed,
    /// A waiting session's mark and name on the lit beat of its blink (ADR 0140, as amended):
    /// in the text's background colour, on a fill in the alert's amber, as inverse video.
    SessionAlertLit,
    /// A working session's mark, in green.
    SessionWorking,
    /// A done session's mark, in blue.
    SessionDone,
    /// A failed session's mark, and what went wrong, in red.
    SessionFailed,
    /// The mark of a session ready for review, in purple.
    SessionReview,
    /// An idle session's mark, in brown.
    SessionIdle,
    /// What `*Spaces*` says quietly: stopped marks, places, reasons, and the rows of sessions
    /// run outside oso.
    SessionQuiet,
    /// The name of the space in front in `*Spaces*` (ADR 0140): the accent, and bold.
    SessionFront,
    /// A space's name in `*Spaces*` (ADR 0140), as a heading.
    SessionSpace,
    /// A repository's name in `*Spaces*` (ADR 0140).
    SessionRepository,
    /// What the person said in a native session, and the band behind it (ADR 0165, ADR 0327).
    SessionPrompt,
    /// The mark before it, and the bar drawn in its place (ADR 0327): a fill in this face is a bar.
    SessionPromptMark,
    /// What an agent wrote to start a native session, or another session's message to it, open.
    SessionBrief,
    /// Who it is from, the mark before it and the bar in its place, as the person's, in a hue of
    /// its own.
    SessionBriefMark,
    /// A tool's name on a native session's row, in no colour a reply's text has.
    SessionTool,
    /// What is looked up and not read in a native session: what came of a call, a finished turn's line, and
    /// what its composer says under its text; and in `*Spaces*` an age and a plain count (ADR 0354).
    SessionFaint,
    /// Inline code in a reply, on the text's background.
    SessionCode,
    /// What stands for a bullet, a list's number, a quote or a rule in a reply.
    SessionBullet,
    /// The box rules of a table in a reply.
    SessionTable,
    /// A heading in a reply, in bold (ADR 0165, "The look: styles").
    SessionHeading,
    /// Strong text in a reply and a table's header, in bold.
    SessionStrong,
    /// Inline code in strong text or a heading, in bold.
    SessionStrongCode,
    /// Emphasis in a reply, in italic.
    SessionEmphasis,
    /// A link in a reply, underlined.
    SessionLink,
    /// What Claude thought, in italic.
    SessionThinking,
    /// The mark of a call or of thinking under way.
    SessionRunning,
    /// The icon of a tool that reads, as the 7 below.
    SessionIconRead,
    /// One that changes files.
    SessionIconWrite,
    /// One that runs commands.
    SessionIconShell,
    /// One that searches.
    SessionIconSearch,
    /// One that runs an agent.
    SessionIconAgent,
    /// One that reads the web.
    SessionIconWeb,
    /// One that keeps tasks.
    SessionIconTask,
    /// Any other.
    SessionIconOther,
    /// The band behind a space's row and the pane's other sections' (ADR 0140): a fill.
    SessionHeader,
    /// The faint band behind the front worktree's rows (ADR 0140): a fill.
    SessionFrontTint,
    /// The band behind the row of the session the tree's window shows (ADR 0140), clearer
    /// than the front worktree's tint: a fill.
    SessionShown,
    /// The band of the row at point while `*Spaces*` is selected (ADR 0140): a fill.
    SessionPoint,
    /// The bar in the first cell of that row, a fill in an accent.
    SessionPointBar,
    /// A directory listing's header, its path (ADR 0134), as a heading.
    DiredHeader,
    /// A directory's name in a listing.
    DiredDirectory,
    /// A link's name in a listing.
    DiredSymlink,
    /// The name of a link that leads nowhere, in red.
    DiredBrokenSymlink,
    /// The name of a file someone may run, in green.
    DiredExecutable,
    /// The name of a pipe, a socket or a device.
    DiredSpecial,
    /// A row's mode, owner, size and time, dim.
    DiredDetails,
    /// A row's mark, `*`.
    DiredMark,
    /// The name of a marked row.
    DiredMarked,
    /// A row's deletion flag, `D`, and its name.
    DiredFlagged,
    /// A git status section's heading (ADR 0127), in bold (ADR 0354).
    GitSectionHeading,
    /// The branch checked out in a git status, in bold (ADR 0354).
    GitBranchHead,
    /// A local branch's name in a git status.
    GitBranchLocal,
    /// A remote branch's name in a git status, such as its upstream.
    GitBranchRemote,
    /// A commit's short id, faint (ADR 0354).
    GitHash,
    /// What a git status says quietly, dim: counts, notes and marks.
    GitDetail,
    /// What a commit's message holds past its line's length, in the warning's colour.
    GitCommitOverlong,
    /// A graph's lanes (ADR 0127, step 4), each in a colour of its own, in turn.
    GitLane0,
    GitLane1,
    GitLane2,
    GitLane3,
    GitLane4,
    GitLane5,
    GitLane6,
    GitLane7,
    /// A tag's name on a graph's row.
    GitTag,
    /// What a graph's filter matched, and each filter's value in its heading (step 4c).
    GitMatch,
    /// An annotation's lines by their commit's age, newest first (ADR 0209): a dark theme's
    /// text in its age's colour, a light one's row filled with it, as Emacs's `vc-annotate`.
    GitAge0,
    GitAge1,
    GitAge2,
    GitAge3,
    GitAge4,
    GitAge5,
    GitAge6,
    GitAge7,
    GitAge8,
    GitAge9,
    GitAge10,
    GitAge11,
    GitAge12,
    GitAge13,
    GitAge14,
    GitAge15,
    GitAge16,
    GitAge17,
    /// An annotation's line no commit has yet, in magenta, which no age takes.
    GitUncommitted,
    /// A sample's `AC` in `*jejeje*`, and "All N tests passed!" (ADR 0191).
    JejejeAc,
    /// A sample's `WA`, and "N / M passed".
    JejejeWa,
    /// A sample's `TLE`.
    JejejeTle,
    /// A sample's `RE`.
    JejejeRe,
    /// A sample's `SKIP`.
    JejejeSkip,
    /// What `*jejeje*` says quietly: oso's lines, and a wrong answer's labels.
    JejejeDetail,
    /// The used part of a plan limit's bar in `*usage*`, and its percent (ADR 0208).
    UsageBar,
    /// A limit past 70% used, or one the CLI calls a warning.
    UsageWarning,
    /// A limit past 90% used, or one the CLI calls critical.
    UsageCritical,
    /// An error a language server reports (ADR 0138): the wavy line under its range, its
    /// line's sign in the gutter and the modeline's `E2`, each in this face's foreground.
    DiagnosticError,
    /// A warning, as an error is drawn.
    DiagnosticWarning,
    /// Information, as an error is drawn. A hint is drawn in none of these.
    DiagnosticInfo,
    /// Today in a date prompt's calendar (ADR 0193).
    CalendarToday,
    /// The prompt's default in its calendar, the day nothing typed gives.
    CalendarDefault,
    /// The day the calendar selects, the one `RET` gives: its background behind the day's
    /// number, which wins over today's and the default's colours.
    CalendarSelected,
    /// A terminal's colour 0, black (ADR 0120): one colour, its foreground, which a cell takes
    /// for its text or its background. A theme gives the 16 colours that suit it.
    TerminalColor0,
    /// A terminal's colour 1, red.
    TerminalColor1,
    /// A terminal's colour 2, green.
    TerminalColor2,
    /// A terminal's colour 3, yellow.
    TerminalColor3,
    /// A terminal's colour 4, blue.
    TerminalColor4,
    /// A terminal's colour 5, magenta.
    TerminalColor5,
    /// A terminal's colour 6, cyan.
    TerminalColor6,
    /// A terminal's colour 7, white.
    TerminalColor7,
    /// A terminal's colour 8, bright black.
    TerminalColor8,
    /// A terminal's colour 9, bright red.
    TerminalColor9,
    /// A terminal's colour 10, bright green.
    TerminalColor10,
    /// A terminal's colour 11, bright yellow.
    TerminalColor11,
    /// A terminal's colour 12, bright blue.
    TerminalColor12,
    /// A terminal's colour 13, bright magenta.
    TerminalColor13,
    /// A terminal's colour 14, bright cyan.
    TerminalColor14,
    /// A terminal's colour 15, bright white.
    TerminalColor15,
    /// An Org heading's title at level 1, in bold, and every eighth level below it (ADR 0228).
    OrgHeading1,
    /// An Org heading's title at level 2, and every eighth below it.
    OrgHeading2,
    /// At level 3.
    OrgHeading3,
    /// At level 4.
    OrgHeading4,
    /// At level 5.
    OrgHeading5,
    /// At level 6.
    OrgHeading6,
    /// At level 7.
    OrgHeading7,
    /// At level 8.
    OrgHeading8,
    /// What Org says of its text, dim: `#+KEY:` lines, block and drawer lines, and the
    /// markers, stars, brackets and link targets around its text.
    OrgMeta,
    /// An Org document's title, the value of `#+title:`.
    OrgTitle,
    /// A property's key in an Org drawer.
    OrgProperty,
    /// Org's `=verbatim=` text.
    OrgVerbatim,
    /// Org's `~code~` text.
    OrgCode,
    /// Org's strong text, in bold.
    OrgStrong,
    /// Org's emphasis, in italic.
    OrgEmphasis,
    /// Org's underlined text, underlined.
    OrgUnderline,
    /// Org's struck text, in the text's colour with a line through it.
    OrgStrike,
    /// An Org list item's bullet.
    OrgBullet,
    /// An Org table's row.
    OrgTable,
    /// An Org heading's `TODO`, in bold.
    OrgTodo,
    /// An Org heading's `DONE`, dim.
    OrgDone,
    /// An Org heading's tags, dim.
    OrgTag,
    /// An Org timestamp.
    OrgDate,
    /// An Org list item's checkbox.
    OrgCheckbox,
    /// The band behind an Org src, example or export block, from its first line to its last
    /// (ADR 0228, step 13), as Org's `org-block` with `:extend t`: a fill, under the current
    /// line's band, on which text keeps its syntax faces.
    OrgBlock,
    /// A fold's placeholder, such as Org's ` ▼`, drawn in place of the text it hides
    /// (ADR 0229): dim, as Org's `org-ellipsis`, and never in a face of the buffer's
    /// highlights, so that it is not taken for text.
    FoldPlaceholder,
    /// An inlay hint, text a language server gave that is not in the buffer (ADR 0369): as quiet as
    /// a fold's placeholder, and italic.
    InlayHint,
    /// An echo area's line that says something failed, and the mark before it (ADR 0301):
    /// the diagnostics' red, on the text's background.
    EchoError,
    /// A breakpoint's dot in the gutter (ADR 0371): its foreground, a failed message's red.
    Breakpoint,
    /// The band of the line where a program under the debugger stands (ADR 0371): a review's current
    /// changed hunk's, on which text keeps its syntax faces.
    StoppedLine,
    /// The arrow at that line, in yellow.
    StoppedArrow,
    /// The arrow where that line has a breakpoint: in red, far from the other in lightness too, so that
    /// the two are told apart without their hue.
    StoppedArrowBreak,
    /// The band of the line of a caller that the person went up to, and of its row in `*debug*` (ADR
    /// 0371): the neutral behind the person's words in a native session.
    CallerLine,
    /// An entry of the key list after a prefix key that is itself a prefix or opens a menu, on
    /// a list's surface (ADR 0117). Its other words have a menu's faces.
    KeyListPrefix,
    /// A key in the key list after a prefix, a menu's key, the `[x]` of a menu's switch that is on,
    /// and the key a review's header names: the accent, and bold, on no chip (ADR 0326, as amended).
    KeyListKey,
    /// A group's name in the key list, and a menu's title and its columns': the text's colour, and
    /// bold.
    KeyListGroup,
    /// A card's edge, a tiled window's but the one in use's (ADR 0298): its foreground, the
    /// text's background mixed 15% toward the text's colour, is decoration with no floor.
    PaneEdge,
    /// The colours of the icons that say what a thing is (ADR 0355), a hue each, so that kinds are
    /// told apart before a name is read. Used by icons alone, never by text.
    IconRed,
    /// The same, orange.
    IconOrange,
    /// The same, yellow.
    IconYellow,
    /// The same, green.
    IconGreen,
    /// The same, cyan.
    IconCyan,
    /// The same, sky.
    IconSky,
    /// The same, blue.
    IconBlue,
    /// The same, magenta.
    IconMagenta,
    /// [`Face::IconOrange`] before the name of the selected window's header, on its pill, which is a
    /// lighter fill than any that a list has.
    HeaderIconOrange,
    /// The edge of the card in use (ADR 0298), and of a float the keys go to: its foreground, the
    /// accent, at 4.5:1 on the text's background (ADR 0326). Drawn wider than any other edge.
    PaneEdgeFocused,
    /// A shell command in a session's composer (ADR 0374): its float's edge while the keys go to it,
    /// its `!` and the word in the row under it.
    ComposerShell,
    /// A place in a file that a run's output names (ADR 0361): in the informing blue, underlined.
    RunPlace,
    /// A header's pill and its name while what is typed goes to the device its window shows (ADR
    /// 0357): dark on the orange of the ring around the device, in every theme.
    HeaderDevice,
}

#[cfg(test)]
mod tests {
    use oso_core::display_map::CellStyle;

    use super::*;

    #[test]
    fn a_label_keeps_its_face_inside_text_of_another() {
        assert_eq!(Face::Cursor.of_run(CellStyle::Text), Face::Cursor);
        assert_eq!(Face::Cursor.of_run(CellStyle::Escape), Face::Escape);
        assert_eq!(Face::Cursor.of_run(CellStyle::Boxed), Face::Boxed);
    }
}
