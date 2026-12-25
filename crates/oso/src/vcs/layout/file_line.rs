//! A file's line in a status (ADR 0127, ADR 0355): its letters, its icon's blanks, its path, and
//! its counts in the column or right after the path.
//!
//! Must not depend on: `app`, `dispatch`, git or the file system; a pure function of the file and
//! the view.

use oso_core::syntax::Highlight;

use super::lines::{write_counts, write_counts_in};
use super::write::Out;
use super::{File, Numbers, View, numbers};
use crate::dired::rows::push_name;

/// A file's line: its letters, its icon, its path, then its counts in the status's column for
/// them, `numbers`, or two blanks past its path with none.
pub(super) fn file_line(out: &mut Out, file: &File, (view, numbers): (&View, Option<Numbers>)) {
    out.part(&file.letters, Some(Highlight::GitDetail));
    out.part(b" ", None);
    if let Some(icon_of) = view.icons {
        out.icon(icon_of(&String::from_utf8_lossy(&file.path)));
    }
    let path = shown_path(file);
    out.part(&path, None);
    let numbers = numbers::holding(numbers, file, view);
    if let (Some(numbers), Some(counts)) = (numbers, file.counts) {
        let past = numbers::path_end(&path, view);
        out.blanks(numbers.column.saturating_sub(past));
        match counts {
            Some(counts) => write_counts_in(out, counts, numbers),
            None => out.part(b"binary", Some(Highlight::GitDetail)),
        }
        return out.end_line();
    }
    match file.counts {
        Some(Some(counts)) => write_counts(out, counts),
        Some(None) => out.part(b"  binary", Some(Highlight::GitDetail)),
        None => {}
    }
    out.end_line();
}

/// `file`'s path as its line shows it, with the one it was renamed or copied from before it.
pub(super) fn shown_path(file: &File) -> Vec<u8> {
    let mut path = Vec::new();
    if let Some(from) = &file.from {
        push_name(&mut path, from);
        path.extend_from_slice(b" -> ");
    }
    push_name(&mut path, &file.path);
    path
}
