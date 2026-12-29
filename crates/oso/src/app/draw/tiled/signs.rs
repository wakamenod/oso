//! What a native session's rows draw as pictures (ADR 0355): the icon of each tool and of the one
//! file a call works on, over blanks of the row's text, and the mark of a call that runs, which turns,
//! or failed.
//!
//! Must not depend on: key presses or commands; a frame only reads the sessions' rows. What a sign
//! stands for is the sessions' to say, and nothing of a row's text is read here.

use oso_core::editor::Editor;
use oso_render::{Face, Icon};

use super::WindowCells;
use super::composer::shell;
use crate::app::draw::icons::of_file;
use crate::app::sessions::NativeSessions;
use crate::sessions::native::render::{Icon as Does, Sign};

/// Fills in what each tiled window that shows a session of `natives` draws as pictures, after
/// [`super::fill`] laid its rows out.
pub(in crate::app::draw) fn fill(
    editor: &Editor,
    natives: Option<&NativeSessions>,
    cells: &mut [WindowCells],
) {
    for (cells, (id, regions)) in cells.iter_mut().zip(editor.frame().windows()) {
        cells.sign = shell::sign(editor, natives, (*id, regions), &cells.screen);
        let WindowCells {
            screen,
            marks,
            status,
            ..
        } = cells;
        let icons = &mut status.signs;
        icons.clear();
        status.turning.clear();
        let shown = editor.drawn_window(*id);
        let Some((natives, (window, buffer, regions))) = natives.zip(shown) else {
            continue;
        };
        if !buffer.is_native_session() {
            continue;
        }
        let rows = screen.in_view(regions.text.rows);
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            continue;
        };
        // The window's last row may end the buffer, and a row's end is not in it.
        let shown = first.start..last.end.saturating_add(1);
        let step = natives.turning(window.buffer());
        status.step = step.unwrap_or_default();
        natives.signs_in(window.buffer(), shown, |at, sign| match sign {
            Sign::Tool(does) => {
                let (icon, face) = of_tool(*does);
                icons.push((at, icon, face));
            }
            Sign::File(path) => {
                let (icon, face) = of_file(path);
                icons.push((at, icon, face));
            }
            Sign::State { runs } => {
                marks.push(at);
                if *runs && step.is_some() {
                    status.turning.push(at);
                }
            }
        });
    }
}

/// Whether a mark that turns is in view in one of `cells`.
pub(in crate::app::draw) fn turns(cells: &[WindowCells]) -> bool {
    cells.iter().any(|cells| !cells.status.turning.is_empty())
}

/// The icon of what a tool does, and its colour.
fn of_tool(does: Does) -> (Icon, Face) {
    match does {
        Does::Read => (Icon::Document, Face::SessionIconRead),
        Does::Write => (Icon::Write, Face::SessionIconWrite),
        Does::Shell => (Icon::Terminal, Face::SessionIconShell),
        Does::Search => (Icon::Search, Face::SessionIconSearch),
        Does::Agent => (Icon::Agent, Face::SessionIconAgent),
        Does::Web => (Icon::WebPage, Face::SessionIconWeb),
        Does::Task => (Icon::Tasks, Face::SessionIconTask),
        Does::Other => (Icon::Tool, Face::SessionIconOther),
    }
}

#[cfg(test)]
mod tests;
