//! The text of the list of previews (ADR 0360, step 3): a row for each, its name and its line at
//! the right, the chosen one marked, and below them the row that says what its picture is, which
//! the picture's block follows, or why it was not drawn (step 5).
//!
//! Must not depend on: the editor or what is chosen how; it gets rows and a width.

use std::ops::Range;

use oso_core::editor::{NamedPreview, row_text};
use oso_core::minibuffer::{cells_of, cut_to};
use oso_core::syntax::{Highlight, Highlights};

use super::picture::{As, Kind, On, Shows};

/// What stands there before the first picture, and over one of the code before.
const DRAWING: &str = "Drawing… C-g ends it";
const STARTING: &str = "Starting the simulator… C-g ends it";
const OLD: &str = "old · drawing again…";
const CHECKING: &str = "being checked";
const UNCHECKED: &str = "not checked · g draws it";
const WHOLE: &str = "whole screen";
const DARK: &str = "dark";
const IPHONE: &str = "iPhone";
const LARGE: &str = "largest text";
const WIDE: &str = "landscape";
const CHANGING: &str = "still changing";
const STALE: &str = "old: the code changed · g draws it";
/// What stands over the reason that there is no picture, and the most rows of it.
const FAILED: &str = "Not drawn";
const REASON_ROWS: usize = 12;
/// What stands below the rows if not all of the project was looked through.
const CUT: &str = "The project is large: some of its own annotations may be missing";
/// What a preview with no name is called.
const NO_NAME: &str = "—";

/// What is known of the file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Known,
    /// Known, but the project is looked through for more of them, or was not looked through whole.
    Searched,
    Cut,
    /// Its definitions were not reported, or are not read.
    Unknown,
    /// Its buffer is gone.
    Closed,
}

/// The list as it is written.
#[derive(PartialEq, Eq)]
pub(super) struct Page {
    pub(super) text: String,
    /// The row for the cursor.
    pub(super) row: usize,
    faces: Vec<(Range<usize>, Highlight)>,
}

impl Page {
    fn push(&mut self, text: &str, face: Option<Highlight>) {
        let start = self.text.len();
        self.text.push_str(text);
        self.faces
            .extend(face.map(|face| (start..self.text.len(), face)));
    }

    /// Says that the picture is an iPhone's, or that `model`'s, in landscape, with the largest text, dark, or the
    /// whole screen, after what else the row below the list `shows` if `columns` have room for both. The key back
    /// is said where it is one thing, and an iPhone's only if the app builds for the Mac too, as `goes_back` says.
    /// Last it says if the picture was taken while the view was still `changing`.
    pub(super) fn is_of(
        &mut self,
        (drawn_as, model, goes_back): (As, Option<&str>, bool),
        (kind, changing): (Kind, bool),
        shows: Shows<'_>,
        columns: usize,
    ) {
        let back = if goes_back { " · i goes back" } else { "" };
        let is_iphone = drawn_as.on == On::IPhone;
        let iphone = model.unwrap_or(IPHONE);
        let all = [
            (is_iphone, iphone, back),
            (drawn_as.wide, WIDE, " · l goes back"),
            (drawn_as.large, LARGE, " · t goes back"),
            (kind.dark, DARK, " · d goes back"),
            (kind.whole, WHOLE, " · z goes back"),
            (changing, CHANGING, ""),
        ];
        let its: Vec<_> = all.into_iter().filter(|(is, ..)| *is).collect();
        let back = match its[..] {
            [] => return,
            [(_, _, back)] => back,
            _ => "",
        };
        let name = (its.iter().map(|(_, name, _)| *name))
            .collect::<Vec<_>>()
            .join(" · ");
        let said = match shows {
            Shows::Picture => format!(" {name}{back}"),
            Shows::Old | Shows::Checking | Shows::Unchecked | Shows::Stale => {
                format!(" · {name}")
            }
            // No picture yet: only whose look it will have.
            Shows::Nothing | Shows::Drawing if is_iphone => {
                let way = [
                    (true, iphone),
                    (drawn_as.wide, WIDE),
                    (drawn_as.large, LARGE),
                ];
                let way = way.iter().filter(|(is, _)| *is).map(|(_, name)| *name);
                format!(" · {}", way.collect::<Vec<_>>().join(" · "))
            }
            Shows::Nothing | Shows::Drawing | Shows::Starting | Shows::Failed(_) => return,
        };
        let row = self.text.rsplit('\n').next().unwrap_or_default();
        if row.is_empty() || cells_of(row) + cells_of(&said) < columns {
            self.push(&said, Some(Highlight::SessionFaint));
        }
    }

