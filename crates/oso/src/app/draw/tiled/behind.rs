//! What a tiled window draws behind its glyphs (ADR 0097, ADR 0138): its fills, from the back,
//! and its diagnostics' wavy lines, each a list of cells a frame gives the renderer.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::frame::CellRect;
use oso_render::Face;

use super::WindowCells;

/// A window's diagnostics' wavy lines, which do not meet, the most severe first, so that it keeps
/// its room if a frame runs out of it (ADR 0138).
fn underlines_of(cells: &WindowCells) -> [(Face, &[CellRect]); UNDERLINES] {
    let found = &cells.diagnostics;
    [
        (Face::DiagnosticError, &found.error[..]),
        (Face::DiagnosticWarning, &found.warning[..]),
        (Face::DiagnosticInfo, &found.information[..]),
    ]
}

/// How many lists of cells a window draws wavy lines under.
const UNDERLINES: usize = 3;

/// What a window draws behind its glyphs: its fills, and its diagnostics' wavy lines.
pub(in crate::app::draw) struct Behind<'a> {
    pub(in crate::app::draw) fills: [(Face, &'a [CellRect]); FILLS],
    pub(super) underlines: [(Face, &'a [CellRect]); UNDERLINES],
    /// What a table's open field fills behind its own text (ADR 0384).
    pub(super) field: [(Face, &'a [CellRect]); super::field::FILLS],
}

impl<'a> Behind<'a> {
    /// What the window of `cells` draws behind its glyphs.
    pub(super) fn of(cells: &'a WindowCells) -> Behind<'a> {
        Behind {
            fills: fills_of(cells),
            underlines: underlines_of(cells),
            field: cells.field.fills(),
        }
    }
}

/// The fills behind a window's text, from the back: `*Spaces*`' and the lit beat of its
/// blink, in the side window only (ADR 0140), an annotation's rows by age (ADR 0209), the band
/// behind an Org buffer's blocks (ADR 0228, step 13), the current line's band, the chosen row of
/// a list of previews (ADR 0360), a native session's rows' bands (ADR 0165), a review's bands (added,
/// removed and changed lines (ADR 0199), a pane's filler rows, their refined words, file headers
/// and comment cards), trailing whitespace, a dictation's text while Claude fixes it (ADR 0175),
/// then the current match first, so that it always has room, a jump's matches as isearch's
/// others (ADR 0116), and the regions over the matches.
fn fills_of(cells: &WindowCells) -> [(Face, &[CellRect]); FILLS] {
    [
        // `*Spaces*`' fills, in the side window only (ADR 0140).
        // The session shown's rows, under point's.
        (Face::SessionFrontTint, &cells.pane.shown[..]),
        (Face::SessionPoint, &cells.pane.point[..]),
        // A waiting row's mark on the blink's lit beat, over both.
        (Face::SessionAlertLit, &cells.pane.lit[..]),
        // An annotation's rows by age, behind the current line's band, as Emacs's hl-line
        // shows over `vc-annotate`'s colours (ADR 0209); a dark theme's are its background.
        (Face::GitAge0, &cells.review.ages[0][..]),
        (Face::GitAge1, &cells.review.ages[1][..]),
        (Face::GitAge2, &cells.review.ages[2][..]),
        (Face::GitAge3, &cells.review.ages[3][..]),
        (Face::GitAge4, &cells.review.ages[4][..]),
        (Face::GitAge5, &cells.review.ages[5][..]),
        (Face::GitAge6, &cells.review.ages[6][..]),
        (Face::GitAge7, &cells.review.ages[7][..]),
        (Face::GitAge8, &cells.review.ages[8][..]),
        (Face::GitAge9, &cells.review.ages[9][..]),
        (Face::GitAge10, &cells.review.ages[10][..]),
        (Face::GitAge11, &cells.review.ages[11][..]),
        (Face::GitAge12, &cells.review.ages[12][..]),
        (Face::GitAge13, &cells.review.ages[13][..]),
        (Face::GitAge14, &cells.review.ages[14][..]),
        (Face::GitAge15, &cells.review.ages[15][..]),
        (Face::GitAge16, &cells.review.ages[16][..]),
        (Face::GitAge17, &cells.review.ages[17][..]),
        (Face::GitUncommitted, &cells.review.ages[18][..]),
        // The band of an Org block or of Markdown's fenced code, under the current line's, as
        // Emacs's hl-line over `org-block`.
        (Face::OrgBlock, &cells.code_blocks[..]),
        // The band of the person's message (ADR 0327), under the current line's too.
        (Face::SessionPrompt, &cells.transcript.said[..]),
        // The band of a reply's fenced code (ADR 0351), as Org's.
        (Face::OrgBlock, &cells.transcript.code[..]),
        // The band of the names of a table's columns, under the current line's (ADR 0384).
        (super::names::BAND, &cells.names.band[..]),
        // A changed line of a list of search results, over the current line's, which would hide
        // it as it is typed (ADR 0368).
        (Face::CurrentLine, &cells.band[..]),
        (Face::DiffChanged, &cells.results[..]),
        // The caller one went up to, and where a program under the debugger stands, over the current
        // line's too (ADR 0371): of one line that is both, where it stands.
        (Face::CallerLine, &cells.signs.caller[..]),
        (Face::StoppedLine, &cells.signs.stopped[..]),
        // The chosen row of a list of previews (ADR 0360), as a completion's chosen candidate.
        (Face::CompletionSelected, &cells.review.chosen[..]),
        // A native session's rows': the messages' bars (ADR 0327), then a change's bands, as a
        // review's (ADR 0165).
        (Face::SessionPromptMark, &cells.transcript.prompts[..]),
        (Face::SessionBriefMark, &cells.transcript.briefs[..]),
        (Face::DiffAdded, &cells.transcript.added[..]),
        (Face::DiffRemoved, &cells.transcript.removed[..]),
        // A request's block, and the bar beside it (ADR 0182, ADR 0353).
        (Face::Request, &cells.transcript.asked[..]),
        (Face::RequestTitle, &cells.transcript.asked_bar[..]),
        // What the session told the person, and the bar beside it (ADR 0393).
        (Face::Tell, &cells.transcript.told[..]),
        (Face::TellTitle, &cells.transcript.told[..]),
        // The bar beside a request's line, and its keys (ADR 0180, ADR 0353).
        (Face::RequestTitle, &cells.request.bar[..]),
        (Face::MenuKey, &cells.request.keys[..]),
        (Face::DiffAdded, &cells.review.added[..]),
        (Face::DiffRemoved, &cells.review.removed[..]),
        (Face::DiffChanged, &cells.review.changed[..]),
        // The current hunk's, in two panes (ADR 0201).
        (Face::DiffAddedCurrent, &cells.review.current_added[..]),
        (Face::DiffRemovedCurrent, &cells.review.current_removed[..]),
        (Face::DiffChangedCurrent, &cells.review.current_changed[..]),
        (Face::DiffFiller, &cells.review.fillers[..]),
        (Face::DiffRefineAdded, &cells.review.refine_added[..]),
        (Face::DiffRefineRemoved, &cells.review.refine_removed[..]),
        (Face::DiffFileHeader, &cells.review.headers[..]),
        (Face::ReviewCommentPerson, &cells.review.cards[..]),
        (Face::TrailingWhitespace, &cells.trailing[..]),
        (Face::DictationProvisional, &cells.provisional[..]),
        (Face::SearchCurrent, &cells.matches.current[..]),
        (Face::SearchMatch, &cells.matches.others[..]),
        (Face::SearchMatch, &cells.jump.matches[..]),
        (Face::Region, &cells.region[..]),
    ]
}

/// How many lists of cells a window fills behind its text.
const FILLS: usize = 58;

#[cfg(test)]
mod tests {
    use super::*;

    /// The band of a reply's code is under the current line's, a search's matches and the region
    /// (ADR 0351).
    #[test]
    fn a_replys_code_is_under_what_the_person_points_at() {
        let mut cells = WindowCells::default();
        let marked = CellRect {
            row: 3,
            column: 2,
            rows: 1,
            columns: 5,
        };
        cells.transcript.code.push(marked);
        let fills = fills_of(&cells);
        let code = fills.iter().position(|(_, cells)| *cells == [marked]);
        let code = code.expect("filled");
        assert_eq!(fills[code].0, Face::OrgBlock);
        for face in [
            Face::CurrentLine,
            Face::SearchCurrent,
            Face::SearchMatch,
            Face::Region,
        ] {
            let first = fills.iter().position(|(fill, _)| *fill == face);
            assert!(first.is_some_and(|first| code < first), "{face:?}");
        }
    }
}
