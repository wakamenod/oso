//! Tests that a snapshot with folds and conceals gives the points, offsets, widths and clusters
//! of display lines that a plain model gives: one that walks the text a character at a time,
//! putting each run of hidden text's placeholder in its place (ADR 0229, 1), a conceal's being
//! empty (ADR 0244), and each hint that no run hides (ADR 0369).
//!
//! Must not depend on: the editor or a window.

use std::ops::Range;

use proptest::prelude::*;

use crate::display_map::{Bias, CellKind, DisplayMap, DisplayPoint, DisplaySnapshot, TabWidth};
use crate::rope::Rope;

/// One cluster of a display line as the model draws it: the offsets it stands for, its
/// column, its cells, and its kind if it is a placeholder's or a hint's.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Cell {
    offsets: Range<usize>,
    column: usize,
    cells: usize,
    placeholder: Option<CellKind>,
}

/// What the model draws: each display line's cells, and each line's end offset and width.
#[derive(Debug, Default)]
struct Model {
    lines: Vec<Vec<Cell>>,
    /// Each line's first offset.
    starts: Vec<usize>,
    ends: Vec<(usize, usize)>,
    /// The point of each offset, `None` inside a character.
    points: Vec<Option<DisplayPoint>>,
}

/// A run as the model puts it in: what it hides, what it shows and as which kind.
type Shown = (Range<usize>, String, CellKind);

/// [`hidden_runs`], and a hint at the start of each cluster that has some and that no run hides,
/// before a run that starts there: the first one that shows, but none at a buffer line's start.
fn runs(snapshot: &DisplaySnapshot, len: usize) -> Vec<Shown> {
    let mut runs: Vec<Shown> = hidden_runs(snapshot, len)
        .into_iter()
        .map(|(range, placeholder)| (range, placeholder, CellKind::Placeholder))
        .collect();
    let mut hints: Vec<Shown> = Vec::new();
    for (at, entry) in snapshot.hints.from(0).filter(|(_, entry)| entry.shown) {
        let text = entry.text();
        let starts_line = snapshot.buffer_point(at).column == 0;
        if !starts_line && !runs.iter().any(|(run, ..)| run.start < at && at < run.end) {
            hints.push((at..at, text.to_string(), CellKind::Hint));
        }
    }
    runs.extend(hints);
    runs.sort_by_key(|(range, ..)| (range.start, range.end));
    runs
}

/// The runs of hidden text: the outermost folds, those that touch joined, with the first
/// one's placeholder; and what of each conceal no fold hides, with an empty one.
fn hidden_runs(snapshot: &DisplaySnapshot, len: usize) -> Vec<(Range<usize>, String)> {
    let mut runs: Vec<(Range<usize>, String)> = Vec::new();
    for fold in snapshot.folds_in(0..len) {
        match runs.last_mut() {
            Some((range, _)) if range.end == fold.range.start => range.end = fold.range.end,
            _ => runs.push((fold.range, fold.placeholder.to_owned())),
        }
    }
    let folds = runs.clone();
    for conceal in snapshot.conceals.from(0) {
        let mut at = conceal.start;
        let start = conceal.start;
        for (fold, _) in folds
            .iter()
            .filter(|(fold, _)| fold.end > start && fold.start < conceal.end)
        {
            if fold.start > at {
                runs.push((at..fold.start, String::new()));
            }
            at = fold.end;
        }
        if at < conceal.end {
            runs.push((at..conceal.end, String::new()));
        }
    }
    runs.sort_by_key(|(range, _)| range.start);
    runs
}

fn model(text: &str, runs: &[Shown], tab_width: TabWidth) -> Model {
    let mut model = Model {
        lines: vec![Vec::new()],
        starts: vec![0],
        points: vec![None; text.len() + 1],
        ..Model::default()
    };
    let (mut line, mut column) = (0, 0);
    let mut offset = 0;
    let mut runs = runs.iter().peekable();
    loop {
        if let Some((range, placeholder, kind)) = runs.next_if(|(range, ..)| range.start == offset)
        {
            for at in range.clone() {
                model.points[at] = Some(DisplayPoint::new(line, column));
            }
            for c in placeholder.chars() {
                let cells = if c == '日' { 2 } else { 1 };
                model.lines[line].push(Cell {
                    offsets: range.clone(),
                    column,
                    cells,
                    placeholder: Some(*kind),
                });
                column += cells;
            }
            offset = range.end;
            continue;
        }
        let Some(c) = text[offset..].chars().next() else {
            break;
        };
        model.points[offset] = Some(DisplayPoint::new(line, column));
        let end = offset + c.len_utf8();
        if c == '\n' {
            model.ends.push((offset, column));
            model.lines.push(Vec::new());
            model.starts.push(end);
            line += 1;
            column = 0;
        } else {
            let cells = match c {
                '\t' => tab_width.next_stop(column) - column,
                '日' => 2,
                _ => 1,
            };
            model.lines[line].push(Cell {
                offsets: offset..end,
                column,
                cells,
                placeholder: None,
            });
            column += cells;
        }
        offset = end;
    }
    model.points[text.len()] = Some(DisplayPoint::new(line, column));
    model.ends.push((text.len(), column));
    model
}

