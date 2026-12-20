//! The picture viewer (ADR 0325): the pictures of one grid of a transcript, one at a time, each its
//! kept file in image-mode in a float over the windows, which `n` and `p`, and a press on its
//! sides, turn to the next and the previous.
//!
//! Must not depend on: how a picture is decoded or drawn. The float is the editor's, and the
//! images' host shows the buffer it shows; this says which, and how large.
//!
//! - It turns through its grid's pictures, not those of their directory, and stops at the first
//!   and the last.
//! - The float keeps one size while it turns: as large as the largest of them shows at a picture's
//!   pixel to a logical pixel, within the room there is.
//! - A file shows once it is loaded, as only then is it known to hold no secret. The picture
//!   before stays until then.
//! - Its buffers are its own: turned from or closed, it kills the one it opened, but none the
//!   person had open, nor one a window shows.
//! - The picture it shows is the one at point in the transcript, so that it is there however the
//!   float closes: by its key, by a key that acts beneath, or by a press beside it.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::frame::{Bound, FloatPlace, Percent};

use super::super::Native;
use super::super::drawing::draw;
use super::{files_at, names_at};
use crate::app::App;
use crate::app::draw::{PictureSays, picture_cells};
use crate::sessions::native::point;
use crate::sessions::native::render::PictureLine;
use crate::sessions::worker::SessionKey;

/// The fewest columns and rows of text the float has where there is room, so that its edges hold
/// its words around a small picture.
const LEAST: (usize, usize) = (52, 8);

/// The columns and rows it has while no picture's size is known.
const UNKNOWN: (usize, usize) = (100, 30);

/// The pictures of one grid: what its label is under, its kept files and the names its label
/// gives them, and which is at point.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Group {
    /// Under a folded turn's line, not a call's or the person's message's.
    of_turn: bool,
    files: Vec<String>,
    names: Vec<String>,
    at: usize,
}

/// The viewer, while it is open.
#[derive(Debug)]
pub(in super::super) struct Viewer {
    key: SessionKey,
    group: Group,
    /// What the float says of the picture it shows.
    says: PictureSays,
    /// The buffer the float shows, once the first picture is loaded.
    shows: Option<BufferId>,
    /// The picture it turns to, by its place in the group, and its buffer, while it loads.
    next: Option<(usize, BufferId)>,
    /// The buffers it opened itself.
    own: Vec<BufferId>,
    /// The columns and rows its float was given.
    size: (usize, usize),
}

/// The pictures of the grid whose label is `line`, at byte `within` of row `at`: `None` for the
/// label of one picture, or of a grid with one that was not kept.
pub(super) fn group_at(
    native: &Native,
    at: usize,
    within: usize,
    line: PictureLine,
) -> Option<Group> {
    line.grid()?;
    let (files, on) = files_at(native, at, within, line)?;
    let files: Vec<String> = files.into_iter().map(str::to_owned).collect();
    let names = names_at(native, at, within, line).filter(|names| names.len() == files.len())?;
    Some(Group {
        of_turn: line.of_turn(),
        files,
        names,
        at: on,
    })
}

/// What the float says of picture `at` of `names`.
fn says_of(names: &[String], at: usize) -> PictureSays {
    PictureSays {
        name: names.get(at).cloned().unwrap_or_default(),
        place: format!("{} / {}", at + 1, names.len()),
        beside: [at > 0, at + 1 < names.len()],
    }
}

/// Where `steps` on from `at` goes among `count` pictures, and what to say where it is cut short at
/// an end.
fn turned(at: usize, steps: i64, count: usize) -> (usize, Option<&'static str>) {
    let last = count.saturating_sub(1);
    let by = usize::try_from(steps.unsigned_abs()).unwrap_or(usize::MAX);
    if steps < 0 {
        let cut = (by > at).then_some("No previous picture");
        (at.saturating_sub(by), cut)
    } else {
        let cut = (by > last - at).then_some("No next picture");
        (at.saturating_add(by).min(last), cut)
    }
}

