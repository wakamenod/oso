//! The face each kind of highlighted text and each display cell style is drawn in: the map
//! from what `oso-core` marks to the renderer's faces (ADR 0061, ADR 0111).
//!
//! Must not depend on: `atlas`, `cells`, `grid`, `rows`, `scene`, `shape`, `text` or the
//! GPU, as the rest of the pane's types.

use oso_core::display_map::CellStyle;
use oso_core::syntax::Highlight;

use super::Face;

impl Face {
    /// The face of a terminal's color `n`, of its 16, in a terminal's copy (ADR 0203): the
    /// number taken within the 16.
    fn terminal_color(n: u8) -> Self {
        match n % 16 {
            0 => Self::TerminalColor0,
            1 => Self::TerminalColor1,
            2 => Self::TerminalColor2,
            3 => Self::TerminalColor3,
            4 => Self::TerminalColor4,
            5 => Self::TerminalColor5,
            6 => Self::TerminalColor6,
            7 => Self::TerminalColor7,
            8 => Self::TerminalColor8,
            9 => Self::TerminalColor9,
            10 => Self::TerminalColor10,
            11 => Self::TerminalColor11,
            12 => Self::TerminalColor12,
            13 => Self::TerminalColor13,
            14 => Self::TerminalColor14,
            _ => Self::TerminalColor15,
        }
    }

    /// The face of an Org heading's title at `level` (ADR 0228): the eight levels repeat below
    /// the eighth, and a level of 0, which no heading has, is taken as the first.
    fn org_heading(level: u8) -> Self {
        match level.saturating_sub(1) % 8 {
            0 => Self::OrgHeading1,
            1 => Self::OrgHeading2,
            2 => Self::OrgHeading3,
            3 => Self::OrgHeading4,
            4 => Self::OrgHeading5,
            5 => Self::OrgHeading6,
            6 => Self::OrgHeading7,
            _ => Self::OrgHeading8,
        }
    }

