//! `*Downloads*` (ADR 0313, section 11): `browser-downloads` (`C-c w d`, and `J` on a page)
//! shows this run's downloads in a buffer float at the completion's place, as `*Pages*`, a row a
//! download, the newest first: its name, its state, its size and percent, and its host. It
//! shares `*Pages*`' mode and keys: `k` cancels a running download, `RET` on a finished one
//! opens its directory in Dired with point on the file, `g` writes the list again, `n` and `p`
//! choose, `C-v` and `M-v` turn a screen (`page_list::screen`), and `q` closes the float, whose
//! edge names the keys (`draw::edges`).
//!
//! Must not depend on: CEF or the threads; the downloads and the editor in, the buffer's text
//! out.
//!
//! - A name was made safe as it was placed, and a host goes through `one_line`, as `*Pages*`'
//!   rows do; each is cut with `…` to its column by the cells oso draws.
//! - `*Downloads*` names files, so it is withheld from agents, as the echo lines that name them
//!   are.
//! - oso opens nothing it downloaded (Q5 of ADR 0206): `RET` lists the directory, no more.
//! - The list is written again after each event only while its float is open, and the buffer
//!   is written only when its text changed.

use std::ops::Range;

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{Editor, PageListAct};
use oso_core::frame::FloatPlace;
use oso_core::syntax::{Highlight, Highlights};

use super::super::super::App;
use super::super::names::one_line;
use super::super::page_list::float_size;
use super::super::page_list::rows::{cells, padded};
use super::super::page_list::screen::{Line, Screen};
use super::super::sites::padded_site;
use super::{Download, Run, size};

/// `*Downloads*`' name.
const NAME: &str = crate::app::draw::edges::DOWNLOADS;
/// The float's rows.
const ROWS: usize = 14;
/// The cells between two columns.
const GAP: usize = 2;
/// The share of the room a name takes at least, in percent, when the hosts would take it.
const NAME_SHARE: usize = 70;

/// The list while its float is open.
#[derive(Debug)]
pub(in crate::app::browser) struct DownloadList {
    /// `*Downloads*`.
    buffer: BufferId,
    /// The chosen row's download, which stays chosen as the rows change.
    chosen: Option<u32>,
    /// The first row shown.
    top: usize,
    /// What was written last, to write nothing when it is the same.
    drawn: Option<Drawn>,
}

/// How a piece of the text looks: in the faces of `*Pages*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    /// A host, and how many rows are hidden.
    Quiet,
    /// A state, and a key.
    Strong,
}

/// The list written out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Drawn {
    text: String,
    /// Each look and the bytes of `text` it covers, in order.
    looks: Vec<(Range<usize>, Look)>,
    /// Where the cursor goes: the start of the chosen row's line.
    cursor: usize,
}

/// A download as its row says it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    id: u32,
    name: String,
    state: &'static str,
    /// Its size and percent, as far as they are known.
    amount: String,
    host: String,
}

impl App {
    /// `browser-downloads`: shows `*Downloads*` in its float, the newest chosen.
    pub(in crate::app::browser) fn list_downloads(&mut self) {
        let rows = rows(&self.browser.downloads);
        let Some(first) = rows.first() else {
            return self.editor.message("No downloads in this run");
        };
        let chosen = Some(first.id);
        self.close_download_list();
        let buffer = self.editor.add_internal_buffer(NAME, Mode::PageList);
        if let Some(shown) = self.editor.buffer_mut(buffer) {
            shown.withhold_from_agents();
        }
        let place = FloatPlace::CompletionPlace { rows: ROWS };
        if let Err(why) = self.editor.open_buffer_float(buffer, place) {
            let _ = self.editor.remove_internal_buffer(buffer);
            return self.editor.error(format!("Cannot show {NAME}: {why}"));
        }
        self.browser.download_list = Some(DownloadList {
            buffer,
            chosen,
            top: 0,
            drawn: None,
        });
        self.draw_download_list(&rows);
    }

