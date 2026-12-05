//! Tests that a snapshot with folds gives the points, offsets, widths and clusters of display
//! lines that a plain model gives: one that walks the text a character at a time, putting
//! each run of hidden text's placeholder in its place (ADR 0229, 1).
//!
//! Must not depend on: the editor or a window.

use std::ops::Range;

use proptest::prelude::*;

use crate::display_map::{Bias, CellKind, DisplayMap, DisplayPoint, DisplaySnapshot, TabWidth};
use crate::rope::Rope;

/// One cluster of a display line as the model draws it: the offsets it stands for, its
/// column, its cells, and whether it is a placeholder's.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Cell {
    offsets: Range<usize>,
    column: usize,
    cells: usize,
    placeholder: bool,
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

/// The runs of hidden text: the outermost folds, those that touch joined, with the first
/// one's placeholder.
fn runs(snapshot: &DisplaySnapshot, len: usize) -> Vec<(Range<usize>, String)> {
    let mut runs: Vec<(Range<usize>, String)> = Vec::new();
    for fold in snapshot.folds_in(0..len) {
        match runs.last_mut() {
            Some((range, _)) if range.end == fold.range.start => range.end = fold.range.end,
            _ => runs.push((fold.range, fold.placeholder.to_owned())),
        }
    }
    runs
}

fn model(text: &str, runs: &[(Range<usize>, String)], tab_width: TabWidth) -> Model {
    let mut model = Model {
        lines: vec![Vec::new()],
        starts: vec![0],
        points: vec![None; text.len() + 1],
        ..Model::default()
    };
    let (mut line, mut column) = (0, 0);
    let mut offset = 0;
    let mut runs = runs.iter().peekable();
    while offset < text.len() {
        if let Some((range, placeholder)) = runs.next_if(|(range, _)| range.start == offset) {
            for at in range.clone() {
                model.points[at] = Some(DisplayPoint::new(line, column));
            }
            for c in placeholder.chars() {
                let cells = if c == '日' { 2 } else { 1 };
                model.lines[line].push(Cell {
                    offsets: range.clone(),
                    column,
                    cells,
                    placeholder: true,
                });
                column += cells;
            }
            offset = range.end;
            continue;
        }
        let c = text[offset..].chars().next().unwrap();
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
                placeholder: false,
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
                    if cell.placeholder && last.placeholder && last.offsets == cell.offsets =>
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
    runs: &[(Range<usize>, String)],
    cells: &[Cell],
    from: DisplayPoint,
) -> Result<Vec<Cell>, TestCaseError> {
    let mut drawn = Vec::new();
    for cluster in snapshot.clusters(from) {
        let placeholder = cluster.kind == CellKind::Placeholder;
        let offsets = if placeholder {
            let on_run = |(range, _): &&(Range<usize>, String)| {
                range.start <= cluster.offset && cluster.offset <= range.end
            };
            let range = runs.iter().find(on_run).unwrap().0.clone();
            let first = cells
                .iter()
                .find(|cell| cell.placeholder && cell.offsets == range)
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
fn check(text: &str, snapshot: &DisplaySnapshot) -> Result<(), TestCaseError> {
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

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
