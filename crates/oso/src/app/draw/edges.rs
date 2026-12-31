//! The words on the edges of the float that takes the keys (ADR 0315): a view's title and a
//! request's source on its top edge, each centred on the edge over a chip there, and its keys on
//! its last row, inside its frame. A view's title is its buffer's name in the selected header's pill
//! (ADR 0300), or in the picture viewer the picture's, with its place among them at the edge's
//! right (ADR 0325); a request's source is the request accent's pill, and its whole edge is in that
//! accent. Words go only where the float has a row of padding for them. A question's keys are left of
//! its answers, on their row. A prompt on
//! the echo row says its keys at the row's end (ADR 0315, Q7). With them is the key a review's
//! header names for the list of its keys (ADR 0314, as amended).
//!
//! Must not depend on: key presses or commands. The keys' words are worked out before a frame,
//! when the float that takes the keys changes; a frame only reads them.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FloatFamily, FloatRegions};
use oso_core::minibuffer::{PromptLayout, cells_of};
use oso_render::{
    Bands, Edge, EdgeChip, Face, Layer, Lift, Pane, PaneContent, PaneId, PaneRows, Rules, Span,
};

use super::beneath::Asked;
use super::float::inside;
use crate::dispatch::Dispatcher;

mod asked;
mod owner;
mod says;

use asked::{Answers, questions};
use owner::{Owner, owner};
use says::{FIND, NARROW, ON_ONE, PULLS, QUESTIONS, QUESTIONS_END, USAGE};

/// The chips on a float's edges, its edge's face, and the chips of the keys on its last row, as its
/// panel takes them.
pub(in crate::app::draw) type EdgeFrame<'a> = (&'a [EdgeChip], Face, &'a [(CellRect, Face)]);

/// The names of the browser's lists, by which their floats' edges name their keys.
pub(in crate::app) const PAGES: &str = "*Pages*";
pub(in crate::app) const DOWNLOADS: &str = "*Downloads*";
pub(in crate::app) const BOOKMARKS: &str = "*Bookmarks*";

/// The most keys an edge names.
const MAX_KEYS: usize = 8;

/// What the picture viewer says of the picture it shows (ADR 0325).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct PictureSays {
    /// Its name, as its label gives it.
    pub(in crate::app) name: String,
    /// Its place among the others, `3 / 6`.
    pub(in crate::app) place: String,
    /// Whether there is one before it, and one after it.
    pub(in crate::app) beside: [bool; 2],
}

/// The keys of the float that takes the keys, and what each does, kept from frame to frame; and
/// what the picture viewer says, while it is open.
#[derive(Default)]
pub(super) struct EdgeKeys {
    owner: Owner,
    keys: Vec<(String, &'static str)>,
    /// Whether the last key, which closes the float, stays where not all fit.
    keeps_last: bool,
    /// The review the person types in, and its key for the list of its keys.
    review: Option<(BufferId, Option<String>)>,
    /// What the list of pull requests shows, which the host gives before a frame.
    pulls: Option<PullsShown>,
    /// Whether a decline of the questions whose float shows ends the turn, which the host gives before a
    /// frame.
    ends_turn: bool,
    picture: Option<PictureSays>,
    /// The key that puts in the name alone of the completion popup's selected row, while it has one.
    name_alone: Option<String>,
    /// The key that goes on to the next place to fill in or puts in the popup's row, and which of them it
    /// does, while the popup is open over such a place.
    tab: Option<(String, &'static str)>,
}

/// What a space's list of pull requests shows (ADR 0243), by which its edge's keys are dim and
/// its bar is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) struct PullsShown {
    /// Every open space's, not one's.
    pub(in crate::app) all: bool,
    /// Whether one is chosen: there is none in an empty list.
    pub(in crate::app) on_one: bool,
}

impl PullsShown {
    /// Whether the key that does `verb` does nothing now.
    fn dims(self, verb: &str) -> bool {
        (!self.on_one && ON_ONE.contains(&verb)) || (self.all && verb == "add")
    }
}

impl EdgeKeys {
    /// The keys of a query-replace under way, and what each does; none otherwise.
    pub(super) fn replace(&self) -> &[(String, &'static str)] {
        match self.owner {
            Owner::Replace => &self.keys,
            _ => &[],
        }
    }

    /// Takes what the list of pull requests shows, if one is open, before [`Self::update`].
    pub(super) fn take_pulls(&mut self, pulls: Option<PullsShown>) {
        if pulls.map(|pulls| pulls.all) != self.pulls.map(|pulls| pulls.all) {
            self.owner = Owner::None;
        }
        self.pulls = pulls;
    }

    /// Takes whether declining the questions whose float shows ends the turn, before [`Self::update`].
    pub(super) fn take_ends_turn(&mut self, ends: bool) {
        if ends != self.ends_turn {
            self.owner = Owner::None;
        }
        self.ends_turn = ends;
    }

    /// Works the keys out again when the float that takes the keys changed, as `dispatcher`
    /// binds them where the person types now, and takes in what the picture viewer says.
    pub(super) fn update(
        &mut self,
        editor: &Editor,
        dispatcher: &Dispatcher,
        picture: Option<&PictureSays>,
    ) {
        if self.picture.as_ref() != picture {
            self.picture = picture.cloned();
        }
        self.name_alone = (editor.completion_popup_names())
            .then(|| dispatcher.edge_key(editor, "M-RET", "completion-popup-insert-name"))
            .flatten();
        let on = editor.completion_popup_tab_goes_on();
        self.tab = (editor.completion_popup().is_some() && editor.snippet_filling())
            .then(|| dispatcher.edge_key(editor, "TAB", "completion-popup-insert-or-next"))
            .flatten()
            .map(|key| (key, if on { "next" } else { "insert" }));
        let typed_in = editor.current().0.buffer();
        if editor.review_of(typed_in).is_none() {
            self.review = None;
        } else if !matches!(self.review, Some((of, _)) if of == typed_in) {
            let (key, command) = REVIEW_HELP;
            self.review = Some((typed_in, dispatcher.edge_key(editor, key, command)));
        }
        let (owner, mut says) = owner(editor);
        if owner == self.owner {
            return;
        }
        if matches!(owner, Owner::Prompt(id) if dispatcher.page_find() == Some(id)) {
            says = FIND;
        }
        if matches!(owner, Owner::Prompt(id) if dispatcher.page_narrowing() == Some(id)) {
            says = NARROW;
        }
        if self.ends_turn && says == QUESTIONS {
            says = QUESTIONS_END;
        }
        self.owner = owner;
        self.keeps_last = says == PULLS || says == USAGE;
        self.keys.clear();
        for &(key, command, verb) in says.iter().take(MAX_KEYS) {
            if let Some(key) = dispatcher.edge_key(editor, key, command) {
                let back = command == "space-pulls-all" && self.pulls.is_some_and(|on| on.all);
                self.keys
                    .push((key, if back { "this space" } else { verb }));
            }
        }
    }

    /// The keys the completion popup's edge names, and what they do (ADR 0379): the one that goes on to the
    /// next place to fill in or puts in the row, and the one for its selected row's name alone.
    pub(super) fn popup(&self) -> [Option<(&str, &'static str)>; 2] {
        let tab = self.tab.as_ref().map(|(key, does)| (key.as_str(), *does));
        [
            tab,
            self.name_alone.as_deref().map(|key| (key, "name only")),
        ]
    }

    /// The key the header of the review the person types in names for the list of its keys.
    pub(super) fn help(&self) -> Option<&str> {
        self.review.as_ref().and_then(|(_, key)| key.as_deref())
    }

    /// What the picture viewer says, while its float is the one open.
    pub(super) fn picture(&self, editor: &Editor) -> Option<&PictureSays> {
        let shows = editor.buffer_float_family() == FloatFamily::Picture;
        self.picture.as_ref().filter(|_| shows)
    }
}

/// A review's default key for the list of its keys, and the command it runs.
const REVIEW_HELP: (&str, &str) = ("?", "describe-mode");

/// Which words a chip holds.
#[derive(Clone, Copy)]
enum Words {
    Title,
    Source,
}

/// The words on the edges of the float that takes the keys, for one frame.
pub(super) struct Edges<'a> {
    /// Whether they are the prompt's float's, not the buffer float's.
    prompt: bool,
    /// The face of the float's edge.
    edge: Face,
    chips: [EdgeChip; 2],
    words: [Words; 2],
    count: usize,
    title: [Span<'a>; 1],
    source: [Span<'a>; 2],
    source_pill: Option<Face>,
    keys: [Span<'a>; 4 * MAX_KEYS],
    key_spans: usize,
    /// Whether the last key stays where not all fit, and those before it leave first.
    keeps_last: bool,
    /// Where the title is instead, on the float's first row, inside its frame: a call's questions'
    /// (ADR 0353).
    first: Option<CellRect>,
    /// Whether it is a call's questions' float, and what its keys' row says of its answers then.
    asked: bool,
    answers: Answers<'a>,
    /// Where the keys go on the one row a prompt reads on, the echo row (ADR 0315, Q7) or a
    /// page's ask line (ADR 0323), if they do.
    on_row: Option<CellRect>,
    /// Where that row is drawn.
    on_rows: PaneRows<'static>,
}

/// Its edges' words as rows of spans, one a chip, and the keys on the echo row.
pub(super) struct EdgeLines<'a> {
    rows: [[&'a [Span<'a>]; 1]; 2],
    on_row: [&'a [Span<'a>]; 1],
    first: [&'a [Span<'a>]; 1],
    left: [&'a [Span<'a>]; 1],
}

