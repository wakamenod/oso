//! A date prompt's calendar under its answer (ADR 0193): the month's name, the weekdays from
//! Sunday and six weeks of days, today, the default and the selected day each marked, in rows of
//! text with faces.
//!
//! Must not depend on: key presses or commands; a frame only reads the prompt.
//!
//! The selected day's box is the panel's selected bar, as a list's selected row is, and its
//! number is in [`Face::CalendarSelected`] over it; today's and the default's numbers are in
//! their faces' colours.

use std::fmt::Write as _;
use std::ops::Range;

use oso_core::date::{Date, month_grid};
use oso_core::frame::CellRect;
use oso_core::minibuffer::{Kind, Prompt};
use oso_render::{Bands, Face, Layer, Lift, Pane, PaneContent, PaneId, PaneRows, Rules, Span};

use super::{Lines, Parts, row};

/// The columns the calendar takes: seven days of two cells and a cell between each.
pub(super) const COLUMNS: usize = 20;

/// The months' names, from January.
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The weekdays' row, from Sunday.
const WEEKDAYS: &str = "Su Mo Tu We Th Fr Sa";

/// A month's calendar, as text to draw.
pub(super) struct Calendar {
    /// The month's name and year, centred over the weeks.
    title: String,
    /// Each week's row of days.
    weeks: [String; 6],
    /// Each week's marked days: their bytes in its row, and their face.
    marks: [Vec<(Range<usize>, Face)>; 6],
    /// The selected day's week and column in the grid.
    selected: Option<(usize, usize)>,
}

impl Calendar {
    /// A date prompt's calendar, of the month of the day it selects; `None` for another prompt.
    pub(super) fn of_prompt(prompt: &Prompt) -> Option<Self> {
        let (Kind::Date { default, today }, Some(selected)) = (prompt.kind(), prompt.date()) else {
            return None;
        };
        Some(Self::of(selected, today, default))
    }

    /// The calendar of `selected`'s month, marking it, `today` and `default`.
    pub(super) fn of(selected: Date, today: Date, default: Date) -> Self {
        let (year, month) = (selected.year(), selected.month());
        let name = MONTHS[usize::from(month.max(1) - 1).min(11)];
        let mut title = String::with_capacity(COLUMNS);
        let _ = write!(title, "{name} {year}");
        // Centred, as `{:^}` centres, the odd space on the right.
        let left = COLUMNS.saturating_sub(title.len()) / 2;
        title.insert_str(0, &row::SPACES[..left]);
        let right = COLUMNS.saturating_sub(title.len());
        title.push_str(&row::SPACES[..right]);
        let grid = month_grid(year, month);
        let mut weeks: [String; 6] = std::array::from_fn(|_| String::with_capacity(COLUMNS));
        let mut marks: [Vec<(Range<usize>, Face)>; 6] = Default::default();
        let mut at = None;
        let this_month = |date: Date| (date.year(), date.month()) == (year, month);
        for (index, days) in grid.iter().enumerate() {
            let row = &mut weeks[index];
            for (column, day) in days.iter().enumerate() {
                if column > 0 {
                    row.push(' ');
                }
                let start = row.len();
                match day {
                    Some(day) => {
                        let _ = write!(row, "{day:>2}");
                    }
                    None => row.push_str("  "),
                }
                let Some(day) = *day else {
                    continue;
                };
                let face = if day == selected.day() {
                    at = Some((index, column));
                    Face::CalendarSelected
                } else if this_month(today) && day == today.day() {
                    Face::CalendarToday
                } else if this_month(default) && day == default.day() {
                    Face::CalendarDefault
                } else {
                    continue;
                };
                marks[index].push((start..row.len(), face));
            }
        }
        Self {
            title,
            weeks,
            marks,
            selected: at,
        }
    }

    /// The spans of its rows: the title, the weekdays and the weeks, each day marked as it is.
    pub(super) fn spans(&self) -> Vec<Vec<Span<'_>>> {
        let span = |text, face| Span { text, face };
        let mut rows = vec![
            vec![span(self.title.as_str(), Face::CompletionPrompt)],
            vec![span(WEEKDAYS, Face::CompletionAnnotation)],
        ];
        for (week, marks) in self.weeks.iter().zip(&self.marks) {
            let mut row = Vec::with_capacity(2 * marks.len() + 1);
            let mut at = 0;
            for (range, face) in marks {
                row.push(span(&week[at..range.start], Face::Float));
                row.push(span(&week[range.clone()], *face));
                at = range.end;
            }
            row.push(span(&week[at..], Face::Float));
            rows.push(row);
        }
        rows
    }

    /// The selected day's box in `region`, where the calendar is drawn: its number and a cell
    /// at each side, kept inside `within`. `None` where its week is not shown.
    pub(super) fn selected_cells(&self, region: CellRect, within: CellRect) -> Option<CellRect> {
        let (week, column) = self.selected?;
        // Under the title and the weekdays.
        let row = 2 + week;
        if row >= region.rows {
            return None;
        }
        let start = (region.column + 3 * column)
            .saturating_sub(1)
            .max(within.column);
        let end = (region.column + 3 * column + 3).min(within.column + within.columns);
        Some(CellRect {
            row: region.row + row,
            column: start,
            rows: 1,
            columns: end.saturating_sub(start),
        })
    }
}

/// Where a calendar goes in `room`, the float's rows under its answer: centred across it, as
/// many of its rows as fit. `None` where it is narrower than the calendar.
pub(super) fn region(room: CellRect) -> Option<CellRect> {
    (room.columns >= COLUMNS && room.rows > 0).then(|| CellRect {
        column: room.column + (room.columns - COLUMNS) / 2,
        columns: COLUMNS,
        ..room
    })
}

