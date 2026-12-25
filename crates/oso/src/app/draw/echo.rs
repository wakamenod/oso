//! The echo area: its line, and in isearch what an input method is composing after the search
//! string, underlined as in a buffer, with what the line says after it (ADR 0158). Under
//! `[ui] messages = "toast"`, isearch's and query-replace's line goes in the search card, at
//! the window's bottom, composition and all (ADR 0301, B2b), over a selected page on its ask
//! line (ADR 0323), and the frame has no row.
//!
//! Must not depend on: key presses or commands; it reads what `Status` says.

use oso_core::display_map::{Preedit, text_clusters};
use oso_core::editor::{Editor, Status};
use oso_core::frame::{CellRect, FloatFamily};
use oso_render::{
    Bands, Face, FloatFill, GridCursor, GridCursorShape, GridView, Layer, Lift, MarkedLines, Pane,
    PaneContent, PaneId, PaneRows, Panel, Rules, Span,
};

use super::key_list::PANEL;

/// The echo area's pane, apart from every window's and float's.
pub(super) const ECHO: PaneId = PaneId(2);
/// A composition's on it, and that of what the line says after one.
const COMPOSED: PaneId = PaneId(1 << 24);
const AFTER: PaneId = PaneId((1 << 24) + 1);
/// The search card's: its panel, its line, a composition in it and what comes after that.
const CARD_PANES: u32 = 1 << 30;
const CARD: [PaneId; 3] = [
    PaneId(CARD_PANES + 1),
    PaneId(CARD_PANES + 2),
    PaneId(CARD_PANES + 3),
];
/// The card's line, over its panel, as the key list's rows are.
const CARD_TEXT: Layer = Layer(PANEL.0 + 1);
/// The grid the composition is drawn as, which no buffer's id is.
const GRID: u64 = u64::MAX;

/// Where in the line something is composed now.
fn composed(status: &Status) -> Option<std::ops::Range<usize>> {
    status.composed.clone().filter(|range| !range.is_empty())
}

/// The mark before a line that says something failed, so that colour alone does not say it
/// (ADR 0301): drawn as Lucide's `circle-x`, it spills into the space after it, as a state
/// mark does, so it has a second one, which keeps a gap before the text; with `[ui] marks =
/// "text"`, `marks_as_text`, it is the character and one space (ADR 0231).
pub(super) fn error_mark(marks_as_text: bool) -> &'static str {
    if marks_as_text { "✕ " } else { "✕  " }
}

/// The span of [`spans`] that holds the error's mark: its row and its index.
const ERROR_MARK_AT: &[(usize, usize)] = &[(0, 1)];

/// What the row's first part shows: `lines`, with an error's mark drawn as an image, unless
/// `marks_as_text` (ADR 0301, ADR 0231).
fn first_part<'a>(lines: &'a [&'a [Span<'a>]], marks_as_text: bool) -> PaneContent<'a> {
    let marked = lines
        .first()
        .and_then(|row| row.get(1))
        .is_some_and(|mark| !mark.text.is_empty());
    let marks = if marked && !marks_as_text {
        ERROR_MARK_AT
    } else {
        &[]
    };
    PaneContent::MarkedLines(MarkedLines { lines, marks })
}

/// The face of what the line or its toast says: strong for keys in progress, as a key to press is
/// (ADR 0354), and the text's for the rest, an error's words too. An undo's progress and a page's
/// hint are told as keys are, and are words.
pub(super) fn words_face(editor: &Editor, status: &Status) -> Face {
    if status.echo_is_tell() && editor.shows_keys_in_progress() {
        Face::OrgStrong
    } else {
        Face::Text
    }
}

/// The face of what a prefix key is for, as the key list's title row has it (ADR 0117).
pub(super) const ABOUT: Face = Face::MenuTitle;

/// What comes after the keys in progress: a gap, then `words`, what their prefix is for (ADR
/// 0301). Empty where the line says anything else, or there are no words.
pub(super) fn about(editor: &Editor, status: &Status, words: &str) -> String {
    if words.is_empty() || !status.echo_is_tell() || !editor.shows_keys_in_progress() {
        return String::new();
    }
    format!("  {words}")
}

/// `about` where the echo row has room for the whole of it after the line, and nothing where it
/// has not (ADR 0301).
pub(super) fn about_on_row<'a>(editor: &Editor, status: &Status, about: &'a str) -> &'a str {
    let line = cells(status.echo_warnings()) + cells(&status.echo);
    if about.is_empty() || line + cells(about) > editor.frame().echo.columns {
        ""
    } else {
        about
    }
}

