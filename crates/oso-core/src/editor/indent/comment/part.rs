//! The comment markers of a line by the part of the file that holds it (ADR 0367): in a Vue component
//! a script's are JavaScript's, a style's are CSS's, and the template's are the mode's own. In PHP the
//! HTML around it has HTML's (ADR 0366), and a Blade template has its own and PHP's (ADR 0372).
//!
//! Must not depend on: `command` or `keymap`; it reads a buffer.

use super::Markers;
use crate::buffer::{Buffer, Mode};
use crate::display_map::DisplaySnapshot;
use crate::sexp::{Parts, Syntax, Table};

/// The markers of a line by the part that holds `at`, a place of it, `own` in a mode with one language, and how its text
/// reads. `None` where a component's part is too far to find.
pub(super) fn reading<'a>(
    buffer: &'a Buffer,
    display: &'a DisplaySnapshot,
    own: Markers,
    at: usize,
    parts: &mut Parts,
) -> Option<(Markers, Syntax<'a>)> {
    let syntax = Syntax::new(display, buffer.highlights(), Table::of(buffer.mode()));
    let syntax = syntax.at_with(at, parts).ok()?;
    let (start, end) = match syntax.table() {
        Table::Script | Table::Scss if buffer.mode() == Mode::Vue => ("//", ""),
        Table::Css if buffer.mode() == Mode::Vue => ("/*", "*/"),
        Table::Php if buffer.mode() == Mode::Blade => ("//", ""),
        // In a Blade template it is an `@verbatim`'s, which holds no comment of Blade's.
        Table::Html if matches!(buffer.mode(), Mode::Php | Mode::Blade) => ("<!--", "-->"),
        _ => return Some((own, syntax)),
    };
    Some((Markers { start, end }, syntax))
}