    /// The line that a picture stands below: the last.
    pub(super) fn last(&self) -> usize {
        self.text.bytes().filter(|byte| *byte == b'\n').count()
    }

    /// Its faces, over its whole text.
    pub(super) fn highlights(&self) -> Highlights {
        let mut out = Highlights::new(self.text.len());
        for (range, face) in &self.faces {
            out.replace(range.clone(), [(range.len(), Some(*face))]);
        }
        out
    }
}

/// The list of the file called `name` for a window of `columns`, with the row that is
/// `chosen` and what it `shows`; `undrawn` stands there before anything was drawn.
pub(super) fn page(
    (name, state): (&str, State),
    rows: &[NamedPreview],
    (chosen, shows, undrawn): (Option<usize>, Shows<'_>, &str),
    columns: usize,
) -> Page {
    let mut page = Page {
        text: String::new(),
        row: 0,
        faces: Vec::new(),
    };
    let said = match state {
        State::Searched if rows.is_empty() => format!("Looking for the previews of {name}…"),
        State::Known | State::Cut if rows.is_empty() => format!("No previews in {name}"),
        State::Known | State::Searched | State::Cut => String::new(),
        State::Unknown => format!("The previews of {name} are not known"),
        State::Closed => format!("{name} is closed"),
    };
    if !said.is_empty() {
        page.push(&format!(" {said}"), Some(Highlight::SessionFaint));
        if state == State::Cut {
            page.push(&format!("\n {CUT}"), Some(Highlight::SessionFaint));
        }
        return page;
    }
    // The last column stays free, so that no row wraps.
    let width = columns.saturating_sub(1);
    for (at, row) in rows.iter().enumerate() {
        let is_chosen = chosen == Some(at);
        let name = match row.name.as_str() {
            "" => NO_NAME,
            name => name,
        };
        let line = row.line.to_string();
        let room = width.saturating_sub(line.len() + 3).max(1);
        let (shown, cut) = cut_to(name, room);
        let gap = room.saturating_sub(cells_of(shown) + cells_of(cut)) + 2;
        let face = |plain| match is_chosen {
            true => Some(Highlight::EnghiCurrent),
            false => plain,
        };
        page.push(&format!(" {shown}{cut}{}", " ".repeat(gap)), face(None));
        page.push(&line, face(Some(Highlight::SessionFaint)));
        page.push("\n", None);
        if is_chosen {
            page.row = at;
        }
    }
    let faint = Some(Highlight::SessionFaint);
    if state == State::Cut {
        page.push(&format!(" {CUT}\n"), faint);
    }
    match shows {
        Shows::Nothing => {
            page.push("\n", None);
            page.push(&format!(" {undrawn}"), faint);
        }
        Shows::Drawing => page.push(&format!(" {DRAWING}"), faint),
        Shows::Starting => page.push(&format!(" {STARTING}"), faint),
        Shows::Picture => {}
        Shows::Old => page.push(&format!(" {OLD}"), faint),
        Shows::Checking => page.push(&format!(" {CHECKING}"), faint),
        Shows::Unchecked => page.push(&format!(" {UNCHECKED}"), faint),
        Shows::Stale => page.push(&format!(" {STALE}"), faint),
        Shows::Failed(why) => {
            page.push("\n", None);
            page.push(&format!(" {FAILED}"), Some(Highlight::SessionFailed));
            page.push("\n", None);
            for row in rows_of(why, width.saturating_sub(1).max(1)) {
                page.push(&format!(" {row}\n"), None);
            }
        }
    }
    page
}

/// `text` in rows of at most `width` cells, broken at spaces where it has them, at most
/// [`REASON_ROWS`]. What is no text of its own on a row shows as [`row_text`] shows it.
fn rows_of(text: &str, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let line = row_text(line);
        let mut rest = line.trim_end();
        while !rest.is_empty() {
            if rows.len() == REASON_ROWS {
                rows.push("…".to_owned());
                return rows;
            }
            let (fits, cut) = cut_to(rest, width + 1);
            let end = match (cut.is_empty(), fits.rfind(' ')) {
                (true, _) if cells_of(rest) <= width => rest.len(),
                (_, Some(space)) if space > 0 => space,
                _ => fits
                    .len()
                    .max(rest.chars().next().map_or(1, char::len_utf8)),
            };
            rows.push(rest[..end].trim_end().to_owned());
            rest = rest[end..].trim_start();
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::{
        As, Highlight, Kind, NamedPreview, On, REASON_ROWS, Shows, State, cells_of, page, rows_of,
    };

    const UNDRAWN: &str = "Not drawn yet · g draws it";

    fn row(name: &str, line: usize) -> NamedPreview {
        NamedPreview {
            name: name.to_owned(),
            line,
            start: 0,
            end: 1,
            definition: 0..1,
            function: name.to_owned(),
            nth: 0,
            own: None,
            library: false,
        }
    }

    #[test]
    fn each_preview_has_its_name_and_its_line_at_the_right() {
        let rows = [
            row("Card, short", 14),
            row("カードの長い名前", 18),
            row("", 122),
        ];
        let page = page(
            ("Card.swift", State::Known),
            &rows,
            (Some(1), Shows::Nothing, UNDRAWN),
            24,
        );
        let lines: Vec<&str> = page.text.lines().collect();
        assert_eq!(lines[0], " Card, short         14");
        assert_eq!(lines[2], " —                  122");
        for line in &lines[..3] {
            assert_eq!(cells_of(line), 23, "{line:?}");
        }
        assert!(
            page.text.lines().all(|line| !line.ends_with(' ')),
            "no trailing space"
        );
        assert_eq!(lines[4], " Not drawn yet · g draws it");
        assert_eq!(page.row, 1);
        let chosen = page.text.find('カ').unwrap();
        let highlights = page.highlights();
        assert_eq!(highlights.at(chosen), Some(Highlight::EnghiCurrent));
        assert_eq!(highlights.at(1), None);
    }

    #[test]
    fn a_name_too_long_is_cut_and_a_narrow_window_does_not_panic() {
        let rows = [row(&"long ".repeat(20), 7)];
        let wide = page(
            ("a.kt", State::Known),
            &rows,
            (None, Shows::Nothing, UNDRAWN),
            20,
        );
        let first = wide.text.lines().next().unwrap();
        assert!(first.contains('…') && first.ends_with("  7"), "{first:?}");
        assert_eq!(cells_of(first), 19);
        let last = wide.text.lines().last().unwrap();
        assert_eq!(last, " Not drawn yet · g draws it");
        for columns in 0..6 {
            page(
                ("a.kt", State::Known),
                &rows,
                (Some(0), Shows::Failed("no"), UNDRAWN),
                columns,
            );
        }
    }

    #[test]
    fn a_file_with_no_previews_or_none_known_says_so() {
        let said = |state| {
            page(
                ("Card.swift", state),
                &[],
                (None, Shows::Nothing, UNDRAWN),
                40,
            )
            .text
        };
        assert_eq!(said(State::Known), " No previews in Card.swift");
        assert_eq!(
            said(State::Unknown),
            " The previews of Card.swift are not known"
        );
        assert_eq!(said(State::Closed), " Card.swift is closed");
    }

    #[test]
    fn a_reason_is_broken_at_spaces_and_cut_past_its_most_rows() {
        assert_eq!(rows_of("one two three", 8), ["one two", "three"]);
        assert_eq!(rows_of("one two", 7), ["one two"], "just fits");
        assert_eq!(rows_of("abcdefgh", 3), ["abc", "def", "gh"], "no space");
        assert_eq!(rows_of("a\n\n  b", 9), ["a", "  b"]);
        for width in 1..4 {
            assert!(!rows_of("カード  名", width).is_empty());
        }
        let long = rows_of(&"word ".repeat(100), 5);
        assert_eq!(long.len(), REASON_ROWS + 1);
        assert_eq!(long[REASON_ROWS], "…");
    }

    #[test]
    fn a_picture_stands_below_the_last_line() {
        let rows = [row("Card", 7), row("Other", 9)];
        let last =
            |shows| page(("a.kt", State::Known), &rows, (Some(0), shows, UNDRAWN), 24).last();
        assert_eq!(last(Shows::Picture), 2);
        assert_eq!(last(Shows::Checking), 2);
        assert_eq!(last(Shows::Failed("no such\nname")), 6);
    }

    #[test]
    fn what_a_preview_shows_is_said_below_the_rows() {
        let rows = [row("Card", 7)];
        let said = |shows| {
            let page = page(("a.kt", State::Known), &rows, (Some(0), shows, UNDRAWN), 24);
            page.text.split_once('\n').unwrap().1.to_owned()
        };
        assert_eq!(said(Shows::Picture), "");
        let whole = |shows, columns| {
            let mut page = page(("a.kt", State::Known), &rows, (Some(0), shows, UNDRAWN), 60);
            page.is_of(
                (As::MAC, None, true),
                (Kind::new(false, true), false),
                shows,
                columns,
            );
            page.text.split_once('\n').unwrap().1.to_owned()
        };
        assert_eq!(whole(Shows::Picture, 10), " whole screen · z goes back");
        assert_eq!(whole(Shows::Checking, 60), " being checked · whole screen");
        assert_eq!(whole(Shows::Checking, 29), " being checked", "no room");
        assert_eq!(whole(Shows::Drawing, 60), " Drawing… C-g ends it");
        let dark = |whole, shows| {
            let mut page = page(("a.kt", State::Known), &rows, (Some(0), shows, UNDRAWN), 60);
            page.is_of(
                (As::MAC, None, true),
                (Kind::new(true, whole), false),
                shows,
                60,
            );
            page.text.split_once('\n').unwrap().1.to_owned()
        };
        assert_eq!(dark(false, Shows::Picture), " dark · d goes back");
        assert_eq!(dark(true, Shows::Picture), " dark · whole screen");
        assert_eq!(dark(false, Shows::Checking), " being checked · dark");
        assert_eq!(
            said(Shows::Starting),
            " Starting the simulator… C-g ends it"
        );
        assert_eq!(said(Shows::Drawing), " Drawing… C-g ends it");
        assert_eq!(said(Shows::Old), " old · drawing again…");
        assert_eq!(said(Shows::Checking), " being checked");
        assert_eq!(said(Shows::Unchecked), " not checked · g draws it");
        assert_eq!(said(Shows::Stale), " old: the code changed · g draws it");
        assert_eq!(
            said(Shows::Failed("no such\nname")),
            "\n Not drawn\n no such\n name\n"
        );
    }

    #[test]
    fn a_picture_as_on_a_device_says_what_differs_from_the_usual() {
        let rows = [row("Card", 7)];
        let iphone_as = |(large, wide, model), goes_back, kind| {
            let mut page = page(
                ("a.kt", State::Known),
                &rows,
                (Some(0), Shows::Picture, UNDRAWN),
                60,
            );
            let drawn_as = As {
                on: On::IPhone,
                large,
                model: None,
                wide,
            };
            page.is_of(
                (drawn_as, model, goes_back),
                (kind, kind.whole),
                Shows::Picture,
                60,
            );
            page.text.split_once('\n').unwrap().1.to_owned()
        };
        let iphone = |goes_back, kind| iphone_as((false, false, None), goes_back, kind);
        assert_eq!(
            iphone_as((false, false, Some("iPhone 17e")), true, Kind::default()),
            " iPhone 17e · i goes back"
        );
        assert_eq!(
            iphone_as((true, false, None), true, Kind::new(true, false)),
            " iPhone · largest text · dark"
        );
        assert_eq!(
            iphone_as((true, true, Some("iPad (A16)")), true, Kind::default()),
            " iPad (A16) · landscape · largest text"
        );
        assert_eq!(iphone(true, Kind::default()), " iPhone · i goes back");
        assert_eq!(iphone(false, Kind::default()), " iPhone", "not for the Mac");
        assert_eq!(
            iphone(true, Kind::new(true, true)),
            " iPhone · dark · whole screen · still changing"
        );
    }
}