/// What the echo area says, its warnings first, then an error's mark, and what comes after a
/// composition; then the search card's line, before a composition and after it. What it says is
/// in the face of `words`, [`words_face`]'s, with [`about_on_row`]'s after it, and an error's
/// mark alone in [`Face::EchoError`], as
/// [`error_mark`] of `marks_as_text` (ADR 0301, as amended). While a toast shows the message,
/// `toasted`, or the search card shows, the row keeps only its warnings.
pub(super) fn spans<'a>(
    status: &'a Status,
    (words, about): (Face, &'a str),
    toasted: bool,
    marks_as_text: bool,
) -> [Span<'a>; 7] {
    let span = |text, face| Span { text, face };
    let search = &status.search;
    let (before, after) = (status.search_composed.clone())
        .filter(|range| !range.is_empty())
        .map_or((search.len(), search.len()), |range| {
            (range.start, range.end)
        });
    let card = [
        span(search.get(..before).unwrap_or(search), Face::Text),
        span(search.get(after..).unwrap_or_default(), Face::Text),
    ];
    let [card_before, card_after] = card;
    if toasted || !search.is_empty() {
        let warnings = span(status.echo_warnings(), Face::Warning);
        let none = || span("", Face::Text);
        return [
            warnings,
            none(),
            none(),
            none(),
            none(),
            card_before,
            card_after,
        ];
    }
    let end = status.echo.len();
    let (before, after) = composed(status).map_or((end, end), |range| (range.start, range.end));
    let mark = if status.echo_error {
        span(error_mark(marks_as_text), Face::EchoError)
    } else {
        span("", Face::Text)
    };
    [
        span(status.echo_warnings(), Face::Warning),
        mark,
        span(status.echo.get(..before).unwrap_or(&status.echo), words),
        span(about, ABOUT),
        span(status.echo.get(after..).unwrap_or_default(), words),
        card_before,
        card_after,
    ]
}