/// The columns and rows of text a float takes to show each of the pictures of `sizes`, as shown,
/// at a pixel of it to a logical pixel at the display's `scale`, with cells of `cell` pixels, and
/// smaller where it would not fit in `room`, its most columns and rows.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a picture's sides and a frame's pixels fit an f64, and the results are whole, \
              positive and at most the room's"
)]
fn size_for(
    sizes: &[(u32, u32)],
    room: (usize, usize),
    cell: (f64, f64),
    scale: f64,
) -> (usize, usize) {
    // What the sides' buttons take of the columns.
    let cells = |columns| {
        picture_cells(oso_core::frame::CellRect {
            row: 0,
            column: 0,
            rows: room.1,
            columns,
        })
    };
    let sides = room.0 - cells(room.0).columns;
    let most = ((room.0 - sides) as f64 * cell.0, room.1 as f64 * cell.1);
    let (mut wide, mut tall) = (0.0_f64, 0.0_f64);
    for &(width, height) in sizes {
        let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
        let by = scale.min(most.0 / width).min(most.1 / height);
        (wide, tall) = (wide.max(width * by), tall.max(height * by));
    }
    // A rounding past a cell's end is no cell more.
    let count = |pixels: f64, cell: f64| (pixels / cell - 1e-6).ceil().max(1.0) as usize;
    let size = match sizes.is_empty() {
        true => UNKNOWN,
        false => (count(wide, cell.0) + sides, count(tall, cell.1)),
    };
    (
        size.0.max(LEAST.0).min(room.0.max(1)),
        size.1.max(LEAST.1).min(room.1.max(1)),
    )
}

/// `size` columns and rows at the anchor's centre.
fn place((columns, rows): (usize, usize)) -> FloatPlace {
    let cells = |max| Bound {
        max,
        share: Percent::new(100),
        least: 0,
    };
    FloatPlace::Centred {
        columns: cells(columns),
        rows: cells(rows),
    }
}

/// Kills buffer `id`, unless a window shows it.
fn kill_unshown(editor: &mut Editor, id: BufferId) {
    if !editor.windows().any(|window| window.buffer() == id) {
        editor.kill_buffer(id);
    }
}

impl App {
    /// Opens the viewer on `group` of session `key`, at its picture at point.
    pub(super) fn open_viewer(&mut self, key: SessionKey, group: Group) {
        self.close_viewer();
        let at = group.at;
        let says = says_of(&group.names, at);
        self.hosting.natives.viewer = Some(Viewer {
            key,
            group,
            says,
            shows: None,
            next: None,
            own: Vec::new(),
            size: UNKNOWN,
        });
        self.turn_to(at);
    }

    /// Whether the viewer's float shows `buffer`.
    pub(in crate::app) fn viewer_shows(&self, buffer: BufferId) -> bool {
        (self.hosting.natives.viewer.as_ref()).is_some_and(|viewer| viewer.shows == Some(buffer))
    }

    /// Turns the viewer `steps` pictures on, back if negative, from the one it shows or is turning
    /// to: as far as there are pictures, saying so where it stops at the last or the first.
    pub(in crate::app) fn turn_viewer(&mut self, steps: i64) {
        let Some(viewer) = &self.hosting.natives.viewer else {
            return;
        };
        let from = viewer.next.map_or(viewer.group.at, |(at, _)| at);
        let (to, cut) = turned(from, steps, viewer.group.files.len());
        if let Some(said) = cut {
            self.editor.message(said);
        }
        if to != from {
            self.turn_to(to);
        }
        self.request_redraw();
    }

    /// Opens picture `at` of the viewer's group, which the float shows once it is loaded.
    fn turn_to(&mut self, at: usize) {
        let Some(viewer) = &self.hosting.natives.viewer else {
            return;
        };
        let (key, name) = (viewer.key, viewer.group.files.get(at).cloned());
        let Some(path) = name.and_then(|name| self.kept_picture(key, &name)) else {
            // The one it shows stays.
            self.drop_unopened_viewer();
            return;
        };
        let open = (self.editor.buffers())
            .find(|(_, buffer)| !buffer.agent_pending() && buffer.path() == Some(path.as_path()))
            .map(|(id, _)| id);
        let buffer = open.or_else(|| self.visit(path, oso_core::load::UNASKED));
        let Some(viewer) = &mut self.hosting.natives.viewer else {
            return;
        };
        let left = viewer.next.take().map(|(_, buffer)| buffer);
        viewer.next = buffer.map(|buffer| (at, buffer));
        if open.is_none() {
            viewer.own.extend(buffer);
        }
        if let Some(left) = left.filter(|left| Some(*left) != buffer) {
            self.let_go(left);
        }
        self.sync_viewer();
    }