/// The cells the keys on the echo row keep from what is before them.
const ROW_GAP: usize = 2;

/// The columns words keep from the float's corners.
const CORNER: usize = 2;

impl<'a> Edges<'a> {
    /// No words, for a prompt: what [`Edges::of`] fills.
    fn empty() -> Self {
        let blank = || Span {
            text: "",
            face: Face::Prompt,
        };
        let none = CellRect {
            row: 0,
            column: 0,
            rows: 0,
            columns: 0,
        };
        Self {
            prompt: true,
            edge: Face::FloatEdge,
            chips: [EdgeChip {
                cells: none,
                edge: Edge::Top,
                pill: None,
            }; 2],
            words: [Words::Title; 2],
            count: 0,
            title: [blank()],
            source: [blank(), blank()],
            source_pill: None,
            keys: std::array::from_fn(|_| blank()),
            key_spans: 0,
            keeps_last: false,
            first: None,
            asked: false,
            answers: Answers::default(),
            on_row: None,
            on_rows: PaneRows::Grid,
        }
    }

    /// The words on the edges of the float that takes the keys, if one shows: the prompt's, or
    /// else the buffer float's unless `menu_shown` hides it; with the keys `keys` names for it, and
    /// `asked`, what a call's questions' float says beside its text.
    pub(super) fn of(
        editor: &'a Editor,
        (keys, asked): (&'a EdgeKeys, &'a Asked),
        menu_shown: bool,
    ) -> Option<Self> {
        let mut edges = Self::empty();
        let mut question = None;
        let mut on_row = None;
        // Under a prompt on its first row, a buffer float's edge names the prompt's keys.
        let floating = editor.prompt().filter(|_| !editor.prompt_in_float());
        let (regions, anchor, owner) = if let Some(prompt) = floating {
            let layout = editor.prompt_layout()?;
            let one_row = editor.prompt_on_echo_row() || editor.prompt_on_ask_line();
            on_row = one_row.then_some(layout);
            let regions = layout.regions;
            question = prompt.kind().is_question().then_some(layout);
            if editor.prompt_source(prompt.id()).is_some() {
                edges.edge = Face::SessionAlert;
            }
            // The prompt's layout says whether its source's chip has room: where it has none,
            // the label names the asker (ADR 0315, as amended).
            if let Some((cells, source)) = editor.prompt_source_chip() {
                edges.request(source);
                let pill = Some(Face::SessionAlertLit);
                edges.push(cells, Edge::Top, pill, Words::Source);
            }
            (regions, layout.anchor, Owner::Prompt(prompt.id()))
        } else {
            let id = editor.buffer_float().filter(|_| !menu_shown)?;
            let (_, _, regions) = editor.buffer_float_shown()?;
            edges.prompt = false;
            let picture = keys.picture(editor);
            edges.title = [Span {
                text: match picture {
                    Some(picture) => &picture.name,
                    None => editor.buffer(id)?.name(),
                },
                face: Face::Modeline,
            }];
            if let Some(picture) = picture {
                edges.source[1] = Span {
                    text: &picture.place,
                    face: Face::Prompt,
                };
            }
            // A call's questions have their title and their keys inside the frame (ADR 0353).
            if questions(editor, id) {
                edges.title_inside(&asked.title, &regions);
            }
            let anchor = editor.float_anchor(editor.buffer_float_family());
            let owner = (editor.prompt()).map_or(Owner::Float(id), |asks| Owner::Prompt(asks.id()));
            (regions, anchor, owner)
        };
        if keys.owner == owner {
            edges.name_keys(keys);
        }
        match on_row {
            Some(layout) => edges.place_on_row(layout),
            None => {
                edges.place(&regions, anchor);
                edges.place_keys(&regions, question);
                edges.say_left(asked, &regions);
            }
        }
        Some(edges)
    }

