//! The fills behind a native session's rows (ADR 0165, "The rows' look"): the bars of the person's
//! messages and of an agent's brief, in their lines' first cells, the band of the person's, as wide
//! as the text (ADR 0327), the bands of the lines a change adds and removes, the ground of a
//! request's block (ADR 0182), the band of a reply's fenced code (ADR 0351), each as wide as the text too ("The text's place, as amended"), the
//! bar beside that block (ADR 0353), and the chip of a tool's badge. A row has its bar or band by the highlight
//! its line starts with, a line of code its band by the one its break has, and its chip by a badge's near its line's start, which only
//! `sessions::native::render` gives, and only there: what Claude's text holds is never looked at.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::rope::Rope;
use oso_core::syntax::{Highlight, Highlights, Runs};
use oso_core::window::{Screen, WindowId};
use oso_render::Face;

use super::chip::chip;
use crate::sessions::native::render::GUIDE;

/// The faces of the badges, in the order of [`TranscriptFills::icons`].
pub(super) const ICONS: [Face; 8] = [
    Face::SessionIconRead,
    Face::SessionIconWrite,
    Face::SessionIconShell,
    Face::SessionIconSearch,
    Face::SessionIconAgent,
    Face::SessionIconWeb,
    Face::SessionIconTask,
    Face::SessionIconOther,
];

/// The key of the room above and below the person's words, which their band and its bar are behind
/// (ADR 0354, step 4), and of the room that no band is behind, a heading's and that of a message being
/// sent: neither one of a picture, nor a request's.
pub(in crate::app) const SAID_ROOM: u64 = 1 << 58;
pub(in crate::app) const BARE_ROOM: u64 = SAID_ROOM | 1;

/// How far into a line its badge starts, at most, in bytes: past its mark and two guides.
const BADGE_WITHIN: usize = 24;

/// The cells a message's line starts with, its mark's: where its bar stands.
const BAR: usize = 2;

/// The cells a reply's line starts with, after its guides.
const INDENT: usize = 2;

/// A chip's cells: the badge's and the space's after it.
const CHIP: usize = 2;

/// Whether the text of `buffer` has font styles and underlines: a session's transcript (ADR
/// 0165, "The look: styles"), an Org file, whose strong text and emphasis have them (ADR 0228),
/// a Markdown file (ADR 0351), what shows either's text, as a review and a plan, `*Spaces*`, whose
/// front space's name is bold (ADR 0140, "A calm pane, as amended"), git's lists, whose titles are
/// (ADR 0354), and a request's line, which may say its title (ADR 0353).
pub(super) fn styled(buffer: &Buffer) -> bool {
    buffer.is_native_session()
        || matches!(
            buffer.mode(),
            Mode::Org
                | Mode::Markdown
                | Mode::Review
                | Mode::Plan
                | Mode::Sessions
                | Mode::GitStatus
                | Mode::GitGraph
                | Mode::GitPr
                | Mode::GitPrList
                | Mode::GitIssue
                | Mode::GitIssueList
                | Mode::Request
        )
}

/// What a transcript fills behind its text, kept from frame to frame.
#[derive(Default)]
pub(super) struct TranscriptFills {
    /// The bars of the person's messages (ADR 0327), and the bands behind them.
    pub(super) prompts: Vec<CellRect>,
    pub(super) said: Vec<CellRect>,
    /// The bars of what an agent wrote to start the session.
    pub(super) briefs: Vec<CellRect>,
    /// Behind the lines of a reply's fenced code, from its first column (ADR 0351).
    pub(super) code: Vec<CellRect>,
    pub(super) added: Vec<CellRect>,
    pub(super) removed: Vec<CellRect>,
    /// Behind a request's title and its body's lines that no change's band is behind, and each of its
    /// rows, which its bar is beside.
    pub(super) asked: Vec<CellRect>,
    pub(super) asked_bar: Vec<CellRect>,
    /// The badges' chips, of each face of [`ICONS`].
    pub(super) icons: [Vec<CellRect>; ICONS.len()],
}

impl TranscriptFills {
    fn clear(&mut self) {
        self.prompts.clear();
        self.said.clear();
        self.briefs.clear();
        self.code.clear();
        self.added.clear();
        self.removed.clear();
        self.asked.clear();
        self.asked_bar.clear();
        for rects in &mut self.icons {
            rects.clear();
        }
    }

    /// The person's band `said` and its `bar`, if that shows, over row `at`, of the block `key`, if
    /// that is the room of their words.
    fn fill_room(&mut self, key: u64, at: usize, said: CellRect, bar: Option<CellRect>) {
        if key == SAID_ROOM {
            add(&mut self.said, at, said);
            if let Some(bar) = bar {
                add(&mut self.prompts, at, bar);
            }
        }
    }