    /// The face text that is `highlight` is drawn in (ADR 0111).
    #[expect(clippy::too_many_lines, reason = "one line a class")]
    pub fn of_highlight(highlight: Highlight) -> Self {
        match highlight {
            Highlight::Terminal(n) => Self::terminal_color(n),
            Highlight::OrgHeading(level) => Self::org_heading(level),
            Highlight::OrgMeta => Self::OrgMeta,
            Highlight::OrgTitle => Self::OrgTitle,
            Highlight::OrgProperty => Self::OrgProperty,
            Highlight::Verbatim => Self::OrgVerbatim,
            Highlight::Code => Self::OrgCode,
            Highlight::Strong => Self::OrgStrong,
            Highlight::Emphasis => Self::OrgEmphasis,
            Highlight::Underline => Self::OrgUnderline,
            Highlight::Strike => Self::OrgStrike,
            Highlight::Bullet => Self::OrgBullet,
            Highlight::Table => Self::OrgTable,
            Highlight::Todo => Self::OrgTodo,
            Highlight::Done => Self::OrgDone,
            Highlight::Tag => Self::OrgTag,
            Highlight::Date => Self::OrgDate,
            Highlight::Checkbox => Self::OrgCheckbox,
            // Inside spans of emphasis, in its own colour; their looks are the look's (ADR 0228).
            Highlight::OrgNested { class, .. } => Self::of_highlight(class.alone()),
            Highlight::Comment => Self::SyntaxComment,
            Highlight::String => Self::SyntaxString,
            Highlight::Keyword => Self::SyntaxKeyword,
            Highlight::Type => Self::SyntaxType,
            Highlight::Function => Self::SyntaxFunction,
            Highlight::Constant => Self::SyntaxConstant,
            Highlight::Property => Self::SyntaxProperty,
            Highlight::Macro => Self::SyntaxMacro,
            Highlight::Heading => Self::SyntaxHeading,
            Highlight::PlainEmphasis => Self::SyntaxEmphasis,
            Highlight::Link => Self::SyntaxLink,
            Highlight::Markup => Self::SyntaxMarkup,
            Highlight::DiffAdded => Self::DiffAdded,
            Highlight::DiffRemoved => Self::DiffRemoved,
            Highlight::DiffFileHeader => Self::DiffFileHeader,
            Highlight::DiffHunkHeader => Self::DiffHunkHeader,
            // Their background comes from the cells refinement marks; the text is as its line's.
            Highlight::DiffRefineAdded | Highlight::DiffRefineAddedIn(_) => Self::DiffAdded,
            Highlight::DiffRefineRemoved | Highlight::DiffRefineRemovedIn(_) => Self::DiffRemoved,
            Highlight::CommentPerson => Self::ReviewCommentPerson,
            Highlight::CommentAgent => Self::ReviewCommentAgent,
            Highlight::Outdated => Self::ReviewOutdated,
            Highlight::Sent => Self::ReviewSent,
            Highlight::Decided => Self::ReviewDecided,
            Highlight::SessionAlert => Self::SessionAlert,
            Highlight::SessionAlertLit => Self::SessionAlertLit,
            // As a menu's key, on its chip (ADR 0117).
            Highlight::KeyChip => Self::MenuKey,
            Highlight::RequestTitle => Self::RequestTitle,
            Highlight::RequestKey => Self::Key,
            // A request is on the card's background (ADR 0182).
            Highlight::RequestBody => Self::Request,
            Highlight::TellTitle => Self::TellTitle,
            Highlight::TellFailed => Self::TellFailed,
            Highlight::TellBody => Self::Tell,
            // enghi's chosen row, as a completion's chosen candidate (ADR 0191, E3).
            Highlight::EnghiCurrent => Self::CompletionSelected,
            Highlight::SessionWorking => Self::SessionWorking,
            Highlight::SessionDone => Self::SessionDone,
            Highlight::SessionFailed => Self::SessionFailed,
            Highlight::SessionReview => Self::SessionReview,
            Highlight::SessionIdle => Self::SessionIdle,
            Highlight::SessionQuiet => Self::SessionQuiet,
            Highlight::SessionFront => Self::SessionFront,
            Highlight::SessionSpace => Self::SessionSpace,
            Highlight::SessionRepository => Self::SessionRepository,
            Highlight::SessionPrompt => Self::SessionPrompt,
            Highlight::SessionPromptMark => Self::SessionPromptMark,
            Highlight::SessionBrief => Self::SessionBrief,
            Highlight::SessionBriefMark => Self::SessionBriefMark,
            Highlight::SessionTool => Self::SessionTool,
            Highlight::SessionFaint => Self::SessionFaint,
            Highlight::SessionCode => Self::SessionCode,
            Highlight::SessionBullet => Self::SessionBullet,
            Highlight::SessionTable => Self::SessionTable,
            Highlight::SessionHeading => Self::SessionHeading,
            Highlight::SessionStrong => Self::SessionStrong,
            Highlight::SessionStrongCode => Self::SessionStrongCode,
            Highlight::SessionEmphasis => Self::SessionEmphasis,
            Highlight::SessionLink => Self::SessionLink,
            Highlight::RunPlace => Self::RunPlace,
            Highlight::SessionThinking => Self::SessionThinking,
            Highlight::SessionRunning => Self::SessionRunning,
            Highlight::SessionIconRead => Self::SessionIconRead,
            Highlight::SessionIconWrite => Self::SessionIconWrite,
            Highlight::SessionIconShell => Self::SessionIconShell,
            Highlight::SessionIconSearch => Self::SessionIconSearch,
            Highlight::SessionIconAgent => Self::SessionIconAgent,
            Highlight::SessionIconWeb => Self::SessionIconWeb,
            Highlight::SessionIconTask => Self::SessionIconTask,
            Highlight::SessionIconOther => Self::SessionIconOther,
            Highlight::DiredHeader => Self::DiredHeader,
            Highlight::DiredDirectory => Self::DiredDirectory,
            Highlight::DiredSymlink => Self::DiredSymlink,
            Highlight::DiredBrokenSymlink => Self::DiredBrokenSymlink,
            Highlight::DiredExecutable => Self::DiredExecutable,
            Highlight::DiredSpecial => Self::DiredSpecial,
            Highlight::DiredDetails => Self::DiredDetails,
            Highlight::DiredMark => Self::DiredMark,
            Highlight::DiredMarked => Self::DiredMarked,
            Highlight::DiredFlagged => Self::DiredFlagged,
            Highlight::GitSectionHeading => Self::GitSectionHeading,
            Highlight::GitBranchHead => Self::GitBranchHead,
            Highlight::GitBranchLocal => Self::GitBranchLocal,
            Highlight::GitBranchRemote => Self::GitBranchRemote,
            Highlight::GitHash => Self::GitHash,
            Highlight::GitDetail => Self::GitDetail,
            Highlight::GitCommitOverlong => Self::GitCommitOverlong,
            Highlight::GitLane0 => Self::GitLane0,
            Highlight::GitLane1 => Self::GitLane1,
            Highlight::GitLane2 => Self::GitLane2,
            Highlight::GitLane3 => Self::GitLane3,
            Highlight::GitLane4 => Self::GitLane4,
            Highlight::GitLane5 => Self::GitLane5,
            Highlight::GitLane6 => Self::GitLane6,
            Highlight::GitLane7 => Self::GitLane7,
            Highlight::GitTag => Self::GitTag,
            Highlight::GitMatch => Self::GitMatch,
            Highlight::GitAge0 => Self::GitAge0,
            Highlight::GitAge1 => Self::GitAge1,
            Highlight::GitAge2 => Self::GitAge2,
            Highlight::GitAge3 => Self::GitAge3,
            Highlight::GitAge4 => Self::GitAge4,
            Highlight::GitAge5 => Self::GitAge5,
            Highlight::GitAge6 => Self::GitAge6,
            Highlight::GitAge7 => Self::GitAge7,
            Highlight::GitAge8 => Self::GitAge8,
            Highlight::GitAge9 => Self::GitAge9,
            Highlight::GitAge10 => Self::GitAge10,
            Highlight::GitAge11 => Self::GitAge11,
            Highlight::GitAge12 => Self::GitAge12,
            Highlight::GitAge13 => Self::GitAge13,
            Highlight::GitAge14 => Self::GitAge14,
            Highlight::GitAge15 => Self::GitAge15,
            Highlight::GitAge16 => Self::GitAge16,
            Highlight::GitAge17 => Self::GitAge17,
            Highlight::GitUncommitted => Self::GitUncommitted,
            Highlight::JejejeAc => Self::JejejeAc,
            Highlight::JejejeWa => Self::JejejeWa,
            Highlight::JejejeTle => Self::JejejeTle,
            Highlight::JejejeRe => Self::JejejeRe,
            Highlight::JejejeSkip => Self::JejejeSkip,
            Highlight::JejejeDetail => Self::JejejeDetail,
            Highlight::UsageBar => Self::UsageBar,
            Highlight::UsageWarning => Self::UsageWarning,
            Highlight::UsageCritical => Self::UsageCritical,
            // Drawn as a completion's matched characters: a highlight colours text alone, and
            // the search's faces colour what is behind it.
            Highlight::Match => Self::CompletionMatch,
            Highlight::ListedError => Self::DiagnosticError,
            Highlight::ListedWarning => Self::DiagnosticWarning,
            Highlight::ListedInformation => Self::DiagnosticInfo,
        }
    }

    /// The face of a run in `style` within text of this face. An escape looks
    /// like an escape wherever it is.
    pub(crate) fn of_run(self, style: CellStyle) -> Self {
        match style {
            CellStyle::Text => self,
            CellStyle::Escape => Self::Escape,
            CellStyle::Boxed => Self::Boxed,
            CellStyle::Whitespace => Self::Whitespace,
        }
    }
}