/// The pane of a date prompt's calendar, centred in the candidates' rows (ADR 0193).
const CALENDAR_PANE: u32 = 15;

/// Adds a date prompt's calendar's pane to `list`, under its answer where a completion's
/// candidates go, keeping the padding after it as they do.
pub(super) fn pane<'a>(parts: &'a Parts<'a>, lines: &'a Lines<'a>, list: &mut Vec<Pane<'a>>) {
    let regions = parts.layout.regions;
    let Some(region) = parts
        .calendar
        .as_ref()
        .and_then(|_| region(regions.candidates))
    else {
        return;
    };
    list.push(Pane {
        id: PaneId(CALENDAR_PANE),
        region,
        layer: Layer::FLOAT_CONTENT,
        origin: None,
        background: None,
        panel: None,
        bands: Bands {
            above: false,
            below: regions.candidates_padded(),
        },
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content: PaneContent::Lines(&lines.calendar),
        dim: 0.0,
        lift: Lift::NONE,
    });
}

/// The selected day's box in a date prompt's calendar, as the panel draws a selected row.
pub(super) fn selected_day(parts: &Parts<'_>) -> Option<CellRect> {
    let calendar = parts.calendar.as_ref()?;
    let room = parts.layout.regions.candidates;
    calendar.selected_cells(region(room)?, parts.layout.regions.outer)
}

#[cfg(test)]
mod tests {
    use oso_core::date::Date;
    use oso_core::frame::CellRect;
    use oso_render::Face;

    use super::{COLUMNS, Calendar, region};

    fn date(year: i64, month: u8, day: u8) -> Date {
        Date::new(year, month, day).unwrap()
    }

    fn text(calendar: &Calendar) -> Vec<String> {
        calendar
            .spans()
            .iter()
            .map(|row| row.iter().map(|span| span.text).collect())
            .collect()
    }

    fn faces(calendar: &Calendar, row: usize) -> Vec<(String, Face)> {
        calendar.spans()[row]
            .iter()
            .filter(|span| span.face != Face::Float)
            .map(|span| (span.text.to_owned(), span.face))
            .collect()
    }

    #[test]
    fn a_month_shows_its_name_the_weekdays_and_six_weeks_from_sunday() {
        let today = date(2026, 12, 3);
        let calendar = Calendar::of(today, today, today);
        let rows = text(&calendar);
        assert_eq!(rows.len(), 8);
        assert_eq!(rows[0], "   December 2026    ");
        assert_eq!(rows[1], "Su Mo Tu We Th Fr Sa");
        assert_eq!(rows[2], "       1  2  3  4  5");
        assert_eq!(rows[6], "27 28 29 30 31      ");
        assert_eq!(rows[7], " ".repeat(COLUMNS));
        assert!(rows.iter().all(|row| row.len() == COLUMNS));
    }

    #[test]
    fn its_rows_fill_the_rows_a_date_prompt_leaves_for_them() {
        let mut editor = oso_core::editor::Editor::default();
        editor.set_frame_size(oso_core::frame::FrameSize {
            rows: 60,
            columns: 160,
        });
        let today = date(2026, 12, 3);
        editor.open_date_prompt("Date: ", today, today).unwrap();
        let room = editor.prompt_layout().unwrap().regions.candidates;
        let calendar = Calendar::of_prompt(editor.prompt().unwrap()).unwrap();
        assert_eq!(calendar.spans().len(), room.rows);
    }

    #[test]
    fn today_the_default_and_the_selected_day_are_marked() {
        let today = date(2026, 11, 29);
        let default = date(2026, 11, 3);
        let calendar = Calendar::of(date(2026, 11, 10), today, default);
        assert_eq!(
            faces(&calendar, 2),
            [(" 3".to_owned(), Face::CalendarDefault)]
        );
        assert_eq!(
            faces(&calendar, 3),
            [("10".to_owned(), Face::CalendarSelected)]
        );
        assert_eq!(
            faces(&calendar, 6),
            [("29".to_owned(), Face::CalendarToday)]
        );
        // The selected day wins.
        let calendar = Calendar::of(today, today, default);
        assert_eq!(
            faces(&calendar, 6),
            [("29".to_owned(), Face::CalendarSelected)]
        );
        // Another month marks neither today nor the default.
        let calendar = Calendar::of(date(2026, 12, 29), today, default);
        assert!((2..8).all(|row| {
            faces(&calendar, row)
                .iter()
                .all(|(_, face)| *face == Face::CalendarSelected)
        }));
    }

    #[test]
    fn the_selected_days_box_holds_its_number_and_a_cell_each_side() {
        let selected = date(2026, 12, 3); // Thursday, the first week
        let calendar = Calendar::of(selected, selected, selected);
        let room = CellRect {
            row: 5,
            column: 10,
            rows: 8,
            columns: 60,
        };
        let shown = region(room).unwrap();
        assert_eq!(shown.column, 30);
        let cells = calendar.selected_cells(shown, room).unwrap();
        assert_eq!(
            cells,
            CellRect {
                row: 7,
                column: 41,
                rows: 1,
                columns: 4
            }
        );
        // Rows the frame gave up hide it.
        let short = CellRect { rows: 2, ..shown };
        assert_eq!(calendar.selected_cells(short, room), None);
        assert_eq!(
            region(CellRect {
                columns: 19,
                ..room
            }),
            None
        );
    }
}