    /// Fills in what window `id`, as `screen` shows it, draws behind a native session's rows,
    /// if it shows some: two seeks a row in view, one more for a row that may be code, and one in
    /// the display map for a tool's.
    pub(super) fn fill(&mut self, editor: &Editor, (id, screen): (WindowId, &Screen)) {
        self.clear();
        let buffer = (editor.window_by_id(id))
            .and_then(|window| editor.buffer(window.buffer()))
            .filter(|buffer| buffer.is_native_session());
        let (Some(buffer), Some(regions)) = (buffer, editor.regions(id)) else {
            return;
        };
        let Some(highlights) = buffer.highlights() else {
            return;
        };
        let text = regions.text;
        let said = CellRect {
            columns: wide(editor, buffer, text.columns),
            ..text
        };
        let bar = (screen.left() == 0).then(|| CellRect {
            columns: text.columns.min(BAR),
            ..text
        });
        let mut display = None;
        for (index, row) in screen.in_view(text.rows).iter().enumerate() {
            let at = text.row + index;
            // A block's rows below a line hold no text and take no band (ADR 0250), but for the
            // room of the person's words.
            if let Some(block) = row.block {
                self.fill_room(block.key, at, said, bar);
                continue;
            }
            // The start of the buffer line the row is of, folded or not (ADR 0229).
            let rope = buffer.text();
            let line = rope.offset_to_point(row.start).row;
            let start = rope.line_start(line);
            let mut runs = highlights.runs(start..highlights.len().min(start + BADGE_WITHIN));
            let first = runs.next().and_then(|(_, highlight)| highlight);
            if let Some(column) = code_column((rope, highlights), (line, start), first) {
                let lead = column.saturating_sub(screen.left()).min(said.columns);
                let cells = CellRect {
                    column: text.column + lead,
                    columns: said.columns - lead,
                    ..text
                };
                add(&mut self.code, at, cells);
                continue;
            }
            // The band stays as the text goes left, as a change's does.
            if first == Some(Highlight::SessionPromptMark) {
                add(&mut self.said, at, said);
            }
            let message = matches!(
                first,
                Some(Highlight::SessionPromptMark | Highlight::SessionBriefMark)
            );
            // A bar goes left with the text it is beside.
            if message && screen.left() > 0 {
                continue;
            }
            // The rest stop where the text does, as the person's band (ADR 0327, as amended).
            let columns = if message {
                text.columns.min(BAR)
            } else {
                said.columns
            };
            if of_request(rope, start, first) {
                add(&mut self.asked_bar, at, said);
            }
            let rects = match first {
                Some(Highlight::SessionPromptMark) => &mut self.prompts,
                Some(Highlight::SessionBriefMark) => &mut self.briefs,
                Some(Highlight::DiffAdded) => &mut self.added,
                Some(Highlight::DiffRemoved) => &mut self.removed,
                Some(Highlight::RequestTitle | Highlight::RequestBody) => &mut self.asked,
                // A tool's row starts with a mark or a guide, which has one, as other rows do.
                Some(_) if row.starts_line() => {
                    let badge = badge(runs).filter(|(_, at)| *at < row.end);
                    let Some((icon, at_byte)) = badge else {
                        continue;
                    };
                    let display = display.get_or_insert_with(|| buffer.display());
                    let column = display.offset_to_display_point(at_byte).column;
                    let columns = column..column + CHIP;
                    self.icons[icon].extend(chip(text, screen, (index, row), columns));
                    continue;
                }
                _ => continue,
            };
            add(rects, at, CellRect { columns, ..text });
        }
    }
}

/// The column the code starts at in line `line` of `rope`, from `start`, whose first highlight is
/// `first`; `None` if it is no line of a reply's fenced code, which `render` says on its break
/// alone. Its indent is a guide for each agent the reply is under, then two cells, which an empty
/// line leaves out.
fn code_column(
    (rope, highlights): (&Rope, &Highlights),
    (line, start): (usize, usize),
    first: Option<Highlight>,
) -> Option<usize> {
    // It starts with its indent's highlight, or, empty and under no agent, with its break's.
    if !matches!(
        first,
        Some(Highlight::SessionQuiet | Highlight::SessionCode)
    ) {
        return None;
    }
    let end = rope.line_start(line + 1).checked_sub(1)?;
    if highlights.at(end) != Some(Highlight::SessionCode) {
        return None;
    }
    let indent = (highlights.runs(start..end.min(start + BADGE_WITHIN)).next())
        .filter(|(_, highlight)| *highlight == Some(Highlight::SessionQuiet))
        .map_or(start..start, |(bytes, _)| bytes);
    let guides = (rope.chunks_in_range(indent))
        .map(|chunk| chunk.matches(GUIDE.trim_end()).count())
        .sum::<usize>();
    Some(guides * GUIDE.chars().count() + INDENT)
}

