//! What is drawn over a web page's view (ADR 0313, sections 1 and 2, as amended): the dim of a
//! page in a window not in use, and its chip, read from the frame's statuses, as the window's
//! header would be. The host turns them into the window layer's overlay.
//!
//! Must not depend on: the browser, CEF or the window layer; a frame only reads the editor's
//! state.
//!
//! - A page's window has no header row (ADR 0314), so under the header layout its chip says
//!   what its header would. The selected window's chip, at its top right, says the whole page
//!   line, as the modeline did: oso's words, the site, the path and the title dim, then how far
//!   it has loaded, where the keys go, the zoom and the frame's downloads; and before it the
//!   frame's marks, `Agent` or `⚠ Agent asks · C-c C-j`, `● REC` and the sessions' `⚠` and `●`,
//!   and after it the space (the author, 2026-12-17). A window not selected has a name pill at
//!   its top left, `*web: HOST*`, and oso's words where the page is not plain `https`.
//! - A page that is not secure, whose certificate was refused, whose load failed or whose
//!   renderer ended has oso's words in the warning face.
//! - Under the modeline layout a page keeps its modeline, and has no chip.
//! - A page in a window not in use is dimmed by `[ui] inactive_dim`, as the other windows'
//!   panes are (ADR 0298), under either layout.
//! - Under `[ui] messages = "toast"`, the selected page's chip starts with the frame's
//!   warnings, and a message or a tell shows in a toast's chip of its own, at the cells its
//!   toast takes in the page's window, and a one-row ask on the ask line's (ADR 0323).

use std::borrow::Cow;

use oso_core::buffer::PageSecurity;
use oso_core::editor::{Editor, Status};
use oso_core::frame::CellRect;
use oso_core::minibuffer::{cells_of, cut_to};
use oso_core::window::WindowId;
use oso_render::Face;

use super::super::Cells;
use super::super::toast::Toast;
use super::ask::{PageAsk, page_ask};

use super::super::tiled::in_use::is_in_use;
use super::super::tiled::modeline::agent_face;

/// Where a chip goes over its page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Corner {
    /// The name pill of a window not selected.
    TopLeft,
    /// The selected window's chip.
    TopRight,
}

/// What is drawn over the page a tiled window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct PageDress {
    pub(in crate::app) window: WindowId,
    /// Dimmed as a window not in use (ADR 0298).
    pub(in crate::app) dimmed: bool,
    /// Its chip, if it has one: where, and its text in its faces, with no blank at either end.
    pub(in crate::app) chip: Option<(Corner, Vec<(String, Face)>)>,
    /// A toast's chip, the selected page's under toasts (ADR 0323).
    pub(in crate::app) tell: Option<PageTell>,
    /// The ask line, the selected page's while a one-row ask reads there (ADR 0323).
    pub(in crate::app) ask: Option<PageAsk>,
}

/// A toast over a selected page, as its chip draws it (ADR 0323).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct PageTell {
    /// The cells its panel takes, from the top left of the page's text, which its view covers.
    pub(in crate::app) cells: CellRect,
    /// Its rows, each in its faces.
    pub(in crate::app) rows: Vec<Vec<(String, Face)>>,
    /// It says something failed: its edge is in the error face.
    pub(in crate::app) error: bool,
}

/// The toast over the selected page `status` is about, as a chip, while one shows.
fn page_tell(editor: &Editor, status: &Status) -> Option<PageTell> {
    let toast = Toast::on_page(editor, status)?;
    let text = editor.tiled_regions().text;
    let (outer, error) = (toast.outer(), toast.error());
    let spans = toast.spans(&status.echo);
    Some(PageTell {
        cells: CellRect {
            row: outer.row - text.row,
            column: outer.column - text.column,
            ..outer
        },
        rows: spans.chip_rows(),
        error,
    })
}

#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
impl super::super::View {
    /// What the last frame kept, for what is drawn over its pages.
    pub(in crate::app) fn frame_cells(&self) -> &Cells {
        &self.cells
    }
}