impl Model {
    /// The offset at `column` on `line`, as `display_point_to_offset` gives it: a
    /// placeholder is one cluster of all its cells.
    fn offset(&self, line: usize, column: usize, bias: Bias) -> usize {
        let Some(cells) = self.lines.get(line) else {
            return self.ends.last().unwrap().0;
        };
        // Column 0 is the line's start, though an empty placeholder shows there.
        if column == 0 {
            return self.starts[line];
        }
        let mut units: Vec<Cell> = Vec::new();
        for cell in cells {
            match units.last_mut() {
                Some(last)
                    if cell.placeholder.is_some()
                        && last.placeholder == cell.placeholder
                        && last.offsets == cell.offsets =>
                {
                    last.cells += cell.cells;
                }
                _ => units.push(cell.clone()),
            }
        }
        for cell in units {
            if column == cell.column {
                return cell.offsets.start;
            }
            if column < cell.column + cell.cells {
                return match bias {
                    Bias::Left => cell.offsets.start,
                    Bias::Right => cell.offsets.end,
                };
            }
        }
        self.ends[line].0
    }
}

/// A buffer with folds.
fn folded(text: &str, folds: &[(Range<usize>, &str)]) -> DisplaySnapshot {
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::default());
    for (range, placeholder) in folds {
        map.fold(range.clone(), placeholder);
    }
    map.snapshot()
}

/// The clusters `snapshot` draws from `from`, as the model's cells, `cells` being the model's
/// for that line: a placeholder's first cluster must be at its run's start and the rest at its
/// end (ADR 0229, 7).
fn drawn(
    snapshot: &DisplaySnapshot,
    runs: &[Shown],
    cells: &[Cell],
    from: DisplayPoint,
) -> Result<Vec<Cell>, TestCaseError> {
    let mut drawn = Vec::new();
    for cluster in snapshot.clusters(from) {
        let placeholder =
            matches!(cluster.kind, CellKind::Placeholder | CellKind::Hint).then_some(cluster.kind);
        let offsets = if placeholder.is_some() {
            // A run with an empty placeholder, a conceal's among them, draws nothing.
            let on_run = |(range, placeholder, kind): &&Shown| {
                *kind == cluster.kind
                    && !placeholder.is_empty()
                    && range.start <= cluster.offset
                    && cluster.offset <= range.end
            };
            let range = runs.iter().find(on_run).unwrap().0.clone();
            let first = cells
                .iter()
                .find(|cell| cell.placeholder == placeholder && cell.offsets == range)
                .unwrap()
                .column;
            let at = if cluster.column == first {
                range.start
            } else {
                range.end
            };
            prop_assert_eq!(cluster.offset, at, "{:?} column {}", from, cluster.column);
            range
        } else {
            cluster.offset..cluster.offset + cluster.text.len()
        };
        drawn.push(Cell {
            offsets,
            column: cluster.column,
            cells: cluster.cells,
            placeholder,
        });
    }
    Ok(drawn)
}