/// Their lines: the row's before a composition and after it, then the search card's.
pub(super) fn lines<'a>(spans: &'a [Span<'a>; 7]) -> [&'a [Span<'a>]; 4] {
    let (row, card) = spans.split_at(5);
    let (before, after) = row.split_at(4);
    [before, after, &card[..1], &card[1..]]
}

/// Whether the innermost prompt reads on the echo row and what the row says takes it until the
/// next key, as a message takes isearch's line (ADR 0315, Q7); or on a page's ask line, where a
/// toast takes it only on a page with no other row for it (ADR 0323).
pub(super) fn prompt_hidden(editor: &Editor, status: &Status) -> bool {
    (editor.prompt_on_echo_row() && !status.echo.is_empty())
        || (editor.prompt_on_ask_line() && super::toast::takes_ask_line(editor, status))
}

/// The echo area's panes, none while a prompt reads there, and the search card's while it
/// shows. They have no background of their own, so that nothing marks the pixels left over below
/// it (ADR 0057). An error's mark is an image unless `marks_as_text`.
pub(super) fn panes<'a>(
    (editor, status): (&'a Editor, &Status),
    lines: &'a [&'a [Span<'a>]; 4],
    marks_as_text: bool,
    list: &mut Vec<Pane<'a>>,
) {
    let (row, card_lines) = lines.split_at(2);
    let card = editor.search_card();
    let on_page = super::toast::ask_line(editor).is_some();
    if let Some(card) = card.filter(|_| !super::toast::takes_ask_line(editor, status)) {
        let composing = status
            .search_composed
            .as_ref()
            .is_some_and(|range| !range.is_empty());
        let preedit = editor.preedit().filter(|_| composing);
        // On a page's ask line it is on the page's grid, as the cells around it are.
        let origin = (!on_page).then(|| editor.float_origin(FloatFamily::Card));
        card_panel(card, origin, list);
        let place = (card, CARD_TEXT, origin, CARD);
        line_panes(place, (card_lines, preedit), marks_as_text, list);
    }
    if editor.prompt_on_echo_row() && !prompt_hidden(editor, status) {
        return;
    }
    let preedit = (editor.preedit()).filter(|_| card.is_none() && composed(status).is_some());
    let place = (
        editor.frame().echo,
        Layer::TILED,
        None,
        [ECHO, COMPOSED, AFTER],
    );
    line_panes(place, (row, preedit), marks_as_text, list);
}

/// Where a line is drawn: its cells, its layer, the origin of its grid and its panes' ids.
type LinePlace = (CellRect, Layer, Option<[u32; 2]>, [PaneId; 3]);

/// The panes of a line, `lines` before a composition and after it, in `at`: one, or with
/// `preedit` its three parts side by side, each cut to the line's cells.
fn line_panes<'a>(
    (at, layer, origin, [first, composed, after]): LinePlace,
    (lines, preedit): (&'a [&'a [Span<'a>]], Option<&'a Preedit>),
    marks_as_text: bool,
    list: &mut Vec<Pane<'a>>,
) {
    let pane = |id, region, content| Pane {
        id,
        region,
        layer,
        origin,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content,
        dim: 0.0,
        lift: Lift::NONE,
    };
    let Some(preedit) = preedit else {
        list.push(pane(first, at, first_part(&lines[..1], marks_as_text)));
        return;
    };
    let before: usize = lines[0].iter().map(|span| cells(span.text)).sum();
    let [start, end] =
        [before, before.saturating_add(preedit.cells())].map(|column| column.min(at.columns));
    let part = |start: usize, end: usize| CellRect {
        column: at.column + start,
        columns: end - start,
        ..at
    };
    if start > 0 {
        list.push(pane(
            first,
            part(0, start),
            first_part(&lines[..1], marks_as_text),
        ));
    }
    if start < end {
        // The caret, only where it is before the end: the buffer keeps the cursor.
        let cursor = preedit.caret().map(|_| GridCursor {
            row: 0,
            column: 0,
            shape: GridCursorShape::Block,
            hollow: true,
        });
        let view = GridView {
            id: GRID,
            rows: &[],
            cursor,
            preedit: Some(preedit),
            preedit_at: (0, 0),
        };
        list.push(pane(composed, part(start, end), PaneContent::Grid(view)));
    }
    if end < at.columns {
        list.push(pane(
            after,
            part(end, at.columns),
            PaneContent::Lines(&lines[1..2]),
        ));
    }
}

/// The cells the search card's panel covers around its line's cells `line`.
pub(super) fn card_cells(line: CellRect) -> CellRect {
    CellRect {
        column: line.column - 1,
        columns: line.columns + 2,
        ..line
    }
}

/// The search card's panel around its line's cells `line`, a column wider at each side, as the
/// key list's is, on the grid at `origin`.
fn card_panel(line: CellRect, origin: Option<[u32; 2]>, list: &mut Vec<Pane<'_>>) {
    let outer = card_cells(line);
    list.push(Pane {
        id: PaneId(CARD_PANES),
        region: outer,
        layer: PANEL,
        origin,
        background: None,
        panel: Some(Panel {
            cells: outer,
            field: None,
            field_room: outer,
            keys: &[],
            selected: None,
            marked: None,
            fill: FloatFill::Surface,
            edge: Face::FloatEdge,
            chips: &[],
            inside: oso_render::Inside::NONE,
        }),
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content: PaneContent::Lines(&[]),
        dim: 0.0,
        lift: Lift::NONE,
    });
}

/// The cells `text` takes.
fn cells(text: &str) -> usize {
    text_clusters(text, 0).map(|cluster| cluster.cells).sum()
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;
    use oso_core::display_map::Preedit;
    use oso_core::editor::{Editor, Status};
    use oso_core::frame::FrameSize;

    use super::*;
    use crate::app::draw::{Cells, statuses_into, with_panes};

    /// What the echo row shows, pane by pane: its columns and its text.
    fn row(editor: &Editor) -> Vec<(usize, usize, String)> {
        shown(editor, &[ECHO, COMPOSED, AFTER])
    }

    /// What the panes of `ids` show, pane by pane: their columns and their text.
    fn shown(editor: &Editor, ids: &[PaneId]) -> Vec<(usize, usize, String)> {
        let mut statuses = Vec::new();
        statuses_into(editor, &mut statuses);
        with_panes(editor, &statuses, &mut Cells::default(), |panes| {
            panes
                .iter()
                .filter(|pane| ids.contains(&pane.id))
                .map(|pane| {
                    let shown = match &pane.content {
                        PaneContent::Lines(lines)
                        | PaneContent::MarkedLines(MarkedLines { lines, .. }) => {
                            let first = lines.first().copied().unwrap_or_default();
                            first.iter().map(|span| span.text).collect()
                        }
                        PaneContent::Grid(view) => view.preedit.unwrap().text().to_owned(),
                        _ => panic!("lines or a composition"),
                    };
                    (pane.region.column, pane.region.columns, shown)
                })
                .collect()
        })
    }

    #[test]
    fn an_errors_mark_is_in_the_error_face_and_its_words_in_the_texts() {
        let faces = |status: &Status| {
            spans(status, (Face::Text, ""), false, true)
                .map(|span| (span.text.to_owned(), span.face))
        };
        let mut status = Status::default();
        status.echo = "C-x C-z is undefined".into();
        status.echo_error = true;
        let error = faces(&status);
        assert_eq!(error[1], ("✕ ".into(), Face::EchoError));
        assert_eq!(error[2], ("C-x C-z is undefined".into(), Face::Text));
        status.echo_error = false;
        let plain = faces(&status);
        assert_eq!(plain[1], (String::new(), Face::Text));
        assert_eq!(plain[2], ("C-x C-z is undefined".into(), Face::Text));
    }

    /// Of what is told as keys are, only keys in progress are strong (ADR 0354).
    #[test]
    fn keys_in_progress_alone_are_strong() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", ""));
        let said = |editor: &Editor| {
            let mut statuses = Vec::new();
            statuses_into(editor, &mut statuses);
            let status = &statuses[0].1;
            let line = &spans(status, (words_face(editor, status), ""), false, true)[2];
            (line.text.to_owned(), line.face)
        };
        editor.echo_as_tell("Hint: AB");
        assert_eq!(said(&editor), ("Hint: AB".into(), Face::Text));
        editor.set_keys_in_progress("C-x-");
        assert_eq!(said(&editor), ("C-x-".into(), Face::OrgStrong));
        editor.set_keys_in_progress("");
        editor.message("Saved a.txt");
        assert_eq!(said(&editor), ("Saved a.txt".into(), Face::Text));
    }

    #[test]
    fn a_search_shows_its_composition_between_its_string_and_its_count() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "日"));
        editor.set_frame_size(FrameSize {
            rows: 5,
            columns: 40,
        });
        editor.isearch_begin(false, false);
        editor.isearch_add("日");
        let whole = row(&editor);
        assert_eq!(whole.len(), 1);
        assert_eq!((whole[0].0, whole[0].1), (0, 40));
        editor.set_preedit(Some(Preedit::new("ほん".into(), None)));
        let parts = row(&editor);
        assert_eq!(parts[0], (0, 12, "I-search: 日".to_owned()));
        assert_eq!(parts[1], (12, 4, "ほん".to_owned()));
        assert_eq!((parts[2].0, parts[2].1), (16, 24));
        // Wider than the row: it alone.
        editor.set_preedit(Some(Preedit::new("か".repeat(30), None)));
        let parts = row(&editor);
        assert_eq!(parts.len(), 1);
        assert_eq!((parts[0].0, parts[0].1), (0, 40));
        // In a buffer, no search on, it is not the echo area's.
        editor.isearch_exit();
        assert_eq!(row(&editor).len(), 1);
    }

    #[test]
    fn under_toasts_a_search_and_its_composition_are_in_the_card_and_not_on_the_row() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "日\n"));
        editor.set_frame_size(FrameSize {
            rows: 12,
            columns: 60,
        });
        editor.set_toasts(true);
        editor.isearch_begin(false, false);
        editor.isearch_add("日");
        let card = editor.search_card().expect("a card");
        let words = |parts: Vec<(usize, usize, String)>| -> String {
            parts.into_iter().map(|part| part.2).collect()
        };
        assert_eq!(words(row(&editor)), "", "the row keeps its warnings only");
        let line = shown(&editor, &CARD);
        let searching = "I-search: 日 [?/…]".to_owned();
        assert_eq!(line, [(card.column, card.columns, searching.clone())]);
        let panel = shown(&editor, &[PaneId(CARD_PANES)]);
        assert_eq!(panel, [(card.column - 1, card.columns + 2, String::new())]);
        editor.set_preedit(Some(Preedit::new("ほん".into(), None)));
        assert_eq!(words(row(&editor)), "", "nor its composition");
        let parts = shown(&editor, &CARD);
        assert_eq!(parts[0], (card.column, 12, "I-search: 日".to_owned()));
        assert_eq!(parts[1], (card.column + 12, 4, "ほん".to_owned()));
        // A message toasts, and the card keeps the search.
        editor.set_preedit(None);
        editor.echo("Saved");
        assert_eq!(words(shown(&editor, &CARD)), searching);
        editor.set_toasts(false);
        assert!(shown(&editor, &CARD).is_empty(), "no card under echo");
    }
}