/// What is drawn over each tiled window's page, of `statuses` and `cells`, the frame's, into
/// `out`; a page in a window not in use is dimmed while `dim` is over 0.
pub(in crate::app) fn page_dresses(
    editor: &Editor,
    (statuses, cells): (&[(WindowId, Status)], &Cells),
    dim: f32,
    out: &mut Vec<PageDress>,
) {
    out.clear();
    let windows = editor.frame().windows();
    let undocked = (windows.iter())
        .filter(|(id, _)| (editor.window_by_id(*id)).is_some_and(|w| w.docked().is_none()))
        .count();
    let in_use = editor.tiled().0;
    for (id, status) in statuses {
        let Some(window) = editor.window_by_id(*id) else {
            continue;
        };
        let Some(buffer) = editor
            .buffer(window.buffer())
            .filter(|buffer| buffer.is_page())
        else {
            continue;
        };
        // A window with a status row of its own, under the modeline layout, keeps it.
        let headless =
            (editor.frame().regions(*id)).is_some_and(|regions| regions.header.rows == 0);
        let insecure = buffer.page_line().is_some_and(|line| {
            matches!(
                line.security,
                PageSecurity::NotSecure
                    | PageSecurity::CertificateRefused
                    | PageSecurity::Failed
                    | PageSecurity::Ended
            )
        });
        let selected = editor.tiled().0.id() == *id;
        let chip = if !headless {
            None
        } else if status.selected {
            let warnings = if editor.toasts() {
                &status.warnings[..]
            } else {
                ""
            };
            Some((Corner::TopRight, selected_chip(status, warnings, insecure)))
        } else {
            let columns = (editor.frame().regions(*id)).map_or(0, |regions| regions.text.columns);
            let pill = name_pill(buffer.name(), status, insecure, columns);
            Some((Corner::TopLeft, pill))
        };
        out.push(PageDress {
            window: *id,
            dimmed: dim > 0.0 && undocked >= 2 && !is_in_use(editor, in_use, *id),
            chip: chip.filter(|(_, spans)| !spans.is_empty()),
            tell: selected.then(|| page_tell(editor, status)).flatten(),
            ask: selected.then(|| page_ask(editor, status, cells)).flatten(),
        });
    }
}

/// The selected window's chip: `warnings`, the frame's marks, the page line and the space.
fn selected_chip(status: &Status, warnings: &str, insecure: bool) -> Vec<(String, Face)> {
    let dictation = if status.dictation.starts_with('●') {
        Face::Dictation
    } else {
        Face::Prompt
    };
    let (waiting, done) =
        (status.sessions).split_at(status.sessions.find('●').unwrap_or(status.sessions.len()));
    let [words, site, path, title, tail] = status.page_parts();
    let words_face = if insecure { Face::Warning } else { Face::Float };
    let spans = [
        (warnings, Face::Warning),
        (status.agent_drawn(), agent_face(status)),
        (status.dictation, dictation),
        (waiting, Face::SessionAlert),
        (done, Face::SessionDone),
        (words.0, words_face),
        (site.0, Face::Float),
        (path.0, Face::Prompt),
        (title.0, Face::Prompt),
        (tail.0, Face::Float),
        (&status.space[..], Face::Prompt),
    ];
    trimmed(&spans)
}

/// A window not selected's pill: its buffer's name, and oso's words where the page is not plain
/// `https`. On a page of `columns` too narrow for both, the words never give way (ADR 0313,
/// section 1): the name is cut from its start, as a site is, or left out, and the words are cut,
/// with `…`, only where they have no room alone.
fn name_pill(name: &str, status: &Status, insecure: bool, columns: usize) -> Vec<(String, Face)> {
    let [words, ..] = status.page_parts();
    let words = if insecure { words.0.trim() } else { "" };
    // Less a cell of page and one of the pill at each side.
    let room = columns.saturating_sub(4);
    let (shown, cut) = cut_to(words, room);
    let words = [if words.is_empty() { "" } else { "  " }, shown, cut].concat();
    let name = keep_end(name, room.saturating_sub(cells_of(&words)));
    trimmed(&[(&name, Face::Float), (&words, Face::Warning)])
}

/// The end of `name` in `cells` cells, after a `…` where its start is cut, or nothing where
/// fewer than [`NAME_LEAST`] would show.
fn keep_end(name: &str, cells: usize) -> Cow<'_, str> {
    if cells_of(name) <= cells {
        return name.into();
    }
    if cells < NAME_LEAST {
        return "".into();
    }
    let end = (name.char_indices().map(|(at, _)| &name[at..]))
        .find(|end| cells_of(end) < cells)
        .unwrap_or_default();
    format!("…{end}").into()
}

/// The fewest cells a cut name is shown in.
const NAME_LEAST: usize = 6;

/// `spans` as owned text, the empty ones left out, with no blank before the first nor after the
/// last, and a span's leading blanks left out after one that ends in its own, so that two
/// parts are two blanks apart, as in the modeline.
fn trimmed(spans: &[(&str, Face)]) -> Vec<(String, Face)> {
    let mut out: Vec<(String, Face)> = Vec::new();
    for (text, face) in spans.iter().filter(|(text, _)| !text.trim().is_empty()) {
        let blank_before = out.last().is_none_or(|(last, _)| last.ends_with(' '));
        let text = if blank_before {
            text.trim_start()
        } else {
            text
        };
        out.push((text.to_owned(), *face));
    }
    if let Some((last, _)) = out.last_mut() {
        *last = last.trim_end().to_owned();
    }
    out
}

#[cfg(test)]
mod tests;
