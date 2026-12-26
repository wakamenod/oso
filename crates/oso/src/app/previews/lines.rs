//! The text of the list of previews (ADR 0360, step 3): a row for each, its name and its line at
//! the right, the chosen one marked, and below them that nothing is drawn yet.
//!
//! Must not depend on: the editor or what is chosen how; it gets rows and a width.

use std::ops::Range;

use oso_core::editor::NamedPreview;
use oso_core::minibuffer::{cells_of, cut_to};
use oso_core::syntax::{Highlight, Highlights};

/// What stands below the rows until a step draws a picture, after the language.
const NOT_DRAWN: &str = "previews are listed, not drawn yet.";
/// What a preview with no name is called.
const NO_NAME: &str = "—";

/// What is known of the file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Known,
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

    /// Its faces, over its whole text.
    pub(super) fn highlights(&self) -> Highlights {
        let mut out = Highlights::new(self.text.len());
        for (range, face) in &self.faces {
            out.replace(range.clone(), [(range.len(), Some(*face))]);
        }
        out
    }
}

/// The list of the file called `name`, in `language`, for a window of `columns`.
pub(super) fn page(
    (name, language, state): (&str, &str, State),
    rows: &[NamedPreview],
    chosen: Option<usize>,
    columns: usize,
) -> Page {
    let mut page = Page {
        text: String::new(),
        row: 0,
        faces: Vec::new(),
    };
    let said = match state {
        State::Known if rows.is_empty() => format!("No previews in {name}"),
        State::Known => String::new(),
        State::Unknown => format!("The previews of {name} are not known"),
        State::Closed => format!("{name} is closed"),
    };
    if !said.is_empty() {
        page.push(&format!(" {said}"), Some(Highlight::SessionFaint));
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
    page.push("\n", None);
    page.push(
        &format!(" {language} {NOT_DRAWN}"),
        Some(Highlight::SessionFaint),
    );
    page
}

#[cfg(test)]
mod tests {
    use super::{Highlight, NamedPreview, State, cells_of, page};

    fn row(name: &str, line: usize) -> NamedPreview {
        NamedPreview {
            name: name.to_owned(),
            line,
            start: 0,
            end: 1,
            definition: 0..1,
        }
    }

    #[test]
    fn each_preview_has_its_name_and_its_line_at_the_right() {
        let rows = [
            row("Card, short", 14),
            row("カードの長い名前", 18),
            row("", 122),
        ];
        let page = page(("Card.swift", "Swift", State::Known), &rows, Some(1), 24);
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
        assert_eq!(lines[4], " Swift previews are listed, not drawn yet.");
        assert_eq!(page.row, 1);
        let chosen = page.text.find('カ').unwrap();
        let highlights = page.highlights();
        assert_eq!(highlights.at(chosen), Some(Highlight::EnghiCurrent));
        assert_eq!(highlights.at(1), None);
    }

    #[test]
    fn a_name_too_long_is_cut_and_a_narrow_window_does_not_panic() {
        let rows = [row(&"long ".repeat(20), 7)];
        let wide = page(("a.kt", "Kotlin", State::Known), &rows, None, 20);
        let first = wide.text.lines().next().unwrap();
        assert!(first.contains('…') && first.ends_with("  7"), "{first:?}");
        assert_eq!(cells_of(first), 19);
        let last = wide.text.lines().last().unwrap();
        assert_eq!(last, " Kotlin previews are listed, not drawn yet.");
        for columns in 0..6 {
            page(("a.kt", "Kotlin", State::Known), &rows, Some(0), columns);
        }
    }

    #[test]
    fn a_file_with_no_previews_or_none_known_says_so() {
        let said = |state| page(("Card.swift", "Swift", state), &[], None, 40).text;
        assert_eq!(said(State::Known), " No previews in Card.swift");
        assert_eq!(
            said(State::Unknown),
            " The previews of Card.swift are not known"
        );
        assert_eq!(said(State::Closed), " Card.swift is closed");
    }
}
