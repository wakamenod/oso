//! The words of a list's first line (ADR 0368): how much it lists, of what, and what was left out.
//!
//! Must not depend on: the editor's state, or the host's threads or I/O.

use super::ResultLine;
use crate::editor::results::PlacesKind;

/// What a list's first line says of its search.
pub struct ResultsHeading<'a> {
    /// What was typed, if it may show.
    pub input: Option<&'a str>,
    /// The project's name.
    pub project: &'a str,
    /// The search stopped at a limit, or could not read some file.
    pub cut: bool,
    /// The places it lists, and how many of them were left out as their files may
    /// hold secrets.
    pub places: Option<(PlacesKind, usize)>,
}

/// The list's first line.
pub(super) fn title(heading: &ResultsHeading<'_>, lines: &[ResultLine]) -> String {
    let mut files = 0;
    let mut last: Option<&str> = None;
    for line in lines {
        if last != Some(&*line.path) {
            files += 1;
            last = Some(&line.path);
        }
    }
    let count = counted(lines.len(), files);
    if let Some((kind, left_out)) = heading.places {
        let (what, project) = (kind.listed_as(), printable(heading.project));
        let secret = match left_out {
            0 => String::new(),
            1 => "; 1 place left out: its file may hold secrets".to_owned(),
            _ => format!("; {left_out} places left out: their files may hold secrets"),
        };
        let cut = if heading.cut {
            "; not every place could be read"
        } else {
            ""
        };
        let stops = match kind {
            PlacesKind::Breakpoints(stops) => stops.words(),
            _ => None,
        };
        let stops = stops.map_or_else(String::new, |words| format!("; also stops at {words}"));
        return format!("{count} with {what} in {project}{stops}{secret}{cut}");
    }
    let sought = (heading.input).map_or_else(
        || "what was typed".to_owned(),
        |input| format!("\"{}\"", printable(input)),
    );
    let project = printable(heading.project);
    let cut = if heading.cut {
        "; not everything was searched"
    } else {
        ""
    };
    format!("{count} for {sought} in {project}{cut}")
}

/// `12 lines in 3 files`.
pub(in crate::editor) fn counted(lines: usize, files: usize) -> String {
    if lines == 0 {
        return "No lines".to_owned();
    }
    let s = |count: usize| if count == 1 { "" } else { "s" };
    format!("{lines} line{} in {files} file{}", s(lines), s(files))
}

/// `text` with each control character as U+FFFD.
pub(super) fn printable(text: &str) -> String {
    let shown = |c: char| {
        if c.is_control() {
            char::REPLACEMENT_CHARACTER
        } else {
            c
        }
    };
    text.chars().map(shown).collect()
}
