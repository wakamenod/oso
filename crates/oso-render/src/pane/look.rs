//! The font style a face's text is shaped in, and whether a line is drawn under it or through it
//! (ADR 0165, "The look: styles"): a native session's own classes, Org's (ADR 0228),
//! Markdown's (ADR 0351), the names of a CSV's columns (ADR 0384), a git status's titles, a header's name (ADR 0354) and a request's title
//! (ADR 0353) alone have any.
//!
//! Must not depend on: `atlas`, `cells`, `grid`, `rows`, `scene`, `shape`, `text` or the
//! GPU, as the rest of the pane's types.

use oso_core::syntax::Highlight;
use oso_platform::text::FontStyle;

use super::Face;

/// How highlighted text is drawn besides its colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Look {
    pub(crate) style: FontStyle,
    pub(crate) underlined: bool,
    /// Whether that line is a run's place's, in its own colour (ADR 0361).
    pub(crate) place: bool,
    /// A line through it, as Org's `+struck+` (ADR 0228).
    pub(crate) struck: bool,
}

impl Look {
    /// The look of text that is `highlight`. The same in every theme. Org markup inside spans
    /// of emphasis adds their looks to its own, as Emacs adds nested faces (ADR 0228).
    pub(crate) fn of(highlight: Option<Highlight>) -> Self {
        let Some(highlight) = highlight else {
            return Self::default();
        };
        let own = Self::of_face(Face::of_highlight(highlight));
        // A changed word in a git status's hunk has the looks of its text (ADR 0354).
        let (Highlight::OrgNested { around, .. }
        | Highlight::DiffRefineAddedIn(around)
        | Highlight::DiffRefineRemovedIn(around)) = highlight
        else {
            return own;
        };
        let bold = around.strong || own.style == FontStyle::Bold;
        let italic = around.emphasis || own.style == FontStyle::Italic;
        Self {
            style: match (bold, italic) {
                (true, true) => FontStyle::BoldItalic,
                (true, false) => FontStyle::Bold,
                (false, true) => FontStyle::Italic,
                (false, false) => own.style,
            },
            underlined: own.underlined || around.underline,
            place: own.place,
            struck: own.struck || around.strike,
        }
    }

    /// The look of text in `face`. A test over every face says which have one.
    pub(crate) fn of_face(face: Face) -> Self {
        let style = match face {
            Face::Key
            | Face::MenuKey
            | Face::CompletionName
            | Face::CompletionNameMatch
            | Face::KeyListKey
            | Face::KeyListGroup
            | Face::SessionHeading
            | Face::SessionFront
            | Face::SessionStrong
            | Face::SessionStrongCode
            | Face::OrgStrong
            | Face::OrgTodo
            | Face::SyntaxHeading
            | Face::GitSectionHeading
            | Face::GitBranchHead
            | Face::HeaderName
            | Face::HeaderDevice
            | Face::RequestTitle
            | Face::TellTitle
            | Face::TellFailed => FontStyle::Bold,
            Face::SessionEmphasis
            | Face::SessionThinking
            | Face::OrgEmphasis
            | Face::SyntaxEmphasis
            | Face::InlayHint => FontStyle::Italic,
            _ => FontStyle::Regular,
        };
        Self {
            style,
            underlined: matches!(
                face,
                Face::SessionLink | Face::OrgUnderline | Face::RunPlace
            ),
            place: face == Face::RunPlace,
            struck: face == Face::OrgStrike,
        }
    }
}

#[cfg(test)]
mod tests;