    /// Puts `keys`' keys and what each does in its words, dim where one does nothing now.
    fn name_keys(&mut self, keys: &'a EdgeKeys) {
        let pulls = keys.pulls.filter(|_| !self.prompt);
        self.keeps_last = keys.keeps_last;
        for (key, verb) in &keys.keys {
            let faces = if pulls.is_some_and(|pulls| pulls.dims(verb)) {
                [Face::LineNumber; 2]
            } else {
                [Face::Key, Face::Prompt]
            };
            let words = [
                (key.as_str(), faces[0]),
                (" ", Face::Prompt),
                (verb, faces[1]),
                ("  ", Face::Prompt),
            ];
            for (at, (text, face)) in words.into_iter().enumerate() {
                self.keys[self.key_spans + at] = Span { text, face };
            }
            self.key_spans += words.len();
        }
    }

    /// Places the keys at the end of the one row `layout` reads on, past all it shows, as many
    /// of them as fit there after a gap (ADR 0315, Q7).
    fn place_on_row(&mut self, layout: &PromptLayout) {
        let row = layout.regions.outer;
        let end = row.column + row.columns;
        let parts = [layout.label_cells, layout.input, layout.message];
        let from = (parts.iter().chain(&layout.keys).chain(&layout.verbs))
            .filter(|cells| cells.columns > 0)
            .map(|cells| cells.column + cells.columns)
            .max()
            .unwrap_or(row.column);
        let room = end.saturating_sub(from + ROW_GAP);
        while self.key_spans > 0 && cells(&self.keys[..self.key_spans - 1]) > room {
            self.key_spans -= 4;
        }
        if self.key_spans > 0 {
            let width = cells(&self.keys[..self.key_spans - 1]);
            self.on_row = Some(row_of(row, row.row, end - width, width));
        }
    }