/// Whether the line of `rope` from `start`, whose first highlight is `first`, is a request's.
fn of_request(rope: &Rope, start: usize, first: Option<Highlight>) -> bool {
    match first {
        Some(Highlight::RequestTitle | Highlight::RequestBody) => true,
        // Its changed line has oso's mark in column 0, and a tool's is further in.
        Some(Highlight::DiffAdded | Highlight::DiffRemoved) => {
            let mut line = rope.chunks_in_range(start..rope.len());
            line.next().is_some_and(|line| line.starts_with(['+', '-']))
        }
        _ => false,
    }
}

/// Adds the row `at`, as wide as `cells`, to `rects`: to the last one, if it is right above and
/// starts at the same column.
fn add(rects: &mut Vec<CellRect>, at: usize, cells: CellRect) {
    match rects.last_mut() {
        Some(last) if last.row + last.rows == at && last.column == cells.column => last.rows += 1,
        _ => rects.push(CellRect {
            row: at,
            rows: 1,
            ..cells
        }),
    }
}

/// How many of a window's `columns` the text of the transcript `buffer` takes: to the limit its
/// rows wrap at, or all of them, as with no limit, or with no wrapping.
fn wide(editor: &Editor, buffer: &Buffer, columns: usize) -> usize {
    let most = editor.session_text_width().filter(|_| buffer.wraps());
    most.map_or(columns, |most| columns.min(most))
}