/// Checks `snapshot` over `text` against the model.
pub(super) fn check(text: &str, snapshot: &DisplaySnapshot) -> Result<(), TestCaseError> {
    let runs = runs(snapshot, text.len());
    let model = model(text, &runs, snapshot.tab_width());
    prop_assert_eq!(snapshot.row_count(), model.lines.len());
    prop_assert_eq!(snapshot.max_point(), model.points[text.len()].unwrap());
    for (offset, point) in model.points.iter().enumerate() {
        if let Some(point) = point {
            prop_assert_eq!(
                snapshot.offset_to_display_point(offset),
                *point,
                "offset {}",
                offset
            );
        }
    }
    for (line, cells) in model.lines.iter().enumerate() {
        let width = model.ends[line].1;
        prop_assert_eq!(snapshot.row_cells(line), width, "line {}", line);
        for column in 0..width + 3 {
            for bias in [Bias::Left, Bias::Right] {
                let point = DisplayPoint::new(line, column);
                prop_assert_eq!(
                    snapshot.display_point_to_offset(point, bias),
                    model.offset(line, column, bias),
                    "line {} column {} {:?}",
                    line,
                    column,
                    bias
                );
            }
            let drawn = drawn(snapshot, &runs, cells, DisplayPoint::new(line, column))?;
            let expected: Vec<Cell> = cells
                .iter()
                .filter(|cell| cell.column + cell.cells > column)
                .cloned()
                .collect();
            prop_assert_eq!(drawn, expected, "line {} from column {}", line, column);
        }
    }
    prop_assert_eq!(
        snapshot.display_point_to_offset(DisplayPoint::new(model.lines.len(), 0), Bias::Left),
        text.len()
    );
    Ok(())
}

#[test]
fn a_folded_subtree_shows_on_its_headings_line() {
    let text = "* A\nbody1\nbody2\n* B\n";
    let snapshot = folded(text, &[(3..15, " ▼")]);
    assert_eq!(snapshot.row_count(), 3);
    assert_eq!(snapshot.offset_to_display_point(3), DisplayPoint::new(0, 3));
    assert_eq!(snapshot.offset_to_display_point(9), DisplayPoint::new(0, 3));
    assert_eq!(
        snapshot.offset_to_display_point(15),
        DisplayPoint::new(0, 5)
    );
    assert_eq!(
        snapshot.offset_to_display_point(16),
        DisplayPoint::new(1, 0)
    );
    assert_eq!(snapshot.row_cells(0), 5);
    let row: String = snapshot
        .clusters(DisplayPoint::new(0, 0))
        .map(|cluster| cluster.text)
        .collect();
    assert_eq!(row, "* A ▼");
    check(text, &snapshot).unwrap();
}

#[test]
fn text_after_a_fold_follows_its_placeholder_and_tabs_keep_display_stops() {
    // Typed after the placeholder: `Y`, a tab and `Z` after ` ▼` at columns 5, 8 and 8.
    let text = "* A\nbody1\nbody2Y\tZ\n* B\n";
    let snapshot = folded(text, &[(3..15, " ▼")]);
    assert_eq!(
        snapshot.offset_to_display_point(15),
        DisplayPoint::new(0, 5)
    );
    assert_eq!(
        snapshot.offset_to_display_point(16),
        DisplayPoint::new(0, 6)
    );
    assert_eq!(
        snapshot.offset_to_display_point(17),
        DisplayPoint::new(0, 8)
    );
    assert_eq!(snapshot.row_cells(0), 9);
    assert_eq!(
        snapshot.display_point_to_offset(DisplayPoint::new(0, 7), Bias::Right),
        17
    );
    check(text, &snapshot).unwrap();
}

#[test]
fn a_column_on_a_placeholder_gives_its_folds_ends() {
    let text = "* A\nbody\n* B\n";
    let snapshot = folded(text, &[(3..8, "<>")]);
    let at = |column, bias| snapshot.display_point_to_offset(DisplayPoint::new(0, column), bias);
    assert_eq!(at(3, Bias::Left), 3);
    assert_eq!(at(3, Bias::Right), 3);
    assert_eq!(at(4, Bias::Left), 3);
    assert_eq!(at(4, Bias::Right), 8);
    assert_eq!(at(5, Bias::Left), 8);
    check(text, &snapshot).unwrap();
}

#[test]
fn several_folds_on_one_line_and_touching_folds() {
    let text = "a\tbb\tccc\tdddd\te\nf\n";
    let snapshot = folded(
        text,
        &[(1..3, "日"), (5..6, "…"), (6..8, "x"), (12..14, "")],
    );
    check(text, &snapshot).unwrap();
}

#[test]
fn a_fold_to_the_end_of_the_buffer() {
    let text = "a\nb\nc";
    let snapshot = folded(text, &[(1..5, "…")]);
    assert_eq!(snapshot.row_count(), 1);
    assert_eq!(snapshot.max_point(), DisplayPoint::new(0, 2));
    check(text, &snapshot).unwrap();
}

/// A buffer with `conceals`, set line by line.
fn concealed(text: &str, conceals: &[Range<usize>]) -> DisplaySnapshot {
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::default());
    map.conceal(0..rope.line_count(), conceals);
    map.snapshot()
}