    /// A request's: its `source`, a mark and words, on its top edge, and its edge, in the
    /// request accent.
    fn request(&mut self, source: [&'a str; 2]) {
        self.edge = Face::SessionAlert;
        self.source_pill = Some(Face::SessionAlertLit);
        self.source = source.map(|text| Span {
            text,
            face: Face::SessionAlertLit,
        });
    }

    /// Places the chips along `regions`' rows of padding, where the words fit and `anchor`, which
    /// the float's pane is cut to, has room for the half of a chip past the edge. On the frame's
    /// top row a chip stays on its row.
    fn place(&mut self, regions: &FloatRegions, anchor: CellRect) {
        let outer = regions.outer;
        let room = outer.columns.saturating_sub(2 * CORNER);
        let above = outer.row == 0 || outer.row > anchor.row;
        let top = above && regions.inner.row > outer.row;
        let title = cells(&self.title);
        if top && !self.asked && title > 0 && title <= room {
            let cells = row_of(outer, outer.row, outer.column + CORNER, title);
            self.push(cells, Edge::Top, Some(Face::Modeline), Words::Title);
        }
        let source = cells(&self.source);
        // A prompt's is placed as its layout says.
        if !self.prompt && top && source > 0 && title + source + 2 <= room {
            let column = outer.column + outer.columns - CORNER - source;
            let cells = row_of(outer, outer.row, column, source);
            self.push(cells, Edge::Top, self.source_pill, Words::Source);
        }
    }

    /// Places the keys on the float's last row, inside its frame, at `regions`' text's left: the row
    /// below what it shows, or for a `question` that of its own keys, past what it says there, as
    /// many as leave a gap before those.
    fn place_keys(&mut self, regions: &FloatRegions, question: Option<&PromptLayout>) {
        let inner = regions.inner;
        let (row, from, room) = match question {
            // With no room for its keys' row, a question's label is on it.
            Some(_) if inner.rows <= 1 => return,
            Some(layout) => {
                let (said, chips) = (layout.message, layout.keys[0]);
                let from = if said.columns > 0 {
                    said.column + said.columns + ROW_GAP
                } else {
                    inner.column
                };
                (chips.row, from, chips.column.saturating_sub(from + ROW_GAP))
            }
            None => match regions.keys_row() {
                Some(row) => (row, inner.column, inner.columns),
                None => return,
            },
        };
        // The last key's gap after it is no part of the row.
        while self.key_spans > 0 && cells(&self.keys[..self.key_spans - 1]) > room {
            if self.keeps_last && self.key_spans > 4 {
                for at in self.key_spans - 4..self.key_spans {
                    self.keys.swap(at - 4, at);
                }
            }
            self.key_spans -= 4;
        }
        if self.key_spans > 0 {
            let width = cells(&self.keys[..self.key_spans - 1]);
            self.on_row = Some(row_of(inner, row, from, width));
        }
        if question.is_none() {
            let inside = if self.prompt {
                inside::of_prompt(regions, false)
            } else {
                inside::of_view(regions, self.asked)
            };
            self.on_rows = inside::keys_rows(&inside);
        }
    }

    fn push(&mut self, cells: CellRect, edge: Edge, pill: Option<Face>, words: Words) {
        self.chips[self.count] = EdgeChip { cells, edge, pill };
        self.words[self.count] = words;
        self.count += 1;
    }

    /// The chips and the edge's face for the prompt's float, if `prompt`, or else for the
    /// buffer float's: none, and [`Face::FloatEdge`], for a float the words are not on.
    pub(super) fn frame(edges: Option<&'a Self>, prompt: bool) -> EdgeFrame<'a> {
        match edges {
            Some(edges) if edges.prompt == prompt => (
                &edges.chips[..edges.count],
                edges.edge,
                edges.answers.ready.as_slice(),
            ),
            _ => (&[], Face::FloatEdge, &[]),
        }
    }

    /// Its words as rows.
    pub(super) fn lines(&'a self) -> EdgeLines<'a> {
        let keys = &self.keys[..self.key_spans.saturating_sub(1)];
        let rows = self.words.map(|words| -> [&'a [Span<'a>]; 1] {
            match words {
                Words::Title => [&self.title[..]],
                Words::Source => [&self.source[..]],
            }
        });
        EdgeLines {
            rows,
            on_row: [keys],
            first: [&self.title],
            left: [self.answers.count.as_slice()],
        }
    }

    /// Where the frame's cell `(0, 0)` is on the grid its words are on under cards: their
    /// float's (ADR 0315).
    pub(super) fn origin(&self, editor: &Editor) -> [u32; 2] {
        if self.prompt {
            editor.selected_origin()
        } else {
            editor.float_origin(editor.buffer_float_family())
        }
    }

    /// Adds a pane for each chip's words to `list`, centred on its edge.
    pub(super) fn panes(&'a self, lines: &'a EdgeLines<'a>, list: &mut Vec<Pane<'a>>) {
        for (index, chip) in self.chips[..self.count].iter().enumerate() {
            let (id, rows) = (index as u32, PaneRows::OnEdge(chip.edge));
            list.push(words_pane(id, chip.cells, rows, &lines.rows[index]));
        }
        let rows = [
            (2, self.first, PaneRows::Grid, &lines.first),
            (3, self.on_row, self.on_rows, &lines.on_row),
            (4, self.answers.at, self.on_rows, &lines.left),
        ];
        for (id, cells, placed, line) in rows {
            let Some(region) = cells else {
                continue;
            };
            list.push(words_pane(id, region, placed, line));
        }
    }
}

/// The first id of an edge's panes.
const EDGE_PANES: u32 = 1 << 26;

/// The pane of an edge's words, `lines`, numbered `id` among them, at `region`.
fn words_pane<'a>(
    id: u32,
    region: CellRect,
    rows: PaneRows<'a>,
    lines: &'a [&'a [Span<'a>]],
) -> Pane<'a> {
    Pane {
        id: PaneId(EDGE_PANES + id),
        region,
        layer: Layer::FLOAT_CONTENT,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows,
        content: PaneContent::Lines(lines),
        dim: 0.0,
        lift: Lift::NONE,
    }
}

/// The cells of `spans`.
fn cells(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|span| cells_of(span.text)).sum()
}