    /// Forgets a viewer that shows no picture and waits for none.
    fn drop_unopened_viewer(&mut self) {
        let empty = |viewer: &Viewer| viewer.shows.is_none() && viewer.next.is_none();
        if self.hosting.natives.viewer.as_ref().is_some_and(empty) {
            self.close_viewer();
        }
    }

    /// Kills `buffer`, which the viewer no longer shows, if it opened it.
    fn let_go(&mut self, buffer: BufferId) {
        let Some(viewer) = &mut self.hosting.natives.viewer else {
            return;
        };
        // One it shows again, or still.
        if viewer.shows == Some(buffer) || viewer.next.is_some_and(|(_, next)| next == buffer) {
            return;
        }
        let Some(at) = viewer.own.iter().position(|own| *own == buffer) else {
            return;
        };
        viewer.own.swap_remove(at);
        self.cancel_load(buffer);
        kill_unshown(&mut self.editor, buffer);
    }

    /// After an event: shows the picture the viewer turned to once it is loaded, keeps its float's
    /// size to the frame's, and lets go of its buffers once the float or the session is gone.
    pub(in crate::app) fn sync_viewer(&mut self) {
        let Some(viewer) = &self.hosting.natives.viewer else {
            return;
        };
        let (shows, next) = (viewer.shows, viewer.next);
        let closed = shows.is_some() && self.editor.buffer_float() != shows;
        if closed || !self.hosting.natives.map.contains_key(&viewer.key) {
            self.close_viewer();
            return;
        }
        if let Some((at, buffer)) = next {
            match self.editor.buffer(buffer).map(|shown| shown.loading()) {
                Some(Some(_)) => {}
                Some(None) => self.show_turned(at, buffer),
                // Its load failed, and said why.
                None => {
                    if let Some(viewer) = &mut self.hosting.natives.viewer {
                        viewer.next = None;
                        viewer.own.retain(|own| *own != buffer);
                    }
                    self.drop_unopened_viewer();
                }
            }
        }
        self.fit_viewer();
    }

    /// Shows picture `at`, loaded as `buffer`, in the viewer's float, in place of the one before.
    fn show_turned(&mut self, at: usize, buffer: BufferId) {
        let size = self.viewer_size();
        let opened = self.editor.open_picture_float(buffer, place(size));
        let Some(viewer) = &mut self.hosting.natives.viewer else {
            return;
        };
        viewer.next = None;
        if let Err(refused) = opened {
            self.editor.message(refused.to_string());
            self.let_go(buffer);
            self.drop_unopened_viewer();
            return;
        }
        let before = viewer.shows.replace(buffer).filter(|id| *id != buffer);
        (viewer.group.at, viewer.size) = (at, size);
        viewer.says = says_of(&viewer.group.names, at);
        if let Some(before) = before {
            self.let_go(before);
        }
        self.point_at_viewed();
        self.read_beside();
        self.request_redraw();
    }

    /// The columns and rows of the viewer's float, for its group's sizes in the frame as it is.
    fn viewer_size(&self) -> (usize, usize) {
        let natives = &self.hosting.natives;
        let Some((viewer, view)) = natives.viewer.as_ref().zip(self.view.as_ref()) else {
            return UNKNOWN;
        };
        let grid = view.render_state.pixel_grid();
        let ([x0, y0], [x1, y1]) = (grid.cell(0, 0), grid.cell(1, 1));
        let cell = (f64::from(x1 - x0).max(1.0), f64::from(y1 - y0).max(1.0));
        let sizes: Vec<(u32, u32)> = (viewer.group.files.iter())
            .filter_map(|name| {
                let path = self.kept_path(viewer.key, name)?;
                self.images.thumb_size(&path)?.1
            })
            .collect();
        let room = self.editor.picture_float_room();
        size_for(&sizes, room, cell, view.window.scale_factor())
    }