    /// What a key of the list of pages asked, if `*Downloads*` is the float in front: whether
    /// it was the downloads', and so done.
    pub(in crate::app::browser) fn download_list_act(&mut self, act: PageListAct) -> bool {
        let Some(list) = &self.browser.download_list else {
            return false;
        };
        if self.editor.buffer_float() != Some(list.buffer) {
            return false;
        }
        let rows = rows(&self.browser.downloads);
        let at = chosen_index(&rows, list.chosen);
        let chosen = at.and_then(|at| self.browser.downloads.iter().rev().nth(at).cloned());
        match act {
            PageListAct::Next | PageListAct::Previous => {
                if let Some(at) = at {
                    let to = match act {
                        PageListAct::Next => (at + 1).min(rows.len() - 1),
                        _ => at.saturating_sub(1),
                    };
                    if let Some(list) = &mut self.browser.download_list {
                        list.chosen = Some(rows[to].id);
                    }
                    self.draw_download_list(&rows);
                }
            }
            PageListAct::Visit => {
                if let Some(chosen) = chosen {
                    self.show_download(&chosen);
                }
            }
            PageListAct::Close => match chosen {
                Some(chosen) if matches!(chosen.run, Run::Going { .. }) => {
                    self.cancel_download(chosen.id);
                }
                Some(_) => self
                    .editor
                    .message("Only a running download can be cancelled"),
                None => {}
            },
            PageListAct::Refresh => {
                if let Some(list) = &mut self.browser.download_list {
                    list.drawn = None;
                }
                self.draw_download_list(&rows);
            }
            PageListAct::NextScreen | PageListAct::PreviousScreen => {
                let forward = act == PageListAct::NextScreen;
                self.turn_download_list(&rows, forward);
            }
            PageListAct::Narrow => self
                .editor
                .message("Only the list of web pages is narrowed"),
        }
        self.request_redraw();
        true
    }

    /// `C-v` and `M-v`: the rows after those shown if `forward`, else those before.
    fn turn_download_list(&mut self, rows: &[Row], forward: bool) {
        let (Some((_, height)), Some(list)) =
            (float_size(&self.editor), &mut self.browser.download_list)
        else {
            return;
        };
        let (top, to) = Screen::new(rows.len(), height).turned(list.top, forward);
        list.top = top;
        list.chosen = rows.get(to).map(|row| row.id);
        self.draw_download_list(rows);
    }

    /// The download chosen in `*Downloads*`, while its float is in front.
    pub(in crate::app::browser) fn chosen_download(&self) -> Option<u32> {
        let list = self.browser.download_list.as_ref()?;
        if self.editor.buffer_float() != Some(list.buffer) {
            return None;
        }
        let rows = rows(&self.browser.downloads);
        let at = chosen_index(&rows, list.chosen)?;
        Some(rows[at].id)
    }

    /// After each event: while the list is open, its rows are written again, or its buffer
    /// taken away once its float closed.
    pub(in crate::app::browser) fn settle_download_list(&mut self) {
        let Some(list) = &self.browser.download_list else {
            return;
        };
        if self.editor.buffer_float() != Some(list.buffer) {
            return self.close_download_list();
        }
        let rows = rows(&self.browser.downloads);
        self.draw_download_list(&rows);
    }

    /// `RET`: a finished download's directory in Dired, with point on its file; the float
    /// closes. oso opens nothing it downloaded.
    fn show_download(&mut self, chosen: &Download) {
        if !matches!(chosen.run, Run::Done { .. }) {
            return self
                .editor
                .message("Only a finished download shows in Dired");
        }
        let (Some(directory), Some(name)) = (chosen.path.parent(), chosen.path.file_name()) else {
            return;
        };
        let (directory, name) = (directory.to_path_buf(), name.to_os_string());
        self.close_download_list();
        self.open_listing_of(&directory, Some(name));
    }

    /// Closes the list's float, if it shows, and takes its buffer away.
    fn close_download_list(&mut self) {
        let Some(list) = self.browser.download_list.take() else {
            return;
        };
        if self.editor.buffer_float() == Some(list.buffer) {
            self.editor.close_buffer_float();
        }
        let _ = self.editor.remove_internal_buffer(list.buffer);
    }

    /// Writes `rows` into `*Downloads*` at its float's size, unless that is what was written
    /// last; the cursor goes to the chosen row.
    fn draw_download_list(&mut self, rows: &[Row]) {
        let Some((columns, height)) = float_size(&self.editor) else {
            return;
        };
        let Some(list) = &mut self.browser.download_list else {
            return;
        };
        let at = chosen_index(rows, list.chosen).unwrap_or(0);
        list.chosen = rows.get(at).map(|row| row.id);
        let screen = Screen::new(rows.len(), height);
        list.top = screen.settled(list.top, at);
        let drawn = draw(rows, at, (&screen.lines(list.top), columns));
        let buffer = list.buffer;
        if list.drawn.as_ref() != Some(&drawn) {
            write(&mut self.editor, buffer, &drawn);
        }
        self.editor.set_buffer_float_cursor(buffer, drawn.cursor);
        list.drawn = Some(drawn);
    }
}

/// The rows of `downloads`, the newest first.
fn rows(downloads: &[Download]) -> Vec<Row> {
    (downloads.iter().rev())
        .map(|download| Row {
            id: download.id,
            name: download.name.clone(),
            state: state(download.run),
            amount: amount(download.run),
            host: one_line(&download.host),
        })
        .collect()
}

