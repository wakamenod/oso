//! Which highlight classes a reply's text can be in, each placed by hand.
//!
//! Must not depend on: rows, the syntax threads or the theme.

use oso_core::syntax::Highlight;

/// Whether a reply's text can be in `highlight`: its Markdown's, or what a parser gives its
/// code; what Claude thought is a row's. With no wildcard, so that a new one does not compile
/// until it is placed.
#[expect(clippy::too_many_lines, reason = "one line a class")]
pub(super) fn of_a_reply(highlight: Highlight) -> bool {
    // Org's classes are none of a reply's, as no fence names Org (ADR 0228), but those Markdown's
    // text shares (ADR 0351).
    match highlight {
        Highlight::Comment
        | Highlight::String
        | Highlight::Keyword
        | Highlight::Type
        | Highlight::Function
        | Highlight::Constant
        | Highlight::Property
        | Highlight::Macro
        | Highlight::Heading
        | Highlight::PlainEmphasis
        | Highlight::Strong
        | Highlight::Emphasis
        | Highlight::OrgNested { .. }
        | Highlight::Link
        | Highlight::Markup
        | Highlight::SessionCode
        | Highlight::SessionBullet
        | Highlight::SessionTable
        | Highlight::SessionHeading
        | Highlight::SessionStrong
        | Highlight::SessionStrongCode
        | Highlight::SessionEmphasis
        | Highlight::SessionLink => true,
        Highlight::RunPlace => false,
        Highlight::DiffAdded
        | Highlight::DiffRemoved
        | Highlight::DiffFileHeader
        | Highlight::DiffHunkHeader
        | Highlight::DiffRefineAdded
        | Highlight::DiffRefineRemoved
        | Highlight::DiffRefineAddedIn(_)
        | Highlight::DiffRefineRemovedIn(_)
        | Highlight::CommentPerson
        | Highlight::CommentAgent
        | Highlight::Outdated
        | Highlight::Sent
        | Highlight::Decided
        | Highlight::SessionAlert
        | Highlight::SessionAlertLit
        | Highlight::KeyChip
        | Highlight::RequestTitle
        | Highlight::RequestKey
        | Highlight::RequestBody
        | Highlight::TellTitle
        | Highlight::TellFailed
        | Highlight::TellBody
        | Highlight::EnghiCurrent
        | Highlight::SessionWorking
        | Highlight::SessionDone
        | Highlight::SessionFailed
        | Highlight::SessionReview
        | Highlight::SessionIdle
        | Highlight::SessionQuiet
        | Highlight::SessionFront
        | Highlight::SessionSpace
        | Highlight::SessionRepository
        | Highlight::SessionPrompt
        | Highlight::SessionPromptMark
        | Highlight::SessionBrief
        | Highlight::SessionBriefMark
        | Highlight::SessionTool
        | Highlight::SessionFaint
        | Highlight::SessionRunning
        | Highlight::SessionThinking
        | Highlight::SessionIconRead
        | Highlight::SessionIconWrite
        | Highlight::SessionIconShell
        | Highlight::SessionIconSearch
        | Highlight::SessionIconAgent
        | Highlight::SessionIconWeb
        | Highlight::SessionIconTask
        | Highlight::SessionIconOther
        | Highlight::DiredHeader
        | Highlight::DiredDirectory
        | Highlight::DiredSymlink
        | Highlight::DiredBrokenSymlink
        | Highlight::DiredExecutable
        | Highlight::DiredSpecial
        | Highlight::DiredDetails
        | Highlight::DiredMark
        | Highlight::DiredMarked
        | Highlight::DiredFlagged
        | Highlight::GitSectionHeading
        | Highlight::GitBranchHead
        | Highlight::GitBranchLocal
        | Highlight::GitBranchRemote
        | Highlight::GitHash
        | Highlight::GitDetail
        | Highlight::GitCommitOverlong
        | Highlight::GitLane0
        | Highlight::GitLane1
        | Highlight::GitLane2
        | Highlight::GitLane3
        | Highlight::GitLane4
        | Highlight::GitLane5
        | Highlight::GitLane6
        | Highlight::GitLane7
        | Highlight::GitTag
        | Highlight::GitMatch
        | Highlight::GitAge0
        | Highlight::GitAge1
        | Highlight::GitAge2
        | Highlight::GitAge3
        | Highlight::GitAge4
        | Highlight::GitAge5
        | Highlight::GitAge6
        | Highlight::GitAge7
        | Highlight::GitAge8
        | Highlight::GitAge9
        | Highlight::GitAge10
        | Highlight::GitAge11
        | Highlight::GitAge12
        | Highlight::GitAge13
        | Highlight::GitAge14
        | Highlight::GitAge15
        | Highlight::GitAge16
        | Highlight::GitAge17
        | Highlight::GitUncommitted
        | Highlight::JejejeAc
        | Highlight::JejejeWa
        | Highlight::JejejeTle
        | Highlight::JejejeRe
        | Highlight::JejejeSkip
        | Highlight::JejejeDetail
        | Highlight::UsageBar
        | Highlight::UsageWarning
        | Highlight::UsageCritical
        | Highlight::Match
        | Highlight::ListedError
        | Highlight::ListedWarning
        | Highlight::ListedInformation
        | Highlight::Terminal(_)
        | Highlight::OrgHeading(_)
        | Highlight::OrgMeta
        | Highlight::OrgTitle
        | Highlight::OrgProperty
        | Highlight::Verbatim
        | Highlight::Code
        | Highlight::Underline
        | Highlight::Strike
        | Highlight::Bullet
        | Highlight::Table
        | Highlight::Todo
        | Highlight::Done
        | Highlight::Tag
        | Highlight::Date
        | Highlight::Checkbox => false,
    }
}