#[test]
fn conceals_show_nothing_and_a_tab_after_one_goes_to_the_next_stop_of_what_shows() {
    // `*b*` shows `b`; the tab after it goes from column 3 to 8, not from 5.
    let text = "a *b*\tc\n*d*";
    let snapshot = concealed(text, &[2..3, 4..5, 8..9, 10..11]);
    assert_eq!(snapshot.row_count(), 2);
    let row = |line| -> String {
        snapshot
            .clusters(DisplayPoint::new(line, 0))
            .map(|cluster| cluster.text)
            .collect()
    };
    assert_eq!(row(0), "a b\tc");
    assert_eq!(row(1), "d");
    assert_eq!(snapshot.offset_to_display_point(3), DisplayPoint::new(0, 2));
    assert_eq!(snapshot.offset_to_display_point(5), DisplayPoint::new(0, 3));
    assert_eq!(snapshot.offset_to_display_point(6), DisplayPoint::new(0, 8));
    assert_eq!(snapshot.row_cells(0), 9);
    assert_eq!(snapshot.row_cells(1), 1);
    // Copy and every reader of the text still see what is typed.
    assert_eq!(snapshot.text_in(0..text.len()).collect::<String>(), text);
    assert!(!snapshot.is_folded(2));
    assert_eq!(snapshot.hidden_run(2, false), None);
    check(text, &snapshot).unwrap();
}

#[test]
fn a_conceal_beside_a_fold_and_one_a_fold_cuts() {
    let text = "* *A* [[x]]\nbody\n* B\n";
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::default());
    map.conceal(0..3, &[2..3, 4..5, 6..8, 9..11]);
    map.fold(11..16, " ▼");
    let snapshot = map.snapshot();
    let row: String = snapshot
        .clusters(DisplayPoint::new(0, 0))
        .map(|cluster| cluster.text)
        .collect();
    assert_eq!(row, "* A x ▼");
    check(text, &snapshot).unwrap();
    // A fold over part of a conceal.
    let mut map = DisplayMap::new(&rope, TabWidth::default());
    let over = 1..9;
    map.conceal(0..1, std::slice::from_ref(&over));
    map.fold(4..6, "…");
    check(text, &map.snapshot()).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn answers_as_the_model_with_conceals(
        text in "[ab\t\n日]{0,30}",
        ops in prop::collection::vec(
            (
                0..3usize,
                any::<usize>(),
                any::<usize>(),
                0..4usize,
                prop::collection::vec((any::<usize>(), any::<usize>()), 0..4),
            ),
            0..8,
        ),
    ) {
        let rope = Rope::from(text.as_str());
        let mut map = DisplayMap::new(&rope, TabWidth::new(4));
        let bounds: Vec<usize> = text.char_indices().map(|(at, _)| at).chain([text.len()]).collect();
        let lines = rope.line_count();
        for (op, a, b, placeholder, hidden) in ops {
            let (a, b) = (bounds[a % bounds.len()], bounds[b % bounds.len()]);
            let range = a.min(b)..a.max(b);
            match op {
                0 => {
                    map.fold(range, ["…", " ▼", "日x", ""][placeholder]);
                }
                1 => {
                    map.unfold(range);
                }
                _ => {
                    let first = a % lines;
                    let hidden: Vec<Range<usize>> = hidden
                        .into_iter()
                        .map(|(x, y)| {
                            let (x, y) = (bounds[x % bounds.len()], bounds[y % bounds.len()]);
                            x.min(y)..x.max(y)
                        })
                        .collect();
                    map.conceal(first..first + 1 + placeholder % 2, &hidden);
                }
            }
        }
        check(&text, &map.snapshot())?;
    }

    #[test]
    fn answers_as_the_model(
        text in "[ab\t\n日]{0,30}",
        folds in prop::collection::vec((any::<usize>(), any::<usize>(), 0..4usize, any::<bool>()), 0..6),
    ) {
        let rope = Rope::from(text.as_str());
        let mut map = DisplayMap::new(&rope, TabWidth::new(4));
        let bounds: Vec<usize> = text.char_indices().map(|(at, _)| at).chain([text.len()]).collect();
        for (a, b, placeholder, unfold) in folds {
            let (a, b) = (bounds[a % bounds.len()], bounds[b % bounds.len()]);
            let range = a.min(b)..a.max(b);
            if unfold {
                map.unfold(range);
            } else {
                map.fold(range, ["…", " ▼", "日x", ""][placeholder]);
            }
        }
        check(&text, &map.snapshot())?;
    }
}