    /// Gives the viewer's float the size the frame now takes, where that changed.
    fn fit_viewer(&mut self) {
        let shown = self.hosting.natives.viewer.as_ref();
        let Some((buffer, had)) = shown.and_then(|viewer| Some((viewer.shows?, viewer.size)))
        else {
            return;
        };
        let size = self.viewer_size();
        if size != had && self.editor.open_picture_float(buffer, place(size)).is_ok() {
            if let Some(viewer) = &mut self.hosting.natives.viewer {
                viewer.size = size;
            }
            self.request_redraw();
        }
    }

    /// Puts the picture the viewer shows at point in its grid, whose label then names it, if the
    /// transcript still has that grid.
    fn point_at_viewed(&mut self) {
        let natives = &mut self.hosting.natives;
        let Some(viewer) = &natives.viewer else {
            return;
        };
        let Some(native) = natives.map.get_mut(&viewer.key) else {
            return;
        };
        let group = &viewer.group;
        let found = native.pictures.labels.iter().find_map(|(row, labels)| {
            labels.iter().find_map(|(range, line)| {
                let grid = line.grid().filter(|_| line.of_turn() == group.of_turn)?;
                let (files, at) = files_at(native, *row, range.start, *line)?;
                (files == group.files).then_some((*row, range.start, grid, at))
            })
        });
        let Some((row, within, grid, at)) = found.filter(|found| found.3 != group.at) else {
            return;
        };
        debug_assert!(at < group.files.len());
        let slot = (native.calls.get(&row)).and_then(|calls| point::slot(calls, within));
        let to = grid.start + group.at;
        // The grid is fitted again before the next frame, with its mark on this one.
        let place = (slot, group.of_turn);
        if let Some(change) = native.rows.picture_at_point(row, place, (&grid, to)) {
            draw(&mut self.editor, native, [change]);
        }
    }

    /// Has the pictures beside the one the viewer shows read ahead, the next first.
    fn read_beside(&mut self) {
        let Some(viewer) = &self.hosting.natives.viewer else {
            return;
        };
        let at = viewer.group.at;
        let paths = [Some(at), at.checked_add(1), at.checked_sub(1)]
            .into_iter()
            .flatten()
            .filter_map(|at| self.kept_path(viewer.key, viewer.group.files.get(at)?))
            .collect();
        self.images.view_beside(paths);
    }

    /// `RET` in the viewer, which shows `buffer`: closes it, and opens its picture in the window
    /// beside.
    pub(in crate::app) fn open_viewed(&mut self, buffer: BufferId) {
        let shown = (self.hosting.natives.viewer.as_ref())
            .filter(|viewer| viewer.shows == Some(buffer))
            .and_then(|viewer| {
                Some((viewer.key, viewer.group.files.get(viewer.group.at)?.clone()))
            });
        let Some((key, name)) = shown else {
            return;
        };
        self.close_viewer();
        if let Some(path) = self.kept_picture(key, &name) {
            self.open_kept_beside(path, &name);
        }
        self.request_redraw();
    }

    /// Closes the viewer, if it is open: its float, and the buffers it opened. The picture it
    /// showed last stays at point.
    pub(in crate::app) fn close_viewer(&mut self) {
        let Some(viewer) = self.hosting.natives.viewer.take() else {
            return;
        };
        if viewer.shows.is_some() && self.editor.buffer_float() == viewer.shows {
            self.editor.close_buffer_float();
        }
        for buffer in viewer.own {
            self.cancel_load(buffer);
            kill_unshown(&mut self.editor, buffer);
        }
        self.images.view_beside(Vec::new());
        self.request_redraw();
    }
}

impl super::super::NativeSessions {
    /// What the viewer's float says of its picture, while the viewer is open.
    pub(in crate::app) fn viewer_says(&self) -> Option<&PictureSays> {
        self.viewer.as_ref().map(|viewer| &viewer.says)
    }
}

#[cfg(test)]
mod tests;