/// `columns` cells on `row` from `column`, inside `outer`.
fn row_of(outer: CellRect, row: usize, column: usize, columns: usize) -> CellRect {
    CellRect {
        row,
        column,
        rows: 1,
        columns: columns.min(outer.column + outer.columns - column),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use oso_core::buffer::Mode;
    use oso_core::complete::Candidate;
    use oso_core::editor::{CompletionStyle, Editor};
    use oso_core::frame::{Bound, CellRect, FloatPlace, FrameSize, Percent};
    use oso_core::minibuffer::Kind;
    use oso_render::{Edge, Face};

    use super::{Asked, EdgeKeys, Edges, PictureSays, PullsShown};
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    use super::{BOOKMARKS, DOWNLOADS, PAGES};
    use crate::dispatch::Dispatcher;

    /// Of a float that shows no questions.
    static NONE: Asked = Asked {
        title: String::new(),
        marked: 0..0,
        count: String::new(),
        ready: false,
    };

    fn editor() -> Editor {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 42,
            columns: 120,
        });
        editor
    }

    /// Each chip's words, its edge, its pill and its row.
    type Chip = (String, Edge, Option<Face>, usize);

    /// The words of each chip, and where each is, the keys' words and their row, and the float's
    /// edge's face.
    fn said(editor: &Editor) -> (Vec<Chip>, (String, Option<usize>), Face) {
        let mut keys = EdgeKeys::default();
        keys.update(editor, &Dispatcher::new(), None);
        let edges = Edges::of(editor, (&keys, &NONE), false).unwrap();
        let lines = edges.lines();
        let chips = (edges.chips[..edges.count].iter().zip(&lines.rows))
            .map(|(chip, row)| {
                let text: String = row[0].iter().map(|span| span.text).collect();
                (text, chip.edge, chip.pill, chip.cells.row)
            })
            .collect();
        let keys = lines.on_row[0].iter().map(|span| span.text).collect();
        (
            chips,
            (keys, edges.on_row.map(|cells| cells.row)),
            edges.edge,
        )
    }

    #[test]
    fn a_list_says_its_keys_on_the_row_below_it_inside_its_frame() {
        let mut editor = editor();
        let items: Arc<[Candidate]> = Arc::from([Candidate::new("undo", "", "")]);
        editor.open_completion("M-x ", "commands", items).unwrap();
        let regions = editor.prompt_layout().unwrap().regions;
        let (chips, keys, edge) = said(&editor);
        assert_eq!(chips, []);
        let row = regions.candidates.row + regions.candidates.rows;
        let words = "RET choose  TAB insert  C-g leave".to_owned();
        assert_eq!(keys, (words, Some(row)));
        assert!(row < regions.outer.row + regions.outer.rows);
        assert_eq!(edge, Face::FloatEdge);
    }

    #[test]
    fn an_agent_s_question_names_its_asker_on_the_top_edge_in_the_request_accent() {
        let mut editor = editor();
        let id = editor
            .ask_for_agent("Save over notes.md?", "save-buffer", ["save", "keep"])
            .unwrap();
        editor.name_prompt_agent(id, "worker-3");
        editor.open_waiting_prompt().unwrap();
        let layout = editor.prompt_layout().unwrap();
        let outer = layout.regions.outer;
        let (chips, keys, edge) = said(&editor);
        assert_eq!(edge, Face::SessionAlert);
        assert_eq!(
            chips[0],
            (
                "◆ Agent worker-3".to_owned(),
                Edge::Top,
                Some(Face::SessionAlertLit),
                outer.row
            )
        );
        assert_eq!(chips.len(), 1);
        // On its answers' row, left of them.
        let answers = layout.keys[0];
        assert_eq!(keys, ("? details  C-g leave".to_owned(), Some(answers.row)));
    }

    /// Whether the cells of `a` and `b` share one.
    fn meet(a: CellRect, b: CellRect) -> bool {
        let along = |a: usize, a_len: usize, b: usize, b_len: usize| a < b + b_len && b < a + a_len;
        along(a.row, a.rows, b.row, b.rows) && along(a.column, a.columns, b.column, b.columns)
    }

    /// Frames from too small for a float's room to larger than it needs.
    fn frames() -> impl Iterator<Item = (usize, usize)> {
        let rows = [4, 5, 6, 7, 8, 10, 14, 22, 26, 42];
        (rows.into_iter()).flat_map(|rows| (8..160).step_by(7).map(move |columns| (rows, columns)))
    }

    /// In no frame are a prompt's keys on the cells of another part of it, whatever it says, as
    /// panes of one layer never are: an agent's question says something while it takes no answer
    /// yet, and any does after a key that answers nothing.
    #[test]
    fn a_prompt_s_keys_are_never_on_another_part_of_it() {
        let agent = |editor: &mut Editor| {
            (editor.ask_for_agent("Save over notes.md?", "save-buffer", ["save", "keep"])).unwrap();
            editor.open_waiting_prompt().unwrap();
        };
        let own = |editor: &mut Editor| {
            editor.ask("Save over notes.md?", "save-buffer").unwrap();
        };
        let text = |editor: &mut Editor| {
            let kind = Kind::Text { history: None };
            editor.open_prompt("Say: ", kind).unwrap();
        };
        let list = |editor: &mut Editor| {
            let items: Arc<[Candidate]> = Arc::from([Candidate::new("undo", "", "")]);
            let style = CompletionStyle {
                preview: true,
                ..CompletionStyle::default()
            };
            (editor.open_completion_as("Mark: ", "marks", items, style)).unwrap();
        };
        let date = |editor: &mut Editor| {
            let day = oso_core::date::Date::new(2026, 12, 24).unwrap();
            editor.open_date_prompt("Day: ", day, day).unwrap();
        };
        let dispatcher = Dispatcher::new();
        let asks: [&dyn Fn(&mut Editor); 5] = [&agent, &own, &text, &list, &date];
        let long = "x".repeat(200);
        let says = ["Answer y or n", "Agent: wait a moment, then answer", &long];
        for (rows, columns) in frames() {
            for (at, ask) in asks.iter().enumerate() {
                let mut editor = Editor::default();
                editor.set_frame_size(FrameSize { rows, columns });
                ask(&mut editor);
                let mut keys = EdgeKeys::default();
                keys.update(&editor, &dispatcher, None);
                for says in says {
                    editor.prompt_says(says);
                    let Some(on_row) = Edges::of(&editor, (&keys, &NONE), false).unwrap().on_row
                    else {
                        continue;
                    };
                    let layout = editor.prompt_layout().unwrap();
                    let regions = &layout.regions;
                    let parts = [layout.label_cells, layout.input, layout.message];
                    let list = [layout.count, regions.candidates, regions.preview];
                    let answers = layout.keys.iter().chain(&layout.verbs);
                    for part in parts.iter().chain(&list).chain(answers) {
                        assert!(
                            !meet(on_row, *part),
                            "prompt {at}, {says:?} in {rows} by {columns}: {on_row:?} on {part:?}"
                        );
                    }
                }
            }
        }
    }

    /// The keys of a float that shows a buffer are never on the rows it shows.
    #[test]
    fn a_view_s_keys_are_never_on_its_text() {
        let bound = |max| Bound {
            max,
            share: Percent::new(100),
            least: 0,
        };
        let dispatcher = Dispatcher::new();
        for (rows, columns) in frames() {
            let mut editor = Editor::default();
            editor.set_frame_size(FrameSize { rows, columns });
            let id = editor.add_internal_buffer("*results*", Mode::Fundamental);
            let place = FloatPlace::Centred {
                columns: bound(80),
                rows: bound(20),
            };
            editor.open_buffer_float(id, place).unwrap();
            let mut keys = EdgeKeys::default();
            keys.update(&editor, &dispatcher, None);
            let on_row = Edges::of(&editor, (&keys, &NONE), false).and_then(|edges| edges.on_row);
            let inner = editor.buffer_float_layout().unwrap().inner;
            assert!(
                !on_row.is_some_and(|on_row| meet(on_row, inner)),
                "{rows} by {columns}"
            );
        }
    }

    /// Past what it says there are as many of its keys as fit, and all of them once it is gone.
    #[test]
    fn a_question_that_says_something_has_the_keys_that_fit_after_it() {
        let mut editor = editor();
        editor
            .ask_for_agent("Save over notes.md?", "save-buffer", ["save", "keep"])
            .unwrap();
        editor.open_waiting_prompt().unwrap();
        assert_eq!(said(&editor).1.0, "? details  C-g leave");
        editor.prompt_says("Agent: wait, then answer");
        assert_eq!(said(&editor).1.0, "? details");
        let layout = editor.prompt_layout().unwrap();
        assert_eq!(said(&editor).1.1, Some(layout.message.row));
        editor.prompt_says("x".repeat(200));
        assert_eq!(said(&editor).1, (String::new(), None), "no key fits");
        // One of oso's own, after a key that answers nothing.
        let mut editor = super::tests::editor();
        editor.ask("Save over notes.md?", "save-buffer").unwrap();
        editor.prompt_says("Answer y or n");
        assert_eq!(said(&editor).1.0, "C-g leave");
        editor.set_frame_size(FrameSize {
            rows: 42,
            columns: 40,
        });
        editor.prompt_says("Answer y or n");
        assert_eq!(
            said(&editor).1,
            (String::new(), None),
            "nor on a narrow one"
        );
    }

    /// Whether the prompt's float shows `words` whole, on a chip or in its label's rows.
    fn shows(editor: &Editor, words: &str) -> bool {
        let layout = editor.prompt_layout().unwrap();
        let label = editor.shown_label(editor.prompt().unwrap());
        let rows = match (layout.label.first(), layout.label.last()) {
            (Some(first), Some(last)) => &label[first.start..last.end],
            _ => "",
        };
        rows.contains(words) || said(editor).0.iter().any(|chip| chip.0.contains(words))
    }

    /// A page's question names its site in every frame: on the chip, or in its words where the
    /// chip has no room, beside it or above it (ADR 0315, as amended).
    #[test]
    fn a_page_s_question_names_its_site_where_its_chip_has_no_room() {
        let long = format!("{}.example", "a".repeat(80));
        for (host, rows, columns) in [
            ("bank.example", 42, 120),
            (long.as_str(), 42, 120),
            ("accounts.a-longer-name.bank.example", 42, 48),
            ("bank.example", 8, 120),
        ] {
            let mut editor = editor();
            editor.set_frame_size(FrameSize { rows, columns });
            let says = format!("Page {host} says: ");
            let id = editor.ask(format!("{says}Go on?"), "save-buffer").unwrap();
            editor.set_prompt_source(id, &format!("Page {host}"), &says);
            assert!(shows(&editor, host), "{host} in {rows} by {columns}");
            assert!(shows(&editor, "Go on?"), "{host} in {rows} by {columns}");
        }
    }

    /// It follows the frame while the question is open.
    #[test]
    fn a_page_s_question_keeps_its_site_as_the_frame_changes() {
        let mut editor = editor();
        let host = "accounts.a-longer-name.bank.example";
        let says = format!("Page {host} says: ");
        let id = editor.ask(format!("{says}Go on?"), "save-buffer").unwrap();
        editor.set_prompt_source(id, &format!("Page {host}"), &says);
        for columns in [120, 48, 120] {
            editor.set_frame_size(FrameSize { rows: 42, columns });
            assert!(shows(&editor, host), "{columns} columns");
            let on_chip = said(&editor).0.iter().any(|chip| chip.0.contains(host));
            assert_eq!(on_chip, columns == 120);
        }
    }

    /// A call's questions' float has its title on its first row and its keys on its last, inside an
    /// edge as any float's with no words on it; the title is gone with its row (ADR 0353).
    #[test]
    fn a_questions_float_has_its_title_and_its_keys_inside_its_frame() {
        let mut editor = editor();
        let id = editor.add_internal_buffer("*questions: s*", Mode::Questions);
        editor.set_internal_text(id, " Which?\n› ○ 1 A\n");
        let bound = |max| Bound {
            max,
            share: Percent::new(100),
            least: 1,
        };
        let place = FloatPlace::Centred {
            columns: bound(78),
            rows: bound(2),
        };
        editor.open_request_float(id, place).unwrap();
        let regions = editor.buffer_float_layout().unwrap();
        let (chips, keys, edge) = said(&editor);
        assert_eq!(edge, Face::FloatEdge);
        assert_eq!(chips, []);
        let says = "RET take  C-c C-c send  q hide".to_owned();
        assert_eq!(keys, (says, regions.keys_row()));
        let first = |editor: &Editor, asked: &str| {
            let keys = EdgeKeys::default();
            let title = asked.to_owned();
            let says = Asked {
                title,
                ..Asked::default()
            };
            let edges = Edges::of(editor, (&keys, &says), false).unwrap();
            let lines = edges.lines();
            let words = &lines.first[0][0];
            assert_eq!((words.text, words.face), (asked, Face::RequestTitle));
            edges.first
        };
        let title = "⚠ Claude asks 2 questions";
        let row = first(&editor, title).unwrap();
        assert_eq!(
            (row.row, row.column),
            (regions.inner.row - 1, regions.inner.column)
        );
        assert_eq!((row.rows, row.columns), (1, 25));
        assert!(row.row >= regions.outer.row);
        assert_eq!(first(&editor, ""), None, "none before it was written");
        // As tall as its rows go: with no row of padding there is none for a title.
        let mut bare = 0;
        for rows in 1..12 {
            editor.set_frame_size(FrameSize { rows, columns: 120 });
            let Some(regions) = editor.buffer_float_layout() else {
                continue;
            };
            let padded = regions.inner.row > regions.outer.row;
            bare += usize::from(!padded);
            assert_eq!(first(&editor, title).is_some(), padded, "{rows}");
        }
        assert!(bare > 0);
    }

    /// Of questions whose agent ends its turn once they are declined, the keys say so, in a float half as
    /// wide as a small window too, and with room for how many have an answer in a wide one.
    #[test]
    fn a_decline_that_ends_the_turn_is_said_in_all_but_the_narrowest_floats() {
        let mut editor = editor();
        let id = editor.add_internal_buffer("*questions: s*", Mode::Questions);
        editor.set_internal_text(id, " Which?\n› ○ 1 A\n");
        let bound = |max| Bound {
            max,
            share: Percent::new(100),
            least: 1,
        };
        let place = FloatPlace::Centred {
            columns: bound(78),
            rows: bound(2),
        };
        editor.open_request_float(id, place).unwrap();
        let mut keys = EdgeKeys::default();
        keys.take_ends_turn(true);
        keys.update(&editor, &Dispatcher::new(), None);
        let asked = Asked {
            count: "1 of 2 answered".to_owned(),
            ..Asked::default()
        };
        let mut widest = String::new();
        for columns in 20..=120 {
            editor.set_frame_size(FrameSize { rows: 40, columns });
            let edges = Edges::of(&editor, (&keys, &asked), false).unwrap();
            let words: String = (edges.keys[..edges.key_spans].iter())
                .map(|span| span.text)
                .collect();
            let inner = editor.buffer_float_layout().unwrap().inner.columns;
            assert_eq!(
                words.contains("decline, end the turn"),
                inner >= 43,
                "{inner}: {words}"
            );
            assert!(
                inner < 78 || edges.answers.at.is_some(),
                "the count has room"
            );
            widest = words;
        }
        let says = "C-c C-c send  C-c C-k decline, end the turn  RET take  q hide  ";
        assert_eq!(widest, says);
        keys.take_ends_turn(false);
        keys.update(&editor, &Dispatcher::new(), None);
        assert_eq!(keys.keys.len(), 3, "the next float is another agent's");
    }

    /// The picture viewer names its picture, not the kept file, with its place among the others
    /// and its four keys (ADR 0325).
    #[test]
    fn the_picture_viewer_says_its_picture_its_place_and_its_keys() {
        let mut editor = editor();
        let path = std::path::PathBuf::from("/kept/t0-1.png");
        let mut file = oso_core::buffer::Buffer::visiting(path.clone());
        file.finish_empty();
        file.judge_secret(Some(&[path]));
        let id = editor.add_buffer(file);
        let bound = |max| Bound {
            max,
            share: Percent::new(100),
            least: 0,
        };
        let sized = |columns| FloatPlace::Centred {
            columns: bound(columns),
            rows: bound(10),
        };
        editor.open_picture_float(id, sized(80)).unwrap();
        let says = PictureSays {
            name: "after.png".into(),
            place: "3 / 6".into(),
            beside: [true, true],
        };
        let mut keys = EdgeKeys::default();
        keys.update(&editor, &Dispatcher::new(), Some(&says));
        let words = |editor: &Editor, keys: &EdgeKeys| {
            let edges = Edges::of(editor, (keys, &NONE), false).unwrap();
            let lines = edges.lines();
            let chips: Vec<(String, Edge, Option<Face>)> =
                (edges.chips[..edges.count].iter().zip(&lines.rows))
                    .map(|(chip, row)| {
                        let text = row[0].iter().map(|span| span.text).collect();
                        (text, chip.edge, chip.pill)
                    })
                    .collect();
            let says: String = lines.on_row[0].iter().map(|span| span.text).collect();
            (chips, says)
        };
        let (chips, says) = words(&editor, &keys);
        assert_eq!(
            chips,
            [
                ("after.png".into(), Edge::Top, Some(Face::Modeline)),
                ("3 / 6".into(), Edge::Top, None),
            ]
        );
        assert_eq!(says, "n next  p previous  RET open in a window  q close");
        // In a narrow one, the keys that fit.
        editor.open_picture_float(id, sized(30)).unwrap();
        assert_eq!(words(&editor, &keys).1, "n next  p previous");
        // Another float takes nothing of it.
        editor.close_buffer_float();
        assert_eq!(keys.picture(&editor), None);
    }

    #[test]
    fn a_view_has_its_name_on_its_top_edge_and_its_key_on_its_last_row() {
        let mut editor = editor();
        let id = editor.add_internal_buffer("*results*", Mode::Fundamental);
        let bound = |max| Bound {
            max,
            share: Percent::new(60),
            least: 0,
        };
        let place = FloatPlace::Centred {
            columns: bound(80),
            rows: bound(20),
        };
        editor.open_buffer_float(id, place).unwrap();
        let regions = editor.buffer_float_layout().unwrap();
        let (chips, keys, edge) = said(&editor);
        assert_eq!(edge, Face::FloatEdge);
        assert_eq!(
            chips,
            [(
                "*results*".to_owned(),
                Edge::Top,
                Some(Face::Modeline),
                regions.outer.row
            )]
        );
        assert_eq!(keys, ("q close".to_owned(), regions.keys_row()));
    }

    /// The lists of pages, downloads and bookmarks name the keys they share by what each does
    /// there, and no list writes them again in its text (ADR 0315).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn a_list_of_the_browser_s_names_its_own_keys_on_its_last_row() {
        for (name, keys) in [
            (PAGES, "RET go  / narrow  k close  q quit"),
            (DOWNLOADS, "RET show in Dired  k cancel  q quit"),
            (BOOKMARKS, "RET open  k delete  q quit"),
        ] {
            let mut editor = editor();
            let id = editor.add_internal_buffer(name, Mode::PageList);
            let place = FloatPlace::CompletionPlace { rows: 14 };
            editor.open_buffer_float(id, place).unwrap();
            assert_eq!(said(&editor).1.0, keys);
        }
    }

    /// The edge of a space's list of pull requests: what its keys do, and which of them do
    /// nothing now, as `shown` says, in a frame of `columns`.
    fn pulls(columns: usize, shown: PullsShown) -> (String, Vec<String>) {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize { rows: 42, columns });
        let id = editor.add_internal_buffer("*pulls: s*", Mode::SpacePulls);
        let place = FloatPlace::Centred {
            columns: Bound {
                max: 150,
                share: Percent::new(90),
                least: 0,
            },
            rows: Bound {
                max: 24,
                share: Percent::new(60),
                least: 0,
            },
        };
        editor.open_buffer_float(id, place).unwrap();
        let mut keys = EdgeKeys::default();
        keys.take_pulls(Some(shown));
        keys.update(&editor, &Dispatcher::new(), None);
        let edges = Edges::of(&editor, (&keys, &NONE), false).unwrap();
        let row = edges.lines().on_row[0];
        let dim = (row.chunks(4))
            .filter(|key| key[0].face == Face::LineNumber && key[2].face == Face::LineNumber)
            .map(|key| key[2].text.to_owned())
            .collect();
        (row.iter().map(|span| span.text).collect(), dim)
    }

    /// Every action of the list of pull requests is on its last row, those that do nothing dim; on
    /// a narrow one keys leave from the end, but the one that closes it stays (ADR 0243).
    #[test]
    fn a_list_of_pull_requests_names_its_keys_and_dims_those_that_do_nothing() {
        let shown = |all, on_one| PullsShown { all, on_one };
        let all = "RET open  v view  w copy  D forget  + add  g read  a all spaces  q close";
        assert_eq!(pulls(200, shown(false, true)), (all.to_owned(), Vec::new()));
        let on_one = ["open", "view", "copy", "forget"].map(str::to_owned);
        assert_eq!(
            pulls(200, shown(false, false)),
            (all.to_owned(), on_one.to_vec())
        );
        let (every, dim) = pulls(200, shown(true, true));
        assert_eq!(every, all.replace("all spaces", "this space"));
        assert_eq!(dim, ["add"]);
        let (narrow, _) = pulls(78, shown(false, true));
        assert_eq!(
            narrow,
            "RET open  v view  w copy  D forget  + add  g read  q close"
        );
        let (narrower, _) = pulls(40, shown(false, true));
        assert_eq!(narrower, "RET open  v view  w copy  q close");
    }

    /// `*usage*` names its keys on its last row; on a narrow one keys leave from the end, but the
    /// one that closes it stays (ADR 0208, as amended).
    #[test]
    fn usage_names_its_keys_and_keeps_the_one_that_closes_it() {
        let keys = |columns| {
            let mut editor = editor();
            editor.set_frame_size(FrameSize { rows: 42, columns });
            let id = editor.add_internal_buffer("*usage*", Mode::Usage);
            // As `usage_view`'s.
            let bound = |max, share| Bound {
                max,
                share: Percent::new(share),
                least: 0,
            };
            let place = FloatPlace::Centred {
                columns: bound(100, 75),
                rows: bound(30, 60),
            };
            editor.open_buffer_float(id, place).unwrap();
            said(&editor).1.0
        };
        assert_eq!(keys(120), "g ask again  b breakdown  q close");
        assert_eq!(keys(50), "g ask again  b breakdown  q close");
        assert_eq!(keys(40), "g ask again  q close");
        assert_eq!(keys(20), "q close");
    }

    /// A prompt on the echo row over a selected page has no edges: its keys end the row, as
    /// many as fit past what it shows (ADR 0315, Q7).
    #[test]
    fn a_prompt_on_the_echo_row_says_its_keys_at_the_row_s_end() {
        use oso_core::minibuffer::Kind;
        let mut editor = editor();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        editor
            .open_prompt("Find in page: ", Kind::Text { history: None })
            .unwrap();
        let mut keys = EdgeKeys::default();
        keys.update(&editor, &Dispatcher::new(), None);
        let edges = Edges::of(&editor, (&keys, &NONE), false).unwrap();
        assert_eq!(edges.count, 0, "no chips");
        let lines = edges.lines();
        let text: String = lines.on_row[0].iter().map(|span| span.text).collect();
        assert_eq!(text, "RET answer  C-g leave");
        let row = editor.frame().echo;
        let cells = edges.on_row.unwrap();
        assert_eq!(cells.row, row.row);
        assert_eq!(cells.column + cells.columns, row.column + row.columns);
        let layout = editor.prompt_layout().unwrap();
        assert!(cells.column >= layout.message.column + layout.message.columns + 2);
    }

    /// While the list of pages is narrowed, its float keeps its title, and names the keys that work
    /// as a letter is typed and how many rows are left (ADR 0253, as amended on 2026-12-28).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn a_narrowed_list_names_its_keys_and_counts_its_rows() {
        use oso_core::minibuffer::Kind;
        let mut editor = editor();
        let id = editor.add_internal_buffer(PAGES, Mode::PageList);
        editor.set_internal_text(id, "one\ntwo\nthree");
        let place = FloatPlace::CompletionPlace { rows: 14 };
        editor.open_buffer_float(id, place).unwrap();
        let regions = editor.buffer_float_layout().unwrap();
        let prompt = (editor.open_prompt("/ ", Kind::Text { history: None })).unwrap();
        editor.set_prompt_in_float(prompt);
        let mut dispatcher = Dispatcher::new();
        dispatcher.set_page_narrowing(Some(prompt));
        let mut keys = EdgeKeys::default();
        keys.update(&editor, &dispatcher, None);
        let asked = Asked {
            count: "8 of 36 rows".into(),
            ..Asked::default()
        };
        let edges = Edges::of(&editor, (&keys, &asked), false).unwrap();
        let lines = edges.lines();
        let text: String = lines.on_row[0].iter().map(|span| span.text).collect();
        assert_eq!(text, "RET go  C-n next  C-k close  C-g all pages");
        assert_eq!(edges.on_row.map(|cells| cells.row), regions.keys_row());
        let count = edges.answers.count.as_ref().map(|span| span.text);
        assert_eq!(count, Some("8 of 36 rows"));
    }

    /// A page's find names its own keys (ADR 0206, "Find in a page").
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn a_page_s_find_names_its_steps() {
        use oso_core::minibuffer::Kind;
        let mut editor = editor();
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        let prompt = editor
            .open_prompt("Find in page: ", Kind::Text { history: None })
            .unwrap();
        let mut dispatcher = Dispatcher::new();
        dispatcher.set_page_find(Some(prompt));
        let mut keys = EdgeKeys::default();
        keys.update(&editor, &dispatcher, None);
        let edges = Edges::of(&editor, (&keys, &NONE), false).unwrap();
        let lines = edges.lines();
        let text: String = lines.on_row[0].iter().map(|span| span.text).collect();
        assert_eq!(text, "C-s next  RET stop  C-g leave");
    }

    #[test]
    fn the_keys_are_worked_out_again_only_when_the_float_changes() {
        let mut editor = editor();
        let mut keys = EdgeKeys::default();
        let dispatcher = Dispatcher::new();
        keys.update(&editor, &dispatcher, None);
        assert!(keys.keys.is_empty(), "no float");
        editor.ask("Revert notes.md?", "save-buffer").unwrap();
        keys.update(&editor, &dispatcher, None);
        assert_eq!(keys.keys, [("C-g".to_owned(), "leave")]);
        keys.keys.clear();
        keys.update(&editor, &dispatcher, None);
        assert!(keys.keys.is_empty(), "the same float: kept as it was");
    }
}