/// The word for how a download goes.
fn state(run: Run) -> &'static str {
    match run {
        Run::Going { .. } => "running",
        Run::Done { .. } => "done",
        Run::Cancelled => "cancelled",
        Run::Interrupted => "failed",
    }
}

/// A download's size and percent, as far as they are known: `1.0 MiB of 4.0 MiB  25%` while it
/// runs, `1.0 MiB` while its size is unknown or once it is done, and nothing once it ended
/// otherwise.
fn amount(run: Run) -> String {
    match run {
        Run::Going {
            received,
            total: Some(total),
        } => {
            let percent = u128::from(received.min(total)) * 100 / u128::from(total.max(1));
            format!("{} of {}  {percent}%", size(received), size(total))
        }
        Run::Going {
            received,
            total: None,
        } => size(received),
        Run::Done { bytes } => size(bytes),
        Run::Cancelled | Run::Interrupted => String::new(),
    }
}

/// The index of the row of `chosen`, else the first row's, if there is one.
fn chosen_index(rows: &[Row], chosen: Option<u32>) -> Option<usize> {
    if rows.is_empty() {
        return None;
    }
    Some(
        chosen
            .and_then(|id| rows.iter().position(|row| row.id == id))
            .unwrap_or(0),
    )
}

/// `lines` of `rows`, with `chosen` marked, in `columns`.
fn draw(rows: &[Row], chosen: usize, (lines, columns): (&[Line], usize)) -> Drawn {
    let mut out = Drawn::default();
    let widths = widths(rows, columns);
    for (line, shown) in lines.iter().enumerate() {
        if line > 0 {
            out.text.push('\n');
        }
        let Some(at) = shown.row() else {
            let more = shown.more().unwrap_or_default();
            piece(
                &mut out,
                padded(&more, columns).trim_end(),
                Some(Look::Quiet),
            );
            continue;
        };
        let row = &rows[at];
        let start = out.text.len();
        if at == chosen {
            out.cursor = start;
        }
        let gap = " ".repeat(GAP);
        piece(&mut out, &padded(&row.name, widths.name), None);
        piece(&mut out, &gap, None);
        piece(
            &mut out,
            &padded(row.state, widths.state),
            Some(Look::Strong),
        );
        piece(&mut out, &gap, None);
        piece(&mut out, &padded(&row.amount, widths.amount), None);
        piece(&mut out, &gap, None);
        piece(
            &mut out,
            &padded_site(&row.host, widths.host),
            Some(Look::Quiet),
        );
        let kept = out.text.trim_end().len().max(start);
        out.text.truncate(kept);
        out.looks.retain(|(range, _)| range.start < kept);
        if let Some((range, _)) = out.looks.last_mut() {
            range.end = range.end.min(kept);
        }
    }
    out
}

/// Writes `text` at the end of `out`, looking as `look` says.
fn piece(out: &mut Drawn, text: &str, look: Option<Look>) {
    let start = out.text.len();
    out.text.push_str(text);
    if let Some(look) = look
        && !text.is_empty()
    {
        out.looks.push((start..out.text.len(), look));
    }
}

/// The columns' widths in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Widths {
    name: usize,
    state: usize,
    amount: usize,
    host: usize,
}

/// The columns' widths in `columns`: the state and the amount as wide as their widest, the name
/// as wide as the longest, but leaving the hosts their room, and at least [`NAME_SHARE`]
/// percent of what is left.
fn widths(rows: &[Row], columns: usize) -> Widths {
    let longest = |of: fn(&Row) -> &str| rows.iter().map(|row| cells(of(row))).max().unwrap_or(0);
    let state = longest(|row| row.state);
    let amount = longest(|row| &row.amount);
    let room = columns.saturating_sub(state + amount + 3 * GAP);
    let least = room * NAME_SHARE / 100;
    let name =
        longest(|row| &row.name).min(room.saturating_sub(longest(|row| &row.host)).max(least));
    Widths {
        name,
        state,
        amount,
        host: room - name,
    }
}

/// Writes `drawn` into `buffer`, with its looks, in the faces of `*Spaces*`, as `*Pages*`.
fn write(editor: &mut Editor, buffer: BufferId, drawn: &Drawn) {
    editor.set_internal_text(buffer, &drawn.text);
    let mut highlights = Highlights::new(drawn.text.len());
    for (range, look) in &drawn.looks {
        let face = match look {
            Look::Quiet => Highlight::SessionQuiet,
            Look::Strong => Highlight::SessionStrong,
        };
        highlights.replace(range.clone(), [(range.len(), Some(face))]);
    }
    let _ = editor.set_internal_highlights(buffer, highlights);
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