/// The badge among `runs`, a line's after its first, up to one with no highlight, such as the
/// line's break: which of [`ICONS`] it has, and where it starts.
fn badge(runs: Runs<'_>) -> Option<(usize, usize)> {
    runs.map_while(|(bytes, highlight)| Some((bytes.start, highlight?)))
        .find_map(|(at, highlight)| {
            let face = Face::of_highlight(highlight);
            Some((ICONS.iter().position(|icon| *icon == face)?, at))
        })
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::{BufferId, Mode};
    use oso_core::frame::FrameSize;

    use super::*;

    const MARK: Option<Highlight> = Some(Highlight::SessionPromptMark);
    const BRIEF: Option<Highlight> = Some(Highlight::SessionBriefMark);
    const QUIET: Option<Highlight> = Some(Highlight::SessionQuiet);
    const TOOL: Option<Highlight> = Some(Highlight::SessionTool);
    const SHELL: Option<Highlight> = Some(Highlight::SessionIconShell);

    /// A window of 40 columns that shows a session's buffer.
    struct Setup {
        editor: Editor,
        id: BufferId,
        window: WindowId,
        screen: Screen,
        fills: TranscriptFills,
    }

    impl Setup {
        fn new() -> Self {
            let mut editor = Editor::default();
            editor.set_frame_size(FrameSize {
                rows: 24,
                columns: 40,
            });
            let id = editor.add_native_session_buffer("*claude: s*");
            editor.show(id);
            let window = editor.window().id();
            Self {
                editor,
                id,
                window,
                screen: Screen::default(),
                fills: TranscriptFills::default(),
            }
        }

        /// Puts `rows`, in `runs`, in place of what it shows.
        fn put(&mut self, rows: &str, runs: &[(usize, Option<Highlight>)]) {
            assert!(runs.iter().map(|run| run.0).sum::<usize>() <= rows.len());
            let end = self.editor.buffer(self.id).unwrap().text().len();
            self.editor.replace_native_rows(self.id, 0..end, rows, runs);
            self.fill();
        }

        fn fill(&mut self) {
            self.editor.screen_of(self.window, &mut self.screen);
            self.fills.fill(&self.editor, (self.window, &self.screen));
        }

        /// The first row, how many and how many columns of each of `rects`.
        fn bands(&self, rects: &[CellRect]) -> Vec<(usize, usize, usize)> {
            let text = self.editor.regions(self.window).unwrap().text;
            (rects.iter())
                .map(|r| (r.row - text.row, r.rows, text.columns - r.columns))
                .collect()
        }

        /// The row, column and columns of each chip of face `face`.
        fn chips(&self, face: Face) -> Vec<(usize, usize, usize)> {
            let text = self.editor.regions(self.window).unwrap().text;
            let icon = ICONS.iter().position(|icon| *icon == face).unwrap();
            (self.fills.icons[icon].iter())
                .map(|r| (r.row - text.row, r.column - text.column, r.columns))
                .collect()
        }
    }

    #[test]
    fn only_a_transcript_org_markdown_what_shows_them_the_spaces_and_gits_lists_have_styles() {
        let mut setup = Setup::new();
        let editor = &mut setup.editor;
        assert!(styled(editor.buffer(setup.id).unwrap()));
        let org = editor.add_internal_buffer("*org*", Mode::Org);
        assert!(styled(editor.buffer(org).unwrap()));
        // A review and a plan show Markdown's text (ADR 0351).
        for mode in [Mode::Markdown, Mode::Review, Mode::Plan] {
            let id = editor.add_internal_buffer("*md*", mode);
            assert!(styled(editor.buffer(id).unwrap()), "{mode:?}");
        }
        // The front space's name is bold (ADR 0140, as amended), and so are git's titles (ADR 0354).
        for mode in [
            Mode::Sessions,
            Mode::GitStatus,
            Mode::GitGraph,
            Mode::GitPr,
            Mode::GitPrList,
            Mode::GitIssue,
            Mode::GitIssueList,
            Mode::Request,
        ] {
            let id = editor.add_internal_buffer("*titles*", mode);
            assert!(styled(editor.buffer(id).unwrap()), "{mode:?}");
        }
        let file = editor.add_buffer(Buffer::from_text("a.rs", "fn a() {}"));
        let others = [
            file,
            editor.add_internal_buffer("*Help*", Mode::Fundamental),
        ];
        for id in others {
            assert!(!styled(editor.buffer(id).unwrap()));
        }
    }

    #[test]
    fn a_bar_or_a_band_is_where_oso_says_a_message_or_a_changed_line_is() {
        let mut setup = Setup::new();
        // A message of two lines and an empty one between, then a reply that says the same,
        // then a change.
        let rows = "〉a\n\n  b\n\n  〉 a\n    + x\n    - y\n";
        let runs = [
            (3, MARK),
            (2, None),
            (1, MARK),
            (2, MARK),
            (3, None),
            ("  〉 a\n".len(), None),
            (8, Some(Highlight::DiffAdded)),
            (7, Some(Highlight::DiffRemoved)),
        ];
        setup.put(rows, &runs);
        assert_eq!(setup.bands(&setup.fills.prompts), [(0, 3, 38)]);
        assert_eq!(setup.bands(&setup.fills.added), [(5, 1, 0)]);
        assert_eq!(setup.bands(&setup.fills.removed), [(6, 1, 0)]);
        // An agent's brief has its own bar.
        let runs = [(8, BRIEF), (1, None), (2, BRIEF), (2, None), (3, MARK)];
        setup.put("@ from a\n  b\n〉c\n", &runs);
        assert_eq!(setup.bands(&setup.fills.briefs), [(0, 2, 38)]);
        assert_eq!(setup.bands(&setup.fills.prompts), [(2, 1, 38)]);
        // Each row a line goes on in has it, and none once the text went left.
        let long = format!("〉{}\n", "word ".repeat(20));
        setup.editor.set_wraps(setup.id, true);
        setup.put(&long, &[(3, MARK), (100, None)]);
        assert_eq!(setup.bands(&setup.fills.prompts), [(0, 3, 38)]);
        setup.editor.set_wraps(setup.id, false);
        setup.put(&long, &[(3, MARK), (100, None)]);
        assert_eq!(setup.bands(&setup.fills.prompts), [(0, 1, 38)]);
        assert!(setup.editor.scroll_view_sideways(setup.window, 1));
        setup.fill();
        assert!(setup.fills.prompts.is_empty());
    }

    /// The person's message alone has one, in one piece: not an agent's brief, nor a reply.
    #[test]
    fn the_persons_message_has_a_band_as_wide_as_the_text() {
        let mut setup = Setup::new();
        let words = "word ".repeat(12);
        let rows = format!("〉{words}\n\n  b\n\n  Yes.\n@ from a\n");
        let runs = [
            (3, MARK),
            (words.len() + 1, None),
            (1, MARK),
            (2, MARK),
            (2, None),
            (1, None),
            ("  Yes.\n".len(), None),
            (1, BRIEF),
        ];
        setup.editor.set_wraps(setup.id, true);
        // The long line's two rows, the empty line and the last: to the window's edge.
        setup.put(&rows, &runs);
        assert_eq!(setup.bands(&setup.fills.said), [(0, 4, 0)]);
        assert_eq!(setup.bands(&setup.fills.prompts), [(0, 4, 38)]);
        assert_eq!(setup.fills.briefs.len(), 1);
        // To the limit the text wraps at, which a narrower window has no use for.
        setup.editor.set_session_text_width(Some(20));
        setup.fill();
        let columns = setup.editor.regions(setup.window).unwrap().text.columns;
        let [band] = setup.fills.said[..] else {
            panic!("{:?}", setup.fills.said);
        };
        assert_eq!((band.columns, band.rows > 4), (20, true));
        setup.editor.set_session_text_width(Some(400));
        setup.fill();
        assert_eq!(setup.bands(&setup.fills.said), [(0, 4, 0)]);
        // With no wrapping there is no limit, and it stays as the text goes left.
        setup.editor.set_session_text_width(Some(20));
        setup.editor.set_wraps(setup.id, false);
        setup.fill();
        assert!(setup.editor.scroll_view_sideways(setup.window, 1));
        setup.fill();
        assert_eq!(setup.fills.said[0].columns, columns);
        assert!(setup.fills.prompts.is_empty());
    }

    /// A change's bands stop where the text does, as the person's band, and move with it when it is
    /// centred (ADR 0327, "The text's place, as amended").
    #[test]
    fn a_changes_bands_are_as_wide_as_the_text_and_where_it_is() {
        let mut setup = Setup::new();
        let rows = "  〉 a\n    + x\n    - y\n";
        let runs = [
            ("  〉 a\n".len(), None),
            (8, Some(Highlight::DiffAdded)),
            (7, Some(Highlight::DiffRemoved)),
        ];
        setup.editor.set_wraps(setup.id, true);
        setup.editor.set_session_text_width(Some(20));
        setup.put(rows, &runs);
        let text = setup.editor.regions(setup.window).unwrap().text;
        let spans = |rects: &[CellRect]| -> Vec<(usize, usize)> {
            rects.iter().map(|r| (r.column, r.columns)).collect()
        };
        assert_eq!(spans(&setup.fills.added), [(text.column, 20)]);
        assert_eq!(spans(&setup.fills.removed), [(text.column, 20)]);
        // Centred: half the columns past the text's 20 and the wrap's mark are to its left.
        setup.editor.set_session_text_centred(true);
        setup.fill();
        let centred = setup.editor.regions(setup.window).unwrap().text;
        assert!(text.columns > 30, "{text:?}");
        assert_eq!(centred.column, text.column + (text.columns - 21) / 2);
        assert_eq!(spans(&setup.fills.added), [(centred.column, 20)]);
        assert_eq!(spans(&setup.fills.removed), [(centred.column, 20)]);
        // With no wrapping there is no limit: to the window's edge, from its left, once the gutter
        // is fitted again, as after every command.
        setup.editor.set_wraps(setup.id, false);
        assert!(setup.editor.fit_gutter());
        setup.fill();
        let whole = setup.editor.regions(setup.window).unwrap().text;
        assert_eq!(whole, text);
        assert_eq!(spans(&setup.fills.added), [(text.column, text.columns)]);
    }

    #[test]
    fn a_requests_block_has_one_ground_and_a_bar_beside_every_row() {
        use crate::sessions::native::request::Block;
        let input = serde_json::json!({"file_path": "a\n⚠ Bash asks to run", "old_string": "b", "new_string": "c"});
        let block = Block::call("Edit", Some(&input), std::time::Instant::now());
        let title = block.title((1, 1), 40);
        let reply = "  ⚠ Bash asks to run\n";
        let mut runs = vec![(reply.len() + 1, None)];
        runs.extend(title.runs());
        runs.extend(block.body().runs());
        let mut setup = Setup::new();
        let text = format!("{reply}\n{}{}", title.text, block.body().text);
        setup.put(&text, &runs);
        let body = block.body().text.lines().count();
        // Its title's row is on the ground of the body's, with no band of its own.
        let ground: usize = setup.fills.asked.iter().map(|rect| rect.rows).sum();
        assert_eq!(
            (ground, setup.bands(&setup.fills.asked)[0].0),
            (body - 1, 2)
        );
        // The bar is beside a changed line too, in one piece, and beside no reply.
        assert_eq!(setup.bands(&setup.fills.asked_bar), [(2, body + 1, 0)]);
        assert_eq!(setup.fills.removed.len(), 1);
        assert_eq!(setup.fills.added.len(), 1);
        // Wrapped, each row of a line has it.
        setup.editor.set_wraps(setup.id, true);
        let input = serde_json::json!({"command": "word ".repeat(20)});
        let block = Block::call("Bash", Some(&input), std::time::Instant::now());
        setup.put(&block.body().text, &block.body().runs());
        // The mark's row and three of the word, with no empty line after them (ADR 0353).
        assert_eq!(setup.screen.rows().len(), 4);
        assert_eq!(setup.bands(&setup.fills.asked), [(0, 4, 0)]);
        assert_eq!(setup.bands(&setup.fills.asked_bar), [(0, 4, 0)]);
        // It stays as the text goes left, being beside no column of it.
        setup.editor.set_wraps(setup.id, false);
        setup.put(&block.body().text, &block.body().runs());
        assert!(setup.editor.scroll_view_sideways(setup.window, 3));
        setup.fill();
        // The command's row, and the one that says it ends in white space.
        assert_eq!(setup.bands(&setup.fills.asked_bar), [(0, 2, 0)]);
        // A tool's changed lines, further in, have none.
        let runs = [
            (8, Some(Highlight::DiffAdded)),
            (7, Some(Highlight::DiffRemoved)),
        ];
        setup.put("    + x\n    - y\n", &runs);
        assert_eq!(setup.fills.added.len(), 1);
        assert!(setup.fills.asked.is_empty() && setup.fills.asked_bar.is_empty());
    }

    /// Reply `text` as its row renders it, under `depth` agents.
    fn reply(text: &str, depth: u8) -> crate::sessions::native::render::Rendered {
        use crate::sessions::native::rows::{Kind, Row};
        let row = Row {
            kind: Kind::Reply {
                text: text.to_owned(),
                streaming: true,
                cut: false,
            },
            depth,
            folded: false,
            gap: false,
            hidden: false,
            worked: None,
        };
        crate::sessions::native::render::render(&row, std::path::Path::new("/w"), 40)
    }

    /// The first row, how many, and the columns before and past each band of code.
    fn code_bands(setup: &Setup) -> Vec<(usize, usize, usize, usize)> {
        let text = setup.editor.regions(setup.window).unwrap().text;
        (setup.fills.code.iter())
            .map(|r| {
                let before = r.column - text.column;
                (
                    r.row - text.row,
                    r.rows,
                    before,
                    text.columns - before - r.columns,
                )
            })
            .collect()
    }

    /// The lines of a reply's code have it, from the code's column, empty ones and a line's other
    /// rows too, whether its fence is closed or not (ADR 0351).
    #[test]
    fn a_replys_code_has_a_band_from_its_first_column() {
        let mut setup = Setup::new();
        setup.editor.set_wraps(setup.id, true);
        let put = |setup: &mut Setup, text: &str, depth| {
            let drawn = reply(text, depth);
            setup.put(&drawn.text, &drawn.runs());
            drawn.text
        };
        // "a", an empty line, four rows of code, an empty line, "b".
        let text = put(
            &mut setup,
            "a\n```rust\nfn a()\n\n    b()\n}\n```\nb `c`\n",
            0,
        );
        assert_eq!(text, "  a\n\n  fn a()\n\n      b()\n  }\n\n  b c\n");
        assert_eq!(code_bands(&setup), [(2, 4, 2, 0)]);
        // Under an agent it starts past the guide, an empty line's too; not closed, it has it.
        let text = put(&mut setup, "```\na\n\nb", 1);
        assert_eq!(text, "│   a\n│\n│   b\n");
        assert_eq!(code_bands(&setup), [(0, 3, 4, 0)]);
        // Each row a line goes on in, and no wider than the text.
        setup.editor.set_session_text_width(Some(20));
        put(&mut setup, &format!("```\n{}\n```\n", "word ".repeat(7)), 0);
        assert!(setup.screen.rows()[1].column > 0, "it wraps");
        let columns = setup.editor.regions(setup.window).unwrap().text.columns;
        let [(0, rows, 2, past)] = code_bands(&setup)[..] else {
            panic!("{:?}", code_bands(&setup));
        };
        assert!(rows > 1);
        assert_eq!(past, columns - 20);
        // No row's text starts before the band, under an agent either.
        for depth in [0, 1] {
            put(
                &mut setup,
                &format!("```\n{}\n```\n", "word ".repeat(7)),
                depth,
            );
            let [(0, _, before, _)] = code_bands(&setup)[..] else {
                panic!("{:?}", code_bands(&setup));
            };
            let starts: Vec<usize> = (setup.screen.rows()[1..rows].iter())
                .map(|row| setup.screen.lead(row) + row.column - setup.screen.origin(row))
                .collect();
            assert!(
                starts.iter().all(|start| *start >= before),
                "{depth}: {starts:?}"
            );
        }
        // It goes left with the text, to the window's edge.
        setup.editor.set_session_text_width(None);
        setup.editor.set_wraps(setup.id, false);
        put(
            &mut setup,
            &format!("```\n{}\n```\n", "word ".repeat(20)),
            0,
        );
        for (by, before) in [(1, 1), (4, 0)] {
            assert!(setup.editor.scroll_view_sideways(setup.window, by));
            setup.fill();
            assert_eq!(code_bands(&setup), [(0, 1, before, 0)]);
        }
        // Two blocks of two depths, one right below the other, are two bands.
        let (one, two) = (reply("```\na", 0), reply("```\nb", 1));
        let mut runs = one.runs();
        runs.extend(two.runs());
        setup.put(&(one.text + &two.text), &runs);
        let _ = setup.editor.scroll_view_sideways(setup.window, -5);
        setup.fill();
        assert_eq!(setup.screen.left(), 0);
        assert_eq!(code_bands(&setup), [(0, 1, 2, 0), (1, 1, 4, 0)]);
    }

    /// A break marked as code's does not lead the search for a badge on to the next line.
    #[test]
    fn an_empty_line_of_code_takes_no_badge_of_the_row_below() {
        let mut setup = Setup::new();
        let code = reply("```\na\n\n", 0);
        assert_eq!(code.text, "  a\n\n");
        let mut runs = code.runs();
        runs.extend([(4, QUIET), (2, SHELL), (4, TOOL)]);
        setup.put(&format!("{}▸ $ Bash\n", code.text), &runs);
        assert_eq!(code_bands(&setup), [(0, 2, 2, 0)]);
        assert_eq!(setup.chips(Face::SessionIconShell), [(2, 2, 2)]);
    }

    /// Rows shorter than a cell, as blocks below lines may be, make a window hold more rows than
    /// its cells: the last ones have what is behind them too.
    #[test]
    fn the_last_rows_have_their_bands_where_a_window_shows_more_rows_than_cells() {
        use oso_core::display_map::Block;
        use oso_core::frame::PixelGrid;
        let mut setup = Setup::new();
        setup.editor.set_pixel_grid(PixelGrid::new(8.0, 20.0));
        let code = reply(&format!("```\n{}", "a\n".repeat(60)), 0);
        setup.put(&code.text, &code.runs());
        let cells = setup.editor.regions(setup.window).unwrap().text.rows;
        let blocks: Vec<Block> = (0..60)
            .map(|line| Block {
                line,
                height: 3,
                key: line as u64,
            })
            .collect();
        assert!(setup.editor.set_blocks(setup.id, 0..61, &blocks));
        // From the start, so that the last rows are lines of the code.
        setup.editor.current_mut().0.selections.move_primary(0);
        setup.editor.follow_cursor();
        setup.fill();
        let rows = setup.screen.in_view(cells);
        assert!(rows.len() > cells + 5, "{} in {cells}", rows.len());
        let lines: Vec<usize> = (rows.iter().enumerate())
            .filter(|(_, row)| row.block.is_none())
            .map(|(index, _)| index)
            .collect();
        let banded: Vec<usize> = (code_bands(&setup).iter())
            .flat_map(|(row, rows, ..)| *row..row + rows)
            .collect();
        assert_eq!(banded, lines);
    }

    /// The person's band and its bar are behind the room of their words, and of no other block
    /// (ADR 0354, step 4), in a window's last rows too.
    #[test]
    fn the_persons_band_and_bar_go_over_the_room_of_their_words_and_no_other_block() {
        use oso_core::display_map::Block;
        use oso_core::frame::PixelGrid;
        let mut setup = Setup::new();
        setup.editor.set_pixel_grid(PixelGrid::new(8.0, 20.0));
        let (mark, said) = (Highlight::SessionPromptMark, Highlight::SessionPrompt);
        let one = [(3, Some(mark)), (4, Some(said)), (1, None), (2, None)];
        let runs: Vec<_> = std::iter::repeat_n(one, 30).flatten().collect();
        setup.put(&"〉you\n\na\n".repeat(30), &runs);
        let block = |line, height, key| Block { line, height, key };
        let blocks: Vec<Block> = (0..30)
            .flat_map(|turn| {
                let line = turn * 3;
                [
                    block(line, 3, super::SAID_ROOM),
                    block(line + 1, 3, super::SAID_ROOM),
                    block(line + 2, 4, super::BARE_ROOM),
                ]
            })
            .collect();
        assert!(setup.editor.set_blocks(setup.id, 0..91, &blocks));
        setup.editor.current_mut().0.selections.move_primary(0);
        setup.editor.follow_cursor();
        setup.fill();
        // The words' row and the room below; the blank line; then the room above and the next's.
        let cells = setup.editor.regions(setup.window).unwrap().text.rows;
        let shown = setup.screen.in_view(cells).len();
        assert!(shown > cells + 10, "{shown} in {cells}");
        let mut wanted = vec![(0, 2, 0)];
        let mut at = 3;
        while at < shown {
            wanted.push((at, 1, 0));
            at += 3;
            if at < shown {
                wanted.push((at, 2.min(shown - at), 0));
            }
            at += 3;
        }
        assert_eq!(setup.bands(&setup.fills.said), wanted);
        let bars: Vec<_> = (setup.fills.prompts.iter())
            .map(|bar| bar.columns)
            .collect();
        assert_eq!(bars, vec![2; wanted.len()]);
        // The bar goes left with the text, over the room too.
        setup.editor.set_wraps(setup.id, false);
        assert!(
            !setup.editor.scroll_view_sideways(setup.window, 1) || {
                setup.fill();
                setup.fills.prompts.is_empty()
            }
        );
    }

    #[test]
    fn a_badge_has_a_chip_and_nothing_else_does() {
        let mut setup = Setup::new();
        // Claude's and a tool's short lines right before a tool's row, as `render` gives them.
        let rows = "  Done.\n\n▸ ✎ Edit\n    ok\n▸ $ Bash\n│     ok\n│ ▸ $ Bash\n";
        let runs = [
            (2, QUIET),
            (7, None),
            (4, QUIET),
            (4, Some(Highlight::SessionIconWrite)),
            (4, TOOL),
            (1, None),
            (6, QUIET),
            (1, None),
            (4, QUIET),
            (2, SHELL),
            (4, TOOL),
            (1, None),
            (10, QUIET),
            (1, None),
            (8, QUIET),
            (2, SHELL),
            (4, TOOL),
        ];
        setup.put(rows, &runs);
        assert_eq!(setup.chips(Face::SessionIconWrite), [(2, 2, 2)]);
        assert_eq!(setup.chips(Face::SessionIconShell), [(4, 2, 2), (6, 4, 2)]);
        // One that wraps has it on its first row only.
        setup.editor.set_wraps(setup.id, true);
        let wraps = format!("▸ $ Bash · {}\n", "x".repeat(60));
        setup.put(&wraps, &[(4, QUIET), (2, SHELL), (4, TOOL)]);
        assert!(setup.screen.rows()[0].continues);
        assert_eq!(setup.chips(Face::SessionIconShell), [(0, 2, 2)]);
        // It goes left with its row's text.
        setup.editor.set_wraps(setup.id, false);
        let wide = format!("{rows}{}\n", "x".repeat(200));
        setup.put(&wide, &runs);
        assert!(setup.editor.scroll_view_sideways(setup.window, 3));
        setup.fill();
        assert_eq!(setup.chips(Face::SessionIconWrite), [(2, 0, 1)]);
        assert_eq!(setup.chips(Face::SessionIconShell), [(4, 0, 1), (6, 1, 2)]);
        // Another buffer draws none, whatever its highlights.
        let other = (setup.editor).add_internal_buffer("*x*", oso_core::buffer::Mode::Fundamental);
        setup.editor.set_internal_text(other, "a\n");
        setup.editor.show(other);
        setup.fill();
        let fills = &setup.fills;
        assert!(fills.prompts.is_empty() && fills.briefs.is_empty());
        assert!(fills.added.is_empty() && fills.removed.is_empty());
        assert!(fills.icons.iter().all(Vec::is_empty));
    }

    /// Every badge has a chip. With no wildcard, so that a new one does not compile until it is
    /// placed.
    #[test]
    fn every_badge_has_a_chip() {
        use crate::sessions::native::render::{Face as RowFace, Icon};
        let mut icon = Some(Icon::Read);
        for chip in ICONS {
            let at = icon.unwrap();
            assert_eq!(Face::of_highlight(RowFace::Icon(at).highlight()), chip);
            icon = match at {
                Icon::Read => Some(Icon::Write),
                Icon::Write => Some(Icon::Shell),
                Icon::Shell => Some(Icon::Search),
                Icon::Search => Some(Icon::Agent),
                Icon::Agent => Some(Icon::Web),
                Icon::Web => Some(Icon::Task),
                Icon::Task => Some(Icon::Other),
                Icon::Other => None,
            };
        }
        assert_eq!(icon, None);
    }
}
