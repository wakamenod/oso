//! Drawing: the window and its renderer, and what a frame shows: every tiled window, the echo
//! area, a server's description at point (ADR 0138), a float that shows a buffer (ADR 0193) and
//! a prompt's float (ADR 0112).
//!
//! Must not depend on: key presses or commands. Before a frame it takes in what
//! has loaded and fits the gutter to it, as a load is no input, and sets `*Spaces*`' modeline
//! note for whether the side window is selected (ADR 0140), as any key may have changed that,
//! and names the keys of an empty composer's placeholder and of a session's footer (ADR 0170);
//! otherwise a frame only reads the editor's state.
//!
//! Whatever changes the modeline or the echo area gets a frame in one place
//! ([`App::ask_for_a_frame_if_status_changed`]), so a failed command, a message from a
//! save and a load's progress need no request of their own (ADR 0063).

use std::time::Instant;

use oso_core::editor::{Editor, MatchCells, Status};
use oso_core::frame::{CellRect, FloatFamily};
use oso_core::window::{Screen, WindowId};
use oso_render::{Acquired, Face, GridRow, Pane, Redraw, RenderState};

use super::App;
use super::motion::{Group, Motion};
use super::shell::Window;
use crate::app::sessions::NativeSessions;
use crate::dispatch::OpenMenu;
use crate::sessions::list::SpaceBands;
use crate::terminal::hosted::Terminals;
use crate::text;

mod around;
mod beneath;
mod capture;
mod chip;
#[cfg(feature = "dev")]
mod dev;
#[cfg(target_os = "macos")]
mod devices;
mod echo;
pub(super) mod edges;
pub(in crate::app) mod float;
mod grids;
pub(super) mod icons;
mod images;
mod key_list;
mod menu;
mod open;
mod origins;
pub(super) mod over;
use origins::on_grid;
mod pages;
mod presented;
use presented::Ended;
mod replace_keys;
mod request;
mod spaces;
mod theme;
mod thumbs;
mod tiled;
pub(super) mod toast;
mod transcript;
#[cfg(feature = "dev")]
pub(super) use dev::{composer_said, footer_said};

pub(super) use capture::NotCaptured;
#[cfg(target_os = "macos")]
pub(super) use devices::DeviceDrawn;
pub(super) use edges::PictureSays;
pub(super) use float::{picture_cells, picture_side};
pub(super) use images::{ImageDrawn, ImageShows};
pub(super) use pages::PageDrawn;
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub(super) use pages::{PageAsk, PageShows, PageTell, page_dress};
#[cfg(any(unix, windows))]
pub(super) use thumbs::THUMB_IDS;
pub(super) use thumbs::{Room, ThumbDrawn, block_key, grid_key, room_of, rooms_of};
pub(super) use tiled::composer::below::below_at;
pub(super) use tiled::composer::doing::has_row;
pub(super) use tiled::composer::pill::hidden_draft;
pub(super) use tiled::composer::pill::pill_at;
pub(super) use tiled::composer::{covered_from, said::attached_room};
pub(super) use tiled::listed::Listed;
pub(super) use tiled::{UpdateShown, statuses_into};
pub(in crate::app) use transcript::{BARE_ROOM, SAID_ROOM};

/// What a frame draws besides the editor's state, kept from frame to frame so that it is not
/// allocated again: each tiled window's cells (ADR 0112), the rows of the innermost prompt's
/// answer and of the buffer it previews (ADR 0088), and the cursor flash and how marks look,
/// which the app sets before a frame.
#[derive(Default)]
pub(super) struct Cells {
    windows: Vec<tiled::WindowCells>,
    /// The cursor flash and how marks look in this frame (ADR 0097, ADR 0231).
    pub(super) looks: tiled::Looks,
    answer: Screen,
    preview: Screen,
    /// The floats over the tiled panes and under a prompt's.
    beneath: beneath::Beneath,
    /// The matches a project search's preview shows (ADR 0114).
    preview_matches: MatchCells,
    /// Room for the spans and rows each frame lists, empty between frames.
    room: tiled::Room,
    /// Room for the jump's labels in the floating terminal's copy (ADR 0268), empty between
    /// frames.
    copy_labels: Vec<(CellRect, oso_render::Span<'static>)>,
    panes: Vec<Pane<'static>>,
    /// An open menu's float, worked out again only when it changes (ADR 0117).
    menu: menu::MenuCells,
    /// Room for the rows of the terminals shown, and which of them each one's are
    /// (ADR 0120).
    grid_rows: Vec<GridRow<'static>>,
    grids: Vec<(oso_core::buffer::BufferId, std::ops::Range<usize>)>,
    /// The windows a web page's view covers the text of, which the host gives (ADR 0206).
    pub(super) pages: Vec<PageDrawn>,
    /// Those of them a float covers part of, for the host after the frame.
    pub(super) covered: Vec<WindowId>,
    /// The windows that show image-mode buffers, and what they show, which the host gives
    /// (ADR 0231).
    pub(super) images: Vec<ImageDrawn>,
    /// The git statuses, whose icons and bars the windows that show them draw, which the host gives
    /// (ADR 0355).
    pub(super) statuses: tiled::changes::Statuses,
    /// The directory listings whose rows have icons, which the host gives for one frame (ADR 0355).
    pub(super) listed: Vec<Listed>,
    /// A transcript's thumbnails with pixels, by serial, which the host gives, and those the
    /// frame showed, for the host after it (ADR 0231, step 8).
    pub(super) thumbs: std::collections::HashMap<u64, ThumbDrawn>,
    pub(super) thumbs_seen: Vec<u64>,
    no_pixels: thumbs::NoPixels,
    /// Room for where each window's cells start under cards, for the renderer (ADR 0298).
    origins: Vec<(CellRect, [u32; 2])>,
    /// The keys the edge of the float that takes the keys names (ADR 0315).
    edge_keys: edges::EdgeKeys,
    /// How far an update of oso's is, which the host gives (ADR 0212).
    pub(super) update: Option<UpdateShown>,
    /// The language server that starts, in the selected window's header (ADR 0354).
    pub(super) start: tiled::Start,
    /// The key list after a prefix key, which the host gives (ADR 0117, step 6).
    pub(super) key_list: Option<std::sync::Arc<crate::dispatch::KeyListShown>>,
    /// What the pending prefix key is for, which the host gives; empty for none (ADR 0301).
    pub(super) prefix_words: String,
    /// What the frames keep of the marks of rows below a transcript's view (ADR 0308, as
    /// amended).
    below: tiled::composer::below::Seen,
    /// How far the floats that open are (ADR 0299); a capture's are in their places.
    pub(super) motion: Motion,
    /// The toast that fades once it is gone (ADR 0299).
    leaving: toast::leaving::Leaving,
    /// What the last frame drew over the windows' text (ADR 0182, "Reading").
    pub(super) over: Vec<over::Over>,
}

#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
impl Cells {
    /// The pictures of the buffer float's lines, which the host gives before a frame: the open
    /// web pages' icons (ADR 0206).
    pub(super) fn float_icons(&mut self) -> &mut Vec<Option<oso_render::PaneImage>> {
        &mut self.beneath.icons
    }

    /// How many rows a narrowed list in the buffer float has, which the host gives before a frame
    /// (ADR 0253), empty for any other, and whether it has `none`.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn take_list_count(&mut self, count: &str, none: bool) {
        self.beneath.list_count.clear();
        self.beneath.list_count.push_str(count);
        self.beneath.list_empty = none;
    }
}

impl Cells {
    /// What a space's list of pull requests shows, if one is open, which the host gives before a
    /// frame (ADR 0243).
    pub(super) fn take_pulls(&mut self, pulls: Option<edges::PullsShown>) {
        self.beneath.no_row = pulls.is_some_and(|pulls| !pulls.on_one);
        self.edge_keys.take_pulls(pulls);
    }

    /// Whether a decline of the questions whose float shows ends their agent's turn, which the host gives
    /// before a frame (ADR 0341).
    pub(super) fn take_ends_turn(&mut self, ends: bool) {
        self.edge_keys.take_ends_turn(ends);
    }

    /// Where the code is in the buffer of the description at point, which the host gives before a
    /// frame (ADR 0351).
    pub(super) fn take_described(&mut self, code: &[std::ops::Range<usize>]) {
        self.beneath.hover_code.clear();
        self.beneath.hover_code.extend_from_slice(code);
    }
}

/// The cells a list's icon takes at the start of its line, in a buffer float (ADR 0206).
pub(super) const LIST_ICON_CELLS: usize = 2;

/// `room`'s allocation, emptied, for elements that differ from its own only in their
/// lifetimes. Collecting a `Vec`'s own iterator reuses its buffer when the elements have the
/// same size and alignment, as these do.
fn reuse<T, U>(mut room: Vec<T>) -> Vec<U> {
    room.clear();
    room.into_iter().filter_map(|_| None).collect()
}

/// Calls `draw` with what the frame shows, for the renderer: every tiled window's panes, in
/// the tree's order, with their `statuses` ([`statuses_into`]), the echo area, and a prompt's
/// float over them. What they fill goes in `cells`, which a frame reuses.
#[cfg(test)]
pub(super) fn with_panes<R>(
    editor: &Editor,
    statuses: &[(WindowId, Status)],
    cells: &mut Cells,
    draw: impl FnOnce(&[Pane<'_>]) -> R,
) -> R {
    let terminals = Terminals::default();
    let bands = SpaceBands::default();
    let shown = (editor, &terminals, &bands, None);
    with_frame(shown, None, statuses, cells, draw)
}

/// What [`with_frame`] reads: the editor, the terminals, `*Spaces*`' bands, and the native
/// sessions, whose empty composers' placeholders and whose footers show (ADR 0170).
type Shows<'a> = (
    &'a Editor,
    &'a Terminals,
    &'a SpaceBands,
    Option<&'a NativeSessions>,
);

/// As [`with_panes`], with the open menu's float over the tiled panes, if one is open
/// (ADR 0117).
#[expect(
    clippy::too_many_lines,
    reason = "each kind of pane's spans are made here, as they must outlive the list of panes"
)]
pub(super) fn with_frame<R>(
    (editor, terminals, bands, natives): Shows<'_>,
    open_menu: Option<&OpenMenu<'_>>,
    statuses: &[(WindowId, Status)],
    cells: &mut Cells,
    draw: impl FnOnce(&[Pane<'_>]) -> R,
) -> R {
    let menu_shown = cells.menu.update(editor, open_menu);
    tiled::fill(editor, (bands, terminals), &mut cells.windows);
    if cells.looks.for_agent {
        cells
            .windows
            .iter_mut()
            .for_each(tiled::WindowCells::hide_debugger);
    }
    let of = (&cells.statuses, cells.looks.for_agent);
    tiled::changes::fill(editor, of, &mut cells.windows);
    tiled::signs::fill(editor, natives, &mut cells.windows);
    tiled::listed::fill(editor, &cells.listed, &mut cells.windows);
    let hosted = (bands, terminals);
    tiled::copy_float::fill(editor, hosted, &mut cells.beneath.copy_float);
    editor.prompt_screen(&mut cells.answer);
    editor.preview_screen(&mut cells.preview);
    editor.preview_cells(&cells.preview, &mut cells.preview_matches);
    cells.beneath.fill(editor);
    let as_text = cells.looks.marks_as_text;
    float::question_boxes(editor, natives, as_text, &mut cells.beneath.boxes);
    cells.beneath.say_beside(editor, natives);
    let empty = Status::default();
    let status = tiled::tiled_status(editor, statuses).unwrap_or(&empty);
    // A message takes a prompt's echo row until the next key (ADR 0315, Q7).
    let hidden = echo::prompt_hidden(editor, status);
    let edges = edges::Edges::of(editor, (&cells.edge_keys, &cells.beneath.asked), menu_shown)
        .filter(|_| !hidden);
    let edge_lines = edges.as_ref().map(edges::Edges::lines);
    let replace_keys = replace_keys::ReplaceKeys::of(editor, status, &cells.edge_keys);
    let replace_lines = replace_keys.as_ref().map(replace_keys::ReplaceKeys::lines);
    let shown_keys = cells.key_list.clone();
    let keys = key_list::KeyList::of(editor, shown_keys.as_deref(), menu_shown);
    let key_words = keys.as_ref().map(key_list::KeyList::words);
    let key_lines = key_words.as_ref().map(key_list::KeyListWords::lines);
    let about = echo::about(editor, status, &cells.prefix_words);
    let words = (
        echo::words_face(editor, status),
        echo::about_on_row(editor, status, &about),
    );
    let toast = toast::Toast::of(editor, status, cells, keys.is_some())
        .map(|toast| toast.with_about(&about));
    let said_last = (toast.as_ref(), &about[..], keys.is_some());
    let fading = (cells.leaving).frame(editor, said_last, &mut cells.motion);
    let fading_lines = toast::leaving::lines(&fading);
    let toast = toast.as_ref().map(|toast| toast.spans(&about));
    let echo = echo::spans(status, words, toast.is_some(), as_text);
    let echo = echo::lines(&echo);
    let mut room = std::mem::take(&mut cells.room);
    let hints = tiled::placeholder::rows(editor, &cells.windows, natives, &mut room.hints);
    let hint_lines = tiled::placeholder::lines(&hints, &mut room.hints);
    let feet = tiled::footer::rows(editor, natives, &mut room.feet);
    let foot_lines = tiled::footer::lines(&feet, &mut room.feet);
    let windows = editor.frame().windows();
    let done = tiled::header_may_say_done(editor, cells.looks);
    let stated = (
        statuses,
        (cells.edge_keys.help(), done, cells.update.as_ref()),
        !cells.looks.marks_as_text,
    );
    let mut spans = tiled::spans_of(editor, windows, stated, &cells.windows, &empty, &mut room);
    cells.start.says = tiled::light_start(&mut spans.0, cells.start.lit);
    tiled::composer::said::mark(editor, natives, &cells.windows, &mut spans.1);
    let said = tiled::composer::said::rows(editor, natives);
    let said_lines = tiled::composer::said::lines(&said);
    let pills = tiled::composer::pill::pills(editor, natives);
    let pill_spans = tiled::composer::pill::spans(&pills);
    let pill_lines = tiled::composer::pill::lines(&pills, &pill_spans);
    let below = &mut cells.below;
    let belows = tiled::composer::below::marks(editor, &pills, below);
    let below_spans = tiled::composer::below::spans(&belows);
    let below_lines = tiled::composer::below::lines(&below_spans);
    let doing = tiled::composer::doing::rows(editor, natives, as_text);
    let doing_spans = tiled::composer::doing::spans(&doing);
    let doing_lines = tiled::composer::doing::lines(&doing_spans);
    let rows = tiled::rows_of(&spans.0, &spans.1, &mut room);
    let mut grid_rows: Vec<GridRow<'_>> = reuse(std::mem::take(&mut cells.grid_rows));
    let mut grids = std::mem::take(&mut cells.grids);
    grids::shown_grids((editor, terminals), &mut grid_rows, &mut grids);
    let drawn = tiled::Drawn {
        terminals: tiled::Grids::new(terminals, &grid_rows, &grids),
        cells: &cells.windows,
        behind: &spans.2,
        labels: &spans.3,
        modelines: &rows.0,
        status_rows: &spans.0,
        gutters: &rows.1,
        statuses,
        placeholders: (&hints, &hint_lines),
        footers: (&feet, &foot_lines),
        said: (&said, &said_lines),
        natives,
        looks: cells.looks,
    };
    // A prompt's float goes over the tiled panes.
    let float = float::Parts::of(editor, &cells.answer).filter(|_| !hidden);
    let float_spans = (float.as_ref()).map(|parts| parts.spans(cells.looks.marks_as_text));
    let lines = float_spans.as_ref().map(|spans| spans.lines());
    let mut list: Vec<Pane<'_>> = reuse(std::mem::take(&mut cells.panes));
    pages::tiled_panes(editor, &drawn, &cells.pages, &mut list);
    let image_spans = images::spans(&cells.images);
    let image_lines = images::lines(&image_spans);
    #[cfg(target_os = "macos")]
    let device_spans = devices::spans(&cells.images);
    #[cfg(target_os = "macos")]
    let device_lines = devices::lines(&device_spans);
    let (mut pictures, mut placed) = (Vec::new(), Vec::new());
    let (thumbs_seen, into) = (&mut cells.thumbs_seen, (&mut pictures, &mut placed));
    let thumbs = (&cells.thumbs, &cells.no_pixels);
    thumbs::row_pictures(editor, &cells.windows, thumbs, into, thumbs_seen);
    thumbs::show(&pictures, &placed, &mut list);
    tiled::composer::lit(editor, natives, &mut cells.motion, &mut list);
    tiled::composer::doing::panes(&doing, &doing_lines, &mut list);
    tiled::composer::pill::panes(&pills, &pill_lines, &mut list);
    tiled::composer::below::panes(&belows, &below_lines, as_text, &mut list);
    over::note(
        editor,
        (&belows, &pills),
        (&toast, &fading, &keys),
        &mut cells.over,
    );
    // After the windows, so that no amount of text can take its place (ADR 0061).
    let from = list.len();
    echo::panes((editor, status), &echo, as_text, &mut list);
    if let (Some(keys), Some(lines)) = (&replace_keys, &replace_lines) {
        keys.pane(lines, &mut list);
    }
    // On a page's ask line it is no float.
    if toast::ask_line(editor).is_none() {
        cells.motion.draw(Group::Search, &mut list[from..]);
    }
    let preview_fills = [
        (Face::SearchCurrent, &cells.preview_matches.current[..]),
        (Face::SearchMatch, &cells.preview_matches.others[..]),
    ];
    let mut copy_labels = reuse(std::mem::take(&mut cells.copy_labels));
    let copy_behind = tiled::copy_float::drawn(&cells.beneath.copy_float, &mut copy_labels);
    let copy_looks = &cells.beneath.copy_float.copy.cells[..];
    let copy_float = (&copy_behind, &copy_labels[..], copy_looks);
    let hover_fills = cells.beneath.hover_fills();
    let edged = (edges.as_ref(), &edge_lines);
    let from = list.len();
    let under = beneath::panes(
        editor,
        (&cells.beneath, &hover_fills),
        (&drawn, copy_float),
        (menu_shown, edged.0),
        &mut list,
    );
    // After the float, which may show one (ADR 0325).
    images::show(&cells.images, &image_lines, &mut list);
    #[cfg(target_os = "macos")]
    devices::show(&cells.images, &device_lines, &mut list);
    cells.motion.draw(Group::Point, &mut list[from..under]);
    cells.motion.draw(Group::Keys, &mut list[under..]);
    let from = list.len();
    if let (Some(parts), Some(lines)) = (&float, &lines) {
        let screens = float::Screens {
            answer: &cells.answer,
            preview: &cells.preview,
            preview_fills: &preview_fills,
        };
        let frame = edges::Edges::frame(edged.0, true);
        on_grid(&mut list, editor.selected_origin(), |list| {
            float::panes(editor, (parts, screens, frame), lines, list);
        });
    }
    if let (Some(edges), Some(lines)) = edged {
        on_grid(&mut list, edges.origin(editor), |list| {
            edges.panes(lines, list);
            float::side_panes(editor, &cells.edge_keys, menu_shown, list);
        });
    }
    // One that reads on a row of the frame's is no float.
    if !editor.prompt_on_echo_row() && !editor.prompt_on_ask_line() {
        cells.motion.draw(Group::Keys, &mut list[from..]);
    }
    let from = list.len();
    // The completion popup at point goes over the tiled panes too (ADR 0138, step 9).
    let popup = tiled::selected_screen(editor, &cells.windows)
        .and_then(|screen| float::popup::PopupSpans::of(editor, screen, cells.edge_keys.popup()));
    let popup_lines = popup.as_ref().map(float::popup::PopupSpans::lines);
    if let (Some(popup), Some(lines)) = (&popup, &popup_lines) {
        on_grid(&mut list, editor.selected_origin(), |list| {
            popup.panes(editor, lines, list);
        });
    }
    cells.motion.draw(Group::Point, &mut list[from..]);
    let from = list.len();
    // A menu never shows with a prompt, which closes it (ADR 0117, Q20).
    let menu_open = open_menu.filter(|_| menu_shown).map(OpenMenu::open);
    let mut menu_room = cells.menu.take_room();
    let menu_spans =
        menu_open.and_then(|open| menu::MenuSpans::of(&cells.menu, open, &mut menu_room));
    let menu_lines = menu_spans.as_ref().map(|spans| spans.lines(&mut menu_room));
    if let Some(lines) = &menu_lines {
        on_grid(&mut list, editor.float_origin(FloatFamily::List), |list| {
            menu::panes(editor, &cells.menu, lines, list);
        });
    }
    cells.motion.draw(Group::Keys, &mut list[from..]);
    let from = list.len();
    key_list::panes(editor, (&keys, &key_words, &key_lines), &mut list);
    cells.motion.draw(Group::KeyList, &mut list[from..]);
    let toast_lines = toast.as_ref().map(toast::ToastSpans::lines);
    toast::leaving::panes(&fading, &fading_lines, as_text, &mut list);
    let from = list.len();
    on_grid(&mut list, toast::origin(editor), |list| {
        toast::panes((toast.as_ref(), toast_lines.as_ref()), as_text, list);
    });
    if let Some(group) = toast.as_ref().and_then(toast::ToastSpans::group) {
        cells.motion.draw(group, &mut list[from..]);
    }
    tiled::composer::give_way(&mut list);
    let pages = (&cells.pages[..], &mut cells.covered, &mut cells.motion);
    let (result, panes) = pages::then_draw(editor, pages, list, draw);
    cells.panes = panes;
    cells.copy_labels = reuse(copy_labels);
    (cells.grid_rows, cells.grids) = (reuse(grid_rows), grids);
    let menu_room = menu::lines_back(menu_room, menu_lines);
    cells
        .menu
        .give_back(menu::spans_back(menu_room, menu_spans));
    tiled::footer::give_back_lines(&mut room.feet, foot_lines);
    tiled::footer::give_back_rows(&mut room.feet, feet);
    tiled::placeholder::give_back_lines(&mut room.hints, hint_lines);
    tiled::placeholder::give_back_rows(&mut room.hints, hints);
    tiled::give_back_rows(&mut room, rows);
    tiled::give_back_spans(&mut room, spans);
    cells.room = room;
    result
}

/// The window and its renderer. The tip crate owns the window; `oso-render`
/// only draws into it and asks for redraws through [`Redraw`].
pub(super) struct View {
    pub(super) window: Window,
    pub(super) render_state: RenderState,
    /// What the renderer's fonts were loaded for.
    pub(super) font: text::Font,
    /// The family they loaded in, and the families named when that was last said of
    /// (ADR 0337).
    pub(super) font_used: text::Used,
    /// When the window was requested, until the first frame is presented.
    started: Option<Instant>,
    /// The cells behind the text, kept from frame to frame.
    cells: Cells,
    /// The theme the renderer draws in, by name (ADR 0089).
    theme: Option<&'static str>,
    /// Whether that theme is a dark one, as the window was told (ADR 0329).
    pub(super) dark: bool,
    /// Whether the system asks for less motion, as last read (ADR 0299).
    still: bool,
}

impl App {
    /// Gives the window's new size to the renderer and the editor.
    pub(super) fn resize(&mut self, width: u32, height: u32) {
        if let Some(view) = &mut self.view {
            let redraw = view.render_state.resize(width, height);
            if redraw == Redraw::Needed {
                view.window.surface_configured();
            }
            view.redraw_if(redraw);
            self.update_frame_size();
        }
    }

    /// Draws a frame of what the editor shows, with what has loaded by now.
    pub(super) fn draw_frame(&mut self) {
        let frame = Instant::now();
        // The drawable first: the frame is built after it, from what the loads and the
        // terminals have by then, and a frame the surface cannot take is not built (ADR 0258).
        let acquired = self.view.as_mut().map(|view| {
            let window = &view.window;
            view.render_state.acquire(&|| window.inner_size())
        });
        self.take_in_for_frame();
        let Some(view) = self.view.as_mut() else {
            return;
        };
        theme::take(view, &self.editor, &self.terminals);
        view.cells.take_pulls(self.watch.pulls_shown());
        view.cells.take_described(self.described.code());
        let picture = self.hosting.natives.viewer_says();
        (view.cells).take_ends_turn(self.hosting.natives.decline_ends_turn(&self.editor));
        (view.cells.edge_keys).update(&self.editor, &self.dispatcher, picture);
        let window_size = || view.window.inner_size();
        statuses_into(&self.editor, &mut self.statuses);
        let presented = view.render_state.presented_frames();
        #[cfg(all(feature = "dev", target_os = "macos"))]
        let unseen = dev::is_unseen(view.window.shows_nothing(), acquired.as_ref());
        let surface = view.render_state.surface_size();
        let fits = (self.editor.frame()).fits(view.render_state.frame_size(), surface);
        let rendering = Instant::now();
        let (render_state, cells) = (&mut view.render_state, &mut view.cells);
        let flash = self.flash.strength(rendering);
        cells.looks = tiled::Looks::of(&self.configuration, flash, self.terminals.focused);
        cells.looks.done_over = self.done_word.is_over(Instant::now());
        cells.take_prefix(&self.dispatcher, &self.editor);
        self.gits.drawn_into(&mut cells.statuses);
        self.dired.drawn_into(&mut cells.listed);
        let moves = self.configuration.motion() && !view.still;
        cells.motion.begin_frame(rendering, moves);
        let result = match acquired {
            Some(Ok(Acquired::Ready(drawable))) => {
                let open_menu = self.dispatcher.menu();
                let (bands, natives) = (self.watch.pane_bands(), &self.hosting.natives);
                let shown = (&self.editor, &self.terminals.map, bands, Some(natives));
                Ok(cells.with_origins(&self.editor, |cells, origins| {
                    with_frame(shown, open_menu.as_ref(), &self.statuses, cells, |panes| {
                        render_state.draw(drawable, (panes, origins), &window_size)
                    })
                }))
            }
            #[cfg(all(feature = "dev", target_os = "macos"))]
            Some(Ok(Acquired::NotNow(_))) if unseen => {
                let (bands, natives) = (self.watch.pane_bands(), &self.hosting.natives);
                let shown = (&self.editor, &self.terminals.map, bands, Some(natives));
                let open_menu = self.dispatcher.menu();
                Ok(dev::build_unseen(
                    shown,
                    open_menu.as_ref(),
                    &self.statuses,
                    cells,
                ))
            }
            Some(Ok(Acquired::NotNow(redraw))) => Ok(redraw),
            Some(Err(e)) => Err(e),
            None => return,
        };
        // Not kept past the frame, so that a listing's rows are never freed here.
        view.cells.listed.clear();
        view.note_present(presented, rendering);
        // Panes stop at their regions, so the editor catches up now.
        let size = view.render_state.frame_size();
        let caught_up = origins::catch_up(&mut self.editor, size, view.render_state.surface_size());
        let frames = view.render_state.presented_frames();
        let (shown, any_shown) = (frames > presented, frames > 0);
        // One built with no window counts as shown (ADR 0381).
        #[cfg(all(feature = "dev", target_os = "macos"))]
        let (shown, any_shown) = (shown || unseen, any_shown || unseen);
        // Every glyph of it, at the size it was laid out for, before and after.
        let whole = fits && matches!(result, Ok(Redraw::NotNeeded)) && shown && !caught_up;
        if caught_up {
            view.window.request_redraw();
        }
        let ended = Ended {
            #[cfg(feature = "dev")]
            presented: frames > presented,
            any_shown,
            whole,
        };
        self.frame_ended(result, (frame, rendering), &ended);
    }
}

#[cfg(test)]
mod tests {
    use super::echo::ECHO;
    use super::*;
    use oso_core::buffer::{Buffer, Mode, Replacement};
    use oso_core::editor::{AgentChannel, DebugRows};
    use oso_core::frame::{self, FrameSize};
    use oso_core::minibuffer::Kind;
    use oso_render::{DebugMark, FloatFill, Layer, PaneContent, PaneId, Span};

    /// The rows of a pane of spans, some of whose marks may be drawn as images (ADR 0231).
    fn lines_of<'a>(content: &PaneContent<'a>) -> Option<&'a [&'a [Span<'a>]]> {
        match content {
            PaneContent::Lines(lines) => Some(lines),
            PaneContent::MarkedLines(marked) => Some(marked.lines),
            _ => None,
        }
    }

    fn statuses(editor: &Editor) -> Vec<(WindowId, Status)> {
        let mut statuses = Vec::new();
        statuses_into(editor, &mut statuses);
        statuses
    }

    /// The tiled window's gutter pane.
    fn gutter_id(editor: &Editor) -> PaneId {
        tiled::pane_id(editor.tiled().0.id(), tiled::Part::Gutter)
    }

    /// A pane's region, its background, and its one row as spans of text and face.
    type Shown = (frame::CellRect, Option<Face>, Vec<(String, Face)>);

    /// What each pane but the gutter shows of an editor on bidi text, with a message in the
    /// echo area.
    fn panes_of(rows: usize) -> Vec<Shown> {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "\u{202e}"));
        editor.set_frame_size(FrameSize { rows, columns: 80 });
        editor.message("Saved");
        with_panes(
            &editor,
            &statuses(&editor),
            &mut Cells::default(),
            |panes| {
                panes
                    .iter()
                    .filter(|pane| pane.id != gutter_id(&editor))
                    .map(|pane| {
                        let spans = lines_of(&pane.content).map_or_else(Vec::new, |lines| {
                            lines[0]
                                .iter()
                                .map(|span| (span.text.to_owned(), span.face))
                                .collect()
                        });
                        (pane.region, pane.background, spans)
                    })
                    .collect()
            },
        )
    }

    /// An editor on a session's buffer with a composer docked under it that holds `text`, and
    /// the composer's window.
    fn composer(text: &str) -> (Editor, WindowId) {
        use oso_core::window::DockSlot;
        let mut editor = Editor::with_buffer(Buffer::from_text("*claude: s*", "one\n"));
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 80,
        });
        let host = editor.window().buffer();
        let mut input = Buffer::from_text("*compose: s*", text);
        input.set_mode(Mode::Composer);
        let input = editor.add_buffer(input);
        editor.set_dock(host, DockSlot::Composer, Some(input));
        let docked = editor.dock_window(host, DockSlot::Composer).unwrap();
        (editor, docked)
    }

    /// A docked composer (ADR 0170) is drawn as a window inside its host's rect: its text over
    /// its float's panel, with no background of its own (ADR 0308), its mark in its gutter, and no
    /// modeline of its own.
    #[test]
    fn a_docked_composer_is_drawn_inside_its_host_with_no_modeline() {
        let (editor, docked) = composer("hi");
        let regions = *editor.regions(docked).unwrap();
        with_panes(
            &editor,
            &statuses(&editor),
            &mut Cells::default(),
            |panes| {
                let text = panes
                    .iter()
                    .find(|pane| pane.id == tiled::pane_id(docked, tiled::Part::Text))
                    .unwrap();
                assert_eq!(text.region, regions.text);
                assert_eq!(text.background, None);
                let gutter = panes
                    .iter()
                    .find(|pane| pane.id == tiled::pane_id(docked, tiled::Part::Gutter))
                    .unwrap();
                let PaneContent::Lines(lines) = &gutter.content else {
                    panic!("a gutter of lines");
                };
                assert_eq!(lines[0][0].text, "› ");
                let modeline = tiled::pane_id(docked, tiled::Part::Modeline);
                assert!(panes.iter().all(|pane| pane.id != modeline));
                let ids: Vec<_> = panes.iter().map(|pane| pane.id).collect();
                let unique = ids
                    .iter()
                    .enumerate()
                    .all(|(at, id)| !ids[..at].contains(id));
                assert!(unique, "each pane its own id");
            },
        );
    }

    /// The floating terminal is the same framed panel, with its terminal's grid inside the
    /// padding, and no text of its buffer (ADR 0202).
    #[test]
    fn the_floating_terminal_is_a_framed_panel_with_its_grid() {
        use oso_core::frame::{Bound, FloatPlace, Percent};
        let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", "fn main() {}\n"));
        editor.set_frame_size(FrameSize {
            rows: 42,
            columns: 200,
        });
        let id = editor.add_terminal_buffer("*float-terminal*");
        let share = Percent::new(62);
        let place = FloatPlace::Bottom {
            columns: Bound {
                max: usize::MAX,
                share,
                least: 100,
            },
            rows: Bound {
                max: usize::MAX,
                share,
                least: 0,
            },
        };
        editor.open_terminal_float(id, place).unwrap();
        let regions = editor.buffer_float_layout().unwrap();
        let title = CellRect {
            row: regions.outer.row,
            column: regions.outer.column + 2,
            rows: 1,
            columns: "*float-terminal*".len(),
        };
        let panes = with_panes(
            &editor,
            &statuses(&editor),
            &mut Cells::default(),
            |panes| {
                panes
                    .iter()
                    .filter(|pane| matches!(pane.layer, Layer::FLOAT | Layer::FLOAT_CONTENT))
                    .map(|pane| {
                        let framed = (pane.panel.as_ref()).is_some_and(|panel| {
                            panel.fill == FloatFill::Content && panel.cells == regions.outer
                        });
                        let grid = match &pane.content {
                            PaneContent::Grid(view) => Some(view.id),
                            _ => None,
                        };
                        (pane.layer, pane.region, framed, grid)
                    })
                    .collect::<Vec<_>>()
            },
        );
        assert_eq!(
            panes,
            [
                (Layer::FLOAT, editor.frame().tiled(), true, None),
                (Layer::FLOAT_CONTENT, regions.inner, false, Some(id.get())),
                // Its name on its top edge (ADR 0315).
                (Layer::FLOAT_CONTENT, title, false, None),
            ]
        );
    }

    /// A float that shows a buffer is a framed panel over the tiled panes, its rows inside the
    /// padding with the filled cursor, the tiled window's hollow beneath it, and nothing of it
    /// shows while a prompt is open (ADR 0193).
    #[test]
    fn a_buffer_float_is_a_framed_panel_with_its_rows_and_a_prompt_hides_it() {
        use oso_core::frame::{Bound, FloatPlace, Percent};
        use oso_render::CursorStyle;
        let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", "fn main() {}\n"));
        editor.set_frame_size(FrameSize {
            rows: 42,
            columns: 200,
        });
        let tiled = editor.window().id();
        let id = editor.add_internal_buffer("*results*", Mode::Fundamental);
        editor.set_internal_text(id, "passed\nfailed\n");
        let place = FloatPlace::Centred {
            columns: Bound {
                max: 100,
                share: Percent::new(75),
                least: 0,
            },
            rows: Bound {
                max: 30,
                share: Percent::new(60),
                least: 0,
            },
        };
        editor.open_buffer_float(id, place).unwrap();
        let regions = editor.buffer_float_layout().unwrap();
        let float_panes = |editor: &Editor| {
            with_panes(editor, &statuses(editor), &mut Cells::default(), |panes| {
                panes
                    .iter()
                    .filter_map(|pane| {
                        let framed = pane.panel.as_ref().is_some_and(|panel| {
                            panel.fill == FloatFill::Content && panel.cells == regions.outer
                        });
                        let style = match &pane.content {
                            PaneContent::Text(view) if view.buffer == id => {
                                Some((view.cursor_style, view.screen.rows().len()))
                            }
                            _ => None,
                        };
                        (framed || style.is_some()).then_some((pane.layer, pane.region, style))
                    })
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(
            float_panes(&editor),
            [
                (Layer::FLOAT, editor.frame().tiled(), None),
                (
                    Layer::FLOAT_CONTENT,
                    regions.inner,
                    Some((CursorStyle::Box, 3))
                ),
            ]
        );
        assert_eq!(cursor_style(&editor, tiled), CursorStyle::Hollow);
        editor
            .open_prompt("Ask: ", Kind::Text { history: None })
            .unwrap();
        assert!(float_panes(&editor).is_empty());
    }

    /// The cursor's style in the text pane of `window`, as drawn.
    fn cursor_style(editor: &Editor, window: WindowId) -> oso_render::CursorStyle {
        with_panes(editor, &statuses(editor), &mut Cells::default(), |panes| {
            panes
                .iter()
                .find(|pane| pane.id == tiled::pane_id(window, tiled::Part::Text))
                .map(|pane| match &pane.content {
                    PaneContent::Text(view) => view.cursor_style,
                    _ => panic!("a text pane"),
                })
                .unwrap()
        })
    }

    /// The cursor is filled in the window keys go to, docked or not, though a docked window's
    /// host has the active modeline (ADR 0170).
    #[test]
    fn a_selected_dock_has_the_filled_cursor_and_its_host_the_hollow_one() {
        use oso_render::CursorStyle;
        let (mut editor, docked) = composer("");
        let host = editor.window().id();
        assert_eq!(cursor_style(&editor, host), CursorStyle::Box);
        assert_eq!(cursor_style(&editor, docked), CursorStyle::Hollow);
        editor.select_window(docked);
        assert_eq!(cursor_style(&editor, host), CursorStyle::Hollow);
        assert_eq!(cursor_style(&editor, docked), CursorStyle::Box);
        let status = statuses(&editor);
        let active = status.iter().find(|(id, _)| *id == host).unwrap();
        assert!(active.1.selected, "the host's modeline speaks for the dock");
        // Beneath a prompt neither is selected.
        editor.ask("Exit?", "keyboard-quit").unwrap();
        assert_eq!(cursor_style(&editor, host), CursorStyle::Hollow);
        assert_eq!(cursor_style(&editor, docked), CursorStyle::Hollow);
    }

    /// The placeholder's pane of a frame of `editor`: where it is, over which background, and
    /// its text and face.
    fn placeholder(editor: &Editor, window: WindowId) -> Option<Shown> {
        placeholder_with(editor, window, None)
    }

    /// As [`placeholder`], with `suggested` the suggestion of the window's composer.
    fn placeholder_with(
        editor: &Editor,
        window: WindowId,
        suggested: Option<&str>,
    ) -> Option<Shown> {
        let (terminals, bands) = (Terminals::default(), SpaceBands::default());
        let its = editor.window_by_id(window)?.buffer();
        let takes = "   (C-c C-s takes it)";
        let natives = NativeSessions::saying(takes, suggested.map(|text| (its, text)));
        let shown = (editor, &terminals, &bands, Some(&natives));
        let statuses = statuses(editor);
        with_frame(shown, None, &statuses, &mut Cells::default(), |panes| {
            let id = tiled::pane_id(window, tiled::Part::Placeholder);
            let pane = panes.iter().find(|pane| pane.id == id)?;
            assert!(pane.layer > Layer::TILED && pane.layer < Layer::FLOAT);
            let PaneContent::Lines(lines) = &pane.content else {
                panic!("a placeholder of lines");
            };
            let spans = lines[0].iter();
            let spans = spans.map(|span| (span.text.to_owned(), span.face));
            Some((pane.region, pane.background, spans.collect()))
        })
    }

    /// An empty composer says what it is for after its cursor, selected or not, over the band,
    /// and nothing of it is in the buffer (ADR 0170).
    #[test]
    fn an_empty_composer_shows_its_placeholder_until_anything_is_typed() {
        let type_in = |editor: &mut Editor, range, text| {
            let id = editor.window().buffer();
            let edit = Replacement { range, text };
            let _ = editor.apply_edits(id, &[edit]);
        };
        let (mut editor, docked) = composer("");
        let hint = "Write to Claude";
        let text = editor.regions(docked).unwrap().text;
        let region = CellRect {
            column: text.column + 1,
            columns: text.columns - 1,
            ..text
        };
        let wanted = (region, None, vec![(hint.to_owned(), Face::Prompt)]);
        let shown = placeholder(&editor, docked);
        assert_eq!(shown, Some(wanted.clone()), "not selected");
        let host = editor.window().id();
        assert_eq!(placeholder(&editor, host), None, "the transcript");

        editor.select_window(docked);
        assert_eq!(placeholder(&editor, docked), Some(wanted.clone()));
        assert!(editor.current().1.text().is_empty());
        // An input method's text, and the person's.
        editor.set_preedit(Some(oso_core::display_map::Preedit::new("か".into(), None)));
        assert_eq!(placeholder(&editor, docked), None, "composing");
        editor.set_preedit(None);
        assert_eq!(placeholder(&editor, docked), Some(wanted.clone()));
        type_in(&mut editor, 0..0, "x");
        assert_eq!(placeholder(&editor, docked), None, "typed");
        type_in(&mut editor, 0..1, "");
        assert_eq!(placeholder(&editor, docked), Some(wanted));
    }

    /// A narrow window's pane cuts the placeholder, which names no key (ADR 0308, as amended).
    #[test]
    fn a_narrow_windows_placeholder_is_cut_by_its_pane() {
        let (mut editor, docked) = composer("");
        let mut at = |columns: usize| {
            // The mark's two cells and the cursor's come before it, and the float's two on each
            // side: a cell in from the window, and a cell in from its edge (ADR 0308).
            let columns = columns + 7;
            editor.set_frame_size(FrameSize { rows: 24, columns });
            let (region, _, spans) = placeholder(&editor, docked).unwrap();
            assert_eq!(region.columns, columns - 7);
            spans[0].0.clone()
        };
        assert_eq!([80, 15, 4].map(&mut at), ["Write to Claude"; 3]);
    }

    /// A session's suggestion shows over the hint in an empty composer, with the key that takes
    /// it whole, and goes as the hint does (ADR 0165, part 3f).
    #[test]
    fn a_suggestion_shows_in_the_placeholder_until_anything_is_typed() {
        let (mut editor, docked) = composer("");
        let says = |editor: &Editor| {
            let shown = placeholder_with(editor, docked, Some("run the tests"));
            shown.map(|(_, _, spans)| spans.iter().map(|span| &span.0[..]).collect::<String>())
        };
        let wanted = Some("run the tests   (C-c C-s takes it)".to_owned());
        assert_eq!(says(&editor), wanted, "not selected");
        editor.select_window(docked);
        assert_eq!(says(&editor), wanted);
        assert!(editor.current().1.text().is_empty());
        editor.set_preedit(Some(oso_core::display_map::Preedit::new("か".into(), None)));
        assert_eq!(says(&editor), None, "composing");
        editor.set_preedit(None);
        let id = editor.window().buffer();
        let typed = |range, text| [Replacement { range, text }];
        editor.apply_edits(id, &typed(0..0, "x")).unwrap();
        assert_eq!(says(&editor), None, "typed");
        editor.apply_edits(id, &typed(0..1, "")).unwrap();
        assert_eq!(says(&editor), wanted, "back");
        let host = editor.window().docked().unwrap().0;
        let mut secret = Buffer::visiting(std::path::PathBuf::from("/tmp/.env"));
        secret.set_mode(Mode::Composer);
        let secret = editor.add_buffer(secret);
        editor.set_dock(host, oso_core::window::DockSlot::Composer, Some(secret));
        assert_eq!(says(&editor), None, "secret");
    }

    /// A suggestion is cut for the key after it, which is whole; with no room for both, oso's
    /// hint shows, so that Claude's text never shows without oso's words.
    #[test]
    fn a_narrow_window_cuts_the_suggestion_never_its_key() {
        let (mut editor, docked) = composer("");
        let mut at = |columns: usize, text: &str| {
            let columns = columns + 7;
            editor.set_frame_size(FrameSize { rows: 24, columns });
            let shown = placeholder_with(&editor, docked, Some(text)).unwrap();
            let spans = shown.2.iter().map(|span| &span.0[..]);
            spans.collect::<String>()
        };
        // The key and its brackets take 21 cells.
        let text = "Write to Claude";
        assert_eq!(at(36, text), "Write to Claude   (C-c C-s takes it)");
        assert_eq!(at(35, text), "Write to Clau…   (C-c C-s takes it)");
        assert_eq!(at(29, text), "Write t…   (C-c C-s takes it)");
        assert_eq!(at(28, "run the tests"), text, "fewer than eight cells");
        assert_eq!(at(23, "go"), "go   (C-c C-s takes it)", "short and whole");
        assert_eq!(at(22, "go"), text);
        // Whole characters, two cells each.
        assert_eq!(at(29, "テストを実行"), "テスト…   (C-c C-s takes it)");
    }

    /// Nothing is said over an empty composer that turned secret, as it sends nothing, nor over a
    /// buffer docked in its place that is no composer.
    #[test]
    fn no_placeholder_in_a_secret_composer_or_another_buffer() {
        let (mut editor, docked) = composer("");
        assert!(placeholder(&editor, docked).is_some());
        let host = editor.window().buffer();
        let plain = editor.add_buffer(Buffer::from_text("plain", ""));
        editor.set_dock(host, oso_core::window::DockSlot::Composer, Some(plain));
        assert_eq!(placeholder(&editor, docked), None, "no composer");
        // As `suggesting`'s test makes one.
        let mut secret = Buffer::visiting(std::path::PathBuf::from("/tmp/.env"));
        secret.set_mode(Mode::Composer);
        assert!(secret.is_secret() && secret.text().is_empty());
        let secret = editor.add_buffer(secret);
        editor.set_dock(host, oso_core::window::DockSlot::Composer, Some(secret));
        assert_eq!(placeholder(&editor, docked), None, "secret");
    }

    #[test]
    fn panes_are_the_frames_regions_with_their_own_ids() {
        let mut editor = Editor::default();
        let size = FrameSize {
            rows: 24,
            columns: 80,
        };
        editor.set_frame_size(size);
        let layout = editor.frame().clone();
        with_panes(
            &editor,
            &statuses(&editor),
            &mut Cells::default(),
            |panes| {
                let regions: Vec<_> = panes.iter().map(|pane| pane.region).collect();
                let window = editor.tiled_regions();
                assert_eq!(layout.windows(), [(editor.window().id(), window)]);
                assert_eq!(
                    regions,
                    [window.text, window.gutter, window.header, layout.echo]
                );
                let ids: Vec<_> = panes.iter().map(|pane| pane.id).collect();
                // The first window's text, gutter and modeline, then the echo area.
                assert_eq!(ids, [PaneId(16), PaneId(17), PaneId(18), ECHO]);
                assert!(panes.iter().all(|pane| pane.layer == Layer::TILED));
            },
        );
    }

    #[test]
    fn a_prompt_s_default_has_a_pane_of_its_own_beside_the_answer() {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 80,
        });
        let prompt = (editor.open_prompt("Say: ", Kind::Text { history: None })).unwrap();
        editor.offer_prompt_default(prompt, "hello");
        with_panes(
            &editor,
            &statuses(&editor),
            &mut Cells::default(),
            |panes| {
                let shows = |text: &str| {
                    panes.iter().any(|pane| match &pane.content {
                        PaneContent::Lines(rows) => rows
                            .iter()
                            .any(|row| row.iter().any(|span| span.text == text)),
                        _ => false,
                    })
                };
                assert!(shows("hello") && shows(" ↵"));
                // As the renderer asks: no two panes share an id, nor overlap in one layer.
                let overlap = |a: CellRect, b: CellRect| {
                    a.row < b.row + b.rows
                        && b.row < a.row + a.rows
                        && a.column < b.column + b.columns
                        && b.column < a.column + a.columns
                };
                for (i, a) in panes.iter().enumerate() {
                    for b in &panes[..i] {
                        assert_ne!(a.id, b.id);
                        assert!(a.layer != b.layer || !overlap(a.region, b.region));
                    }
                }
            },
        );
    }

    #[test]
    fn with_headers_the_status_pane_is_the_window_s_first_row() {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 80,
        });
        editor.set_window_line(oso_core::frame::WindowLine::Header);
        with_panes(
            &editor,
            &statuses(&editor),
            &mut Cells::default(),
            |panes| {
                let at = |id| {
                    panes
                        .iter()
                        .find(|pane| pane.id == PaneId(id))
                        .unwrap()
                        .region
                };
                // The text, then the status row, which is the modeline's pane at the top.
                assert_eq!((at(16).row, at(16).rows), (1, 22));
                assert_eq!((at(18).row, at(18).rows, at(18).columns), (0, 1, 80));
            },
        );
    }

    /// Each pane's id, region, background, and for a text the cursor's style, for a split
    /// frame.
    fn split_panes(editor: &Editor) -> Vec<(PaneId, frame::CellRect, Option<Face>, String)> {
        with_panes(editor, &statuses(editor), &mut Cells::default(), |panes| {
            panes
                .iter()
                .map(|pane| {
                    let what = match &pane.content {
                        PaneContent::Text(view) => format!("{:?}", view.cursor_style),
                        PaneContent::Lines(_) | PaneContent::MarkedLines(_) => {
                            lines_of(&pane.content)
                                .unwrap_or_default()
                                .first()
                                .map(|row| {
                                    row.iter()
                                        .map(|span| format!("{}{:?}", span.text, span.face))
                                        .collect()
                                })
                                .unwrap_or_default()
                        }
                        PaneContent::Divider => "divider".to_owned(),
                        PaneContent::Edge(face) => format!("edge {face:?}"),
                        PaneContent::Pill(face) => format!("pill {face:?}"),
                        PaneContent::Rule { .. } => "rule".to_owned(),
                        PaneContent::Masked(_) => String::new(),
                        PaneContent::Grid(_) => "grid".to_owned(),
                        PaneContent::Image(_) => "image".to_owned(),
                        PaneContent::Device(_) => "device".to_owned(),
                        PaneContent::Icons(icons) => format!("icons {}", icons.len()),
                        PaneContent::Signs(signs) => format!("signs {signs:?}"),
                        PaneContent::Dots { bars, dots } => format!("signs {bars:?} dots {dots:?}"),
                    };
                    (pane.id, pane.region, pane.background, what)
                })
                .collect()
        })
    }

    #[test]
    fn a_split_frame_draws_each_window_with_its_own_ids_and_the_selected_one_active() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "text\n"));
        editor.set_frame_size(FrameSize {
            rows: 10,
            columns: 41,
        });
        editor.set_agent_channel(AgentChannel::On);
        let first = editor.window().id();
        let second = editor
            .split_window(oso_core::frame::Way::Across, false)
            .unwrap();
        let panes = split_panes(&editor);
        let [left, right] = [first, second].map(|id| *editor.regions(id).unwrap());
        let ids: Vec<_> = panes.iter().map(|pane| pane.0.0).collect();
        // The texts, the selected one's last, then the gutters, the modelines, the divider and
        // the echo area. Each window has thirty-two ids, the others for what is drawn in some alone.
        assert_eq!(ids, [48, 16, 17, 49, 18, 50, 19, ECHO.0]);
        assert_eq!(panes[0].1, right.text);
        assert_eq!(panes[0].3, "Hollow", "the other");
        assert_eq!(panes[1].1, left.text);
        assert_eq!(panes[1].3, "Box", "the selected window");
        assert_eq!(panes[4].2, Some(Face::Modeline));
        assert!(
            panes[4]
                .3
                .starts_with("SessionAlertSessionAlertAgent  Prompt"),
            "{}",
            panes[4].3
        );
        assert_eq!(panes[5].2, Some(Face::ModelineInactive));
        assert!(!panes[5].3.contains("Agent"), "{}", panes[5].3);
        assert!(
            panes[5].3.contains("a.txt  ModelineInactive"),
            "{}",
            panes[5].3
        );
        assert_eq!(
            (panes[6].1, panes[6].3.as_str()),
            (left.divider.unwrap(), "divider")
        );
        assert!(right.divider.is_none());

        // Deleted, the first gives its cells to the second, which keeps its ids.
        editor.delete_window().unwrap();
        let ids: Vec<_> = split_panes(&editor).iter().map(|pane| pane.0.0).collect();
        assert_eq!(ids, [48, 49, 50, ECHO.0]);
    }

    /// With cards, side by side windows are parted by their edges, and no divider (ADR 0298).
    #[test]
    fn with_cards_each_window_has_an_edge_and_none_a_divider() {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 10,
            columns: 41,
        });
        editor
            .split_window(oso_core::frame::Way::Across, false)
            .unwrap();
        let mut cells = Cells::default();
        cells.looks.pane_cards = true;
        cells.looks.focused = true;
        let drawn = with_panes(&editor, &statuses(&editor), &mut cells, |panes| {
            (panes.iter())
                .filter_map(|pane| match pane.content {
                    PaneContent::Divider => Some((pane.layer, None)),
                    PaneContent::Edge(face) => Some((pane.layer, Some(face))),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        let edges = [Some(Face::PaneEdgeFocused), Some(Face::PaneEdge)];
        assert_eq!(drawn, edges.map(|face| (Layer::EDGE, face)));
    }

    #[test]
    fn beneath_a_prompt_no_window_is_drawn_as_selected() {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 10,
            columns: 40,
        });
        editor
            .split_window(oso_core::frame::Way::Down, false)
            .unwrap();
        editor.ask("Exit?", "keyboard-quit").unwrap();
        let panes = split_panes(&editor);
        let tiled: Vec<_> = panes.iter().filter(|pane| pane.0.0 >= 16).collect();
        // The window the prompt came from, the first, has its text last.
        assert_eq!((tiled[0].0.0, tiled[1].0.0), (48, 16));
        assert_eq!(tiled[0].3, "Hollow");
        assert_eq!(tiled[1].3, "Hollow");
        assert_eq!(tiled[4].2, Some(Face::ModelineInactive));
        assert_eq!(tiled[5].2, Some(Face::ModelineInactive));
    }

    #[test]
    fn the_gutters_room_is_kept_from_frame_to_frame() {
        let room: Vec<&'static str> = Vec::with_capacity(64);
        let pointer = room.as_ptr().cast::<u8>();
        let kept: Vec<&str> = reuse(room);
        assert_eq!(kept.capacity(), 64);
        assert_eq!(kept.as_ptr().cast::<u8>(), pointer, "the same buffer");
    }

    #[test]
    fn the_gutter_shows_the_numbers_in_view_the_current_brighter() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a\nb\n"));
        editor.set_frame_size(FrameSize {
            rows: 6,
            columns: 20,
        });
        editor.set_visual_aids(oso_core::editor::VisualAids {
            line_numbers: true,
            ..oso_core::editor::VisualAids::default()
        });
        with_panes(
            &editor,
            &statuses(&editor),
            &mut Cells::default(),
            |panes| {
                let gutter = panes
                    .iter()
                    .find(|pane| pane.id == gutter_id(&editor))
                    .unwrap();
                assert_eq!(gutter.region.columns, 4);
                let PaneContent::Lines(lines) = &gutter.content else {
                    panic!("the gutter has lines");
                };
                let shown: Vec<_> = lines.iter().map(|row| (row[0].text, row[0].face)).collect();
                assert_eq!(
                    shown,
                    [
                        ("  1 ", Face::LineNumberCurrent),
                        ("  2 ", Face::LineNumber),
                        ("  3 ", Face::LineNumber),
                    ]
                );
            },
        );
    }

    #[test]
    fn the_modeline_has_its_background_and_its_warnings_first() {
        let panes = panes_of(24);
        assert_eq!(panes[1].1, Some(Face::Modeline));
        assert_eq!(panes[2].1, None, "the echo area has none (ADR 0057)");
        let modeline = &panes[1].2;
        // What waits for the person comes first, its mark and its words: nothing here (ADR 0121).
        assert_eq!(modeline[0], (String::new(), Face::SessionAlert));
        assert_eq!(modeline[1], (String::new(), Face::SessionAlert));
        // Then `Agent` while the agent channel is on (ADR 0085), and dictation's mark (ADR 0175).
        assert_eq!(modeline[2], (String::new(), Face::Prompt));
        assert_eq!(modeline[3], (String::new(), Face::Prompt));
        // Then the mark of the sessions that are done (ADR 0121).
        assert_eq!(modeline[4], (String::new(), Face::SessionDone));
        assert_eq!(modeline[5], ("[bidi controls] ".to_owned(), Face::Warning));
        assert_eq!(modeline[6], ("-- a.txt  ".to_owned(), Face::Modeline));
        assert_eq!(modeline[7].1, Face::Modeline);
        let echo = &panes[2].2;
        assert_eq!(echo[0], (String::new(), Face::Warning), "not said twice");
        // No error's mark: it is no error (ADR 0301).
        assert_eq!(echo[1], (String::new(), Face::Text));
        assert_eq!(echo[2], ("Saved".to_owned(), Face::Text));
    }

    /// The spans of the selected window's modeline in `editor`, with their faces.
    fn modeline_of(editor: &Editor) -> Vec<(String, Face)> {
        with_panes(editor, &statuses(editor), &mut Cells::default(), |panes| {
            let modeline = panes
                .iter()
                .find(|pane| pane.background == Some(Face::Modeline));
            match modeline.and_then(|pane| lines_of(&pane.content)) {
                Some(lines) => lines[0]
                    .iter()
                    .map(|span| (span.text.to_owned(), span.face))
                    .collect::<Vec<_>>(),
                _ => Vec::new(),
            }
        })
    }

    #[test]
    fn a_dictation_that_records_is_red_and_one_that_waits_is_dim() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", ""));
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 80,
        });
        editor.set_dictation_mark(oso_core::editor::DictationMark::Recording);
        assert_eq!(
            modeline_of(&editor)[3],
            ("● REC  ".to_owned(), Face::Dictation)
        );
        editor.set_dictation_mark(oso_core::editor::DictationMark::Waiting);
        assert_eq!(modeline_of(&editor)[3], ("…  ".to_owned(), Face::Prompt));
    }

    #[test]
    fn the_sessions_marks_draw_in_their_states_faces() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", ""));
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 80,
        });
        editor.set_wait_sign(oso_core::editor::WaitSign::new("fix", "plan", 2));
        editor.set_session_marks(oso_core::editor::SessionMarks {
            told: 0,
            done: 3,
            dark: false,
        });
        let modeline = with_panes(
            &editor,
            &statuses(&editor),
            &mut Cells::default(),
            |panes| {
                let modeline = panes
                    .iter()
                    .find(|pane| pane.background == Some(Face::Modeline));
                match modeline.and_then(|pane| lines_of(&pane.content)) {
                    Some(lines) => lines[0]
                        .iter()
                        .map(|span| (span.text.to_owned(), span.face))
                        .collect::<Vec<_>>(),
                    _ => Vec::new(),
                }
            },
        );
        // As `*Spaces*` draws their marks (ADR 0131).
        assert_eq!(modeline[0], ("⚠ ".to_owned(), Face::SessionAlert));
        let said = "fix plan · +1 · C-c C-j  ".to_owned();
        assert_eq!(modeline[1], (said, Face::SessionAlert));
        assert_eq!(modeline[4], ("● 3  ".to_owned(), Face::SessionDone));
    }

    /// The marks drawn as images in the pane `which` finds, each its row and span, with
    /// `[ui] marks = "text"` if `as_text` (ADR 0231); `None` for a pane of no marks.
    fn image_marks(
        editor: &Editor,
        as_text: bool,
        which: impl Fn(&Pane<'_>) -> bool,
    ) -> Option<Vec<(usize, usize)>> {
        let mut cells = Cells::default();
        cells.looks.marks_as_text = as_text;
        with_panes(editor, &statuses(editor), &mut cells, |panes| {
            let pane = panes.iter().find(|pane| which(pane))?;
            let PaneContent::MarkedLines(marked) = &pane.content else {
                return None;
            };
            Some(marked.marks.to_vec())
        })
    }

    /// The sessions' marks in a modeline draw as `*Spaces*` draws them, as images, but with
    /// `[ui] marks = "text"` (ADR 0231).
    #[test]
    fn the_sessions_marks_in_a_modeline_draw_as_images() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", ""));
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 80,
        });
        editor.set_wait_sign(oso_core::editor::WaitSign::new("fix", "plan", 2));
        editor.set_session_marks(oso_core::editor::SessionMarks {
            told: 0,
            done: 3,
            dark: false,
        });
        let modeline = |pane: &Pane<'_>| pane.background == Some(Face::Modeline);
        let marks = image_marks(&editor, false, modeline).unwrap();
        assert_eq!(marks, [(0, 0), (0, 4)]);
        let spans = modeline_of(&editor);
        let named: Vec<_> = marks.iter().map(|&(_, at)| spans[at].0.as_str()).collect();
        assert_eq!(named, ["⚠ ", "● 3  "]);
        assert_eq!(image_marks(&editor, true, modeline).unwrap(), []);
    }

    /// A session switch's rows draw their states' marks as images, but a mark that is no
    /// state's, and with `[ui] marks = "text"` none (ADR 0231).
    #[test]
    fn a_switchs_state_marks_draw_as_images() {
        use oso_core::complete::Candidate;
        use oso_core::editor::CompletionStyle;
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", ""));
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 80,
        });
        let style = CompletionStyle {
            given_order: true,
            ..CompletionStyle::default()
        };
        let rows = [
            Candidate::new("fix", "", "working").with_mark('▶'),
            Candidate::new("other", "", "").with_mark('x'),
            Candidate::new("plain", "", ""),
            Candidate::new("ask ⚠", "", "needs input").with_mark('⚠'),
        ];
        let label = "Session in space:";
        editor
            .open_completion_as(label, "session", rows.into(), style)
            .unwrap();
        let candidates = |pane: &Pane<'_>| pane.id == PaneId(9);
        let marks = image_marks(&editor, false, candidates).unwrap();
        assert_eq!(marks, [(0, 0), (3, 0)]);
        assert_eq!(image_marks(&editor, true, candidates).unwrap(), []);
    }

    #[test]
    fn the_agent_channel_shows_dim_and_bright_while_an_agent_is_connected() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", ""));
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 80,
        });
        let agent = |editor: &Editor| modeline_of(editor)[2].clone();
        editor.set_agent_channel(AgentChannel::On);
        assert_eq!(agent(&editor), ("Agent  ".to_owned(), Face::Prompt));
        editor.set_agent_channel(AgentChannel::Connected);
        assert_eq!(agent(&editor), ("Agent  ".to_owned(), Face::Warning));
    }

    #[test]
    fn a_frame_with_no_modeline_has_its_warnings_first_on_the_echo_row() {
        let panes = panes_of(2);
        assert_eq!(panes[1].0.rows, 0);
        let echo = &panes[2].2;
        assert_eq!(echo[0], ("[bidi controls] ".to_owned(), Face::Warning));
        assert_eq!(echo[2], ("Saved".to_owned(), Face::Text));
    }

    #[test]
    fn a_frame_of_one_row_has_only_the_text() {
        let panes = panes_of(1);
        assert_eq!(panes[0].0.rows, 1);
        assert_eq!((panes[1].0.rows, panes[2].0.rows), (0, 0));
    }

    #[test]
    fn a_float_too_short_for_its_label_keeps_the_keys_and_nothing_overlaps() {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 4,
            columns: 40,
        });
        let long = "a question long enough to take three rows of a narrow float";
        editor.ask(long, "keyboard-quit").unwrap();
        with_panes(
            &editor,
            &statuses(&editor),
            &mut Cells::default(),
            |panes| {
                let inside: Vec<_> = panes
                    .iter()
                    .filter(|pane| pane.layer == Layer::FLOAT_CONTENT)
                    .collect();
                for (i, a) in inside.iter().enumerate() {
                    for b in &inside[..i] {
                        let rows = |p: &Pane<'_>| p.region.row..p.region.row + p.region.rows;
                        let columns =
                            |p: &Pane<'_>| p.region.column..p.region.column + p.region.columns;
                        let meet = |x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
                            x.start < y.end && y.start < x.end
                        };
                        assert!(
                            !(meet(rows(a), rows(b)) && meet(columns(a), columns(b))),
                            "{:?} and {:?} overlap",
                            a.region,
                            b.region
                        );
                    }
                }
                let shown: String = inside
                    .iter()
                    .filter_map(|pane| lines_of(&pane.content)?.first().copied())
                    .flat_map(|row| row.iter().map(|span| span.text))
                    .collect();
                assert!(shown.contains(" y ") && shown.contains(" n "), "{shown}");
            },
        );
    }

    #[test]
    fn a_float_in_a_frame_of_few_rows_or_none_draws_what_fits() {
        for rows in 0..4 {
            for number in [false, true] {
                let mut editor = Editor::default();
                editor.set_frame_size(FrameSize { rows, columns: 60 });
                if number {
                    let kind = Kind::Number { history: None };
                    editor.open_prompt("Go to line: ", kind).unwrap();
                } else {
                    editor.ask("Exit?", "keyboard-quit").unwrap();
                }
                with_panes(
                    &editor,
                    &statuses(&editor),
                    &mut Cells::default(),
                    |panes| {
                        let text = editor.tiled_regions().text;
                        for pane in panes
                            .iter()
                            .filter(|pane| pane.layer == Layer::FLOAT_CONTENT)
                        {
                            let region = pane.region;
                            assert!(region.row + region.rows <= text.row + text.rows, "{rows}");
                            // Below the windows' ids, which start at 16.
                            assert!(pane.id.0 < 16, "{:?}", pane.id);
                        }
                    },
                );
            }
        }
    }

    #[test]
    fn panes_in_a_float_keep_bands_only_into_its_padding() {
        for rows in [3, 4, 5, 6, 24] {
            let mut editor = Editor::default();
            editor.set_frame_size(FrameSize { rows, columns: 60 });
            let long = "a question long enough to take two rows of the float, at least";
            editor.ask(long, "keyboard-quit").unwrap();
            let regions = editor.prompt_layout().unwrap().regions;
            let inner = regions.inner;
            // The rows of padding: the gap above the answer's row, and the row below it. Each
            // goes to the panes on the answer's row alone, never to the label's.
            let last = inner.row + inner.rows - 1;
            let padding = |row: usize, from: usize| {
                from == last
                    && ((regions.gap && row + 1 == last)
                        || (regions.padded_below() && row == last + 1))
            };
            with_panes(
                &editor,
                &statuses(&editor),
                &mut Cells::default(),
                |panes| {
                    for pane in panes
                        .iter()
                        .filter(|pane| pane.layer == Layer::FLOAT_CONTENT)
                    {
                        let region = pane.region;
                        let above = region
                            .row
                            .checked_sub(1)
                            .is_some_and(|row| padding(row, region.row));
                        let below = padding(region.row + region.rows, region.row);
                        assert_eq!(pane.bands.above, above, "{rows} rows: {region:?}");
                        assert_eq!(pane.bands.below, below, "{rows} rows: {region:?}");
                    }
                },
            );
        }
    }

    /// A review comment's draft over several rows (ADR 0122): its answer's pane takes them
    /// all, with the gap above its first and the padding below its last, its field is one
    /// over the same rows, and its text's rows are drawn in it.
    #[test]
    fn a_drafts_answer_of_several_rows_is_one_pane_and_one_field() {
        use oso_core::buffer::Replacement;
        use oso_core::editor::DraftFor;
        use oso_core::review::{Anchor, Side};

        let (mut editor, project) = crate::commands::review::tests::in_project(true);
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 80,
        });
        let (review, _) = editor.add_review(project, "*review*".into());
        let anchor = Anchor::Line {
            side: Side::New,
            number: 1,
        };
        let draft = DraftFor::Comment {
            path: b"a".as_slice().into(),
            anchor,
        };
        editor.open_draft(review, draft, "").unwrap();
        let buffer = editor.prompt().unwrap().buffer();
        let text = "one\ntwo\nthree\nfour";
        let edit = Replacement { range: 0..0, text };
        editor.apply_edits(buffer, &[edit]).unwrap();
        let layout = editor.prompt_layout().unwrap().clone();
        assert_eq!(layout.input.rows, 4);
        assert_eq!(layout.field.rows, 4);
        let regions = layout.regions;
        let mut cells = Cells::default();
        with_panes(&editor, &statuses(&editor), &mut cells, |panes| {
            let float = panes.iter().find(|pane| pane.layer == Layer::FLOAT);
            let panel = float.and_then(|pane| pane.panel.as_ref()).unwrap();
            assert_eq!(panel.field, Some(layout.field));
            let answer = panes
                .iter()
                .find(|pane| pane.region == layout.input)
                .unwrap();
            assert_eq!(answer.bands.above, regions.gap);
            assert_eq!(answer.bands.below, regions.padded_below());
            assert!(regions.padded_below(), "a float of 24 rows has room");
            let PaneContent::Text(view) = &answer.content else {
                panic!("the answer is the prompt's window");
            };
            let lines: Vec<usize> = view.screen.rows().iter().map(|row| row.line).collect();
            assert_eq!(lines, [0, 1, 2, 3], "a row for each line");
            // Nothing else of the float keeps a band into the padding below.
            for pane in panes
                .iter()
                .filter(|pane| pane.layer == Layer::FLOAT_CONTENT && pane.region != layout.input)
            {
                assert!(!pane.bands.below, "{:?}", pane.region);
            }
        });
    }

    /// An editor on two lines of Rust that a server follows, with an error on `x` and a warning
    /// on `fn`.
    fn with_diagnostics() -> Editor {
        use oso_core::buffer::ServerMark;
        use oso_core::diagnostic::{Diagnostics, New, Severity, Tags};
        let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "let x = 1;\nfn f() {}\n"));
        editor.set_frame_size(FrameSize {
            rows: 6,
            columns: 40,
        });
        let id = editor.window().buffer();
        let buffer = editor.buffer_mut(id).unwrap();
        buffer.set_followed(true);
        buffer.set_server(Some(ServerMark::Ready));
        let new = |range, severity| New {
            range,
            severity,
            tags: Tags::default(),
            source: "",
            code: "",
            message: "m",
        };
        let set = Diagnostics::new(
            "fake",
            [new(4..5, Severity::Error), new(11..13, Severity::Warning)],
            buffer.text().len(),
        );
        let revision = buffer.revision();
        assert!(buffer.take_diagnostics(revision, set));
        editor.fit_gutter();
        editor
    }

    /// The debugger's marks are over the bars, with a band on the line where the program stands, and an agent
    /// sees neither (ADR 0371).
    #[test]
    fn the_debuggers_marks_are_over_the_signs_and_an_agent_sees_none() {
        let mut editor = with_diagnostics();
        let buffer = editor.current().0.buffer();
        editor.buffer_mut(buffer).unwrap().toggle_breakpoint(1);
        let rows = DebugRows {
            stopped: Some(0),
            caller: Some(1),
            ..DebugRows::default()
        };
        editor.set_debug_rows(vec![(buffer, rows)]);
        editor.fit_gutter();
        let window = editor.tiled().0.id();
        let column = |cells: &mut Cells| {
            with_panes(&editor, &statuses(&editor), cells, |panes| {
                let id = tiled::pane_id(window, tiled::Part::Signs);
                let signs = panes.iter().find(|pane| pane.id == id).unwrap();
                let band = panes.iter().any(|pane| match &pane.content {
                    PaneContent::Text(view) => {
                        [Face::StoppedLine, Face::CallerLine].iter().all(|of| {
                            (view.fills.iter()).any(|(face, cells)| face == of && !cells.is_empty())
                        })
                    }
                    _ => false,
                });
                let (bars, dots) = match &signs.content {
                    PaneContent::Dots { bars, dots } => (bars[..2].to_vec(), dots[..2].to_vec()),
                    PaneContent::Signs(bars) => (bars[..2].to_vec(), Vec::new()),
                    _ => panic!("signs"),
                };
                (bars, dots, band)
            })
        };
        let bars = vec![Some(Face::DiagnosticError), Some(Face::DiagnosticWarning)];
        let dots = vec![Some(DebugMark::Arrow), Some(DebugMark::Dot)];
        assert_eq!(column(&mut Cells::default()), (bars.clone(), dots, true));
        let mut cells = Cells::default();
        cells.looks.for_agent = true;
        assert_eq!(column(&mut cells), (bars, Vec::new(), false));
    }

    #[test]
    fn a_buffer_a_server_follows_draws_its_signs_lines_and_counts_in_their_faces() {
        let editor = with_diagnostics();
        let regions = editor.tiled_regions();
        assert_eq!(regions.gutter.columns, 1, "the sign column alone");
        let window = editor.tiled().0.id();
        with_panes(
            &editor,
            &statuses(&editor),
            &mut Cells::default(),
            |panes| {
                let signs = panes
                    .iter()
                    .find(|pane| pane.id == tiled::pane_id(window, tiled::Part::Signs))
                    .expect("a sign column");
                assert_eq!(signs.region.columns, 1);
                assert_eq!(signs.region.column, regions.gutter.column);
                let PaneContent::Signs(shown) = &signs.content else {
                    panic!("signs");
                };
                let (e, w) = (Some(Face::DiagnosticError), Some(Face::DiagnosticWarning));
                assert_eq!(&shown[..2], [e, w]);
                let text = panes
                    .iter()
                    .find(|pane| pane.id == tiled::pane_id(window, tiled::Part::Text))
                    .unwrap();
                let PaneContent::Text(view) = &text.content else {
                    panic!("text");
                };
                let lines: Vec<_> = view
                    .marks
                    .underlines
                    .iter()
                    .map(|(face, cells)| (*face, cells.len()))
                    .collect();
                assert_eq!(
                    lines,
                    [
                        (Face::DiagnosticError, 1),
                        (Face::DiagnosticWarning, 1),
                        (Face::DiagnosticInfo, 0)
                    ]
                );
                let modeline = panes
                    .iter()
                    .find(|pane| pane.id == tiled::pane_id(window, tiled::Part::Modeline))
                    .unwrap();
                let Some(rows) = lines_of(&modeline.content) else {
                    panic!("modeline");
                };
                let counts: Vec<_> = rows[0]
                    .iter()
                    .filter(|span| span.text.contains(['E', 'W']) && span.text.starts_with(' '))
                    .map(|span| (span.text, span.face))
                    .collect();
                assert_eq!(
                    counts,
                    [
                        (" E1", Face::DiagnosticError),
                        (" W1", Face::DiagnosticWarning)
                    ]
                );
            },
        );
    }

    /// The gutter's panes are placed by the window's own screen, and the completion popup's by
    /// its shift off the grid (ADR 0246): its regions' 0 on rows of one height.
    #[test]
    fn the_gutter_takes_its_windows_rows_and_the_popup_its_shift() {
        use oso_core::buffer::ServerMark;
        use oso_core::editor::{CompletionPopupAnswer, CompletionPopupItem};
        use oso_core::selection::SelectionSet;
        use oso_core::window::Screen;
        use oso_render::PaneRows;

        let mut editor = Editor::with_buffer(Buffer::from_text("t.rs", "ab\nfo"));
        editor.set_frame_size(FrameSize {
            rows: 20,
            columns: 80,
        });
        let id = editor.window().buffer();
        let buffer = editor.buffer_mut(id).unwrap();
        buffer.set_followed(true);
        buffer.set_server(Some(ServerMark::Ready));
        editor.current_mut().0.selections = SelectionSet::new(5);
        let item = |label: &str| CompletionPopupItem {
            label: label.into(),
            annotation: "".into(),
            filter: None,
            text: label.into(),
            stops: Box::default(),
            choices: Box::default(),
            kind: Default::default(),
            as_is: true,
            own: false,
            range: None,
            extra: Vec::new(),
        };
        let at = editor.ask_at();
        let answer = CompletionPopupAnswer {
            serial: 1,
            incomplete: false,
            invoked: false,
            at,
            revision: at.revision,
            items: vec![item("foo"), item("fox")],
        };
        editor.open_completion_popup(answer).unwrap();
        let mut screen = Screen::default();
        editor.screen(&mut screen);
        let regions = editor.completion_popup_regions(&screen).unwrap();
        with_panes(
            &editor,
            &statuses(&editor),
            &mut Cells::default(),
            |panes| {
                let text = panes.iter().find_map(|pane| match &pane.content {
                    PaneContent::Text(view) if pane.layer == Layer::TILED => Some(view.screen),
                    _ => None,
                });
                let gutter = panes
                    .iter()
                    .find(|pane| pane.id == gutter_id(&editor))
                    .unwrap();
                let placed = match gutter.rows {
                    PaneRows::Screen(screen) => Some(screen),
                    _ => None,
                };
                assert!(placed.zip(text).is_some_and(|(a, b)| std::ptr::eq(a, b)));
                let rows = panes
                    .iter()
                    .find(|pane| pane.region == regions.inner)
                    .unwrap();
                assert!(matches!(rows.rows, PaneRows::Shifted(0)));
            },
        );
    }

    /// Over a selected page, an ask of one row reads on the echo row in no panel, and the echo
    /// row's own pane gives way to it; a message takes the row until the next key, as it takes
    /// isearch's line (ADR 0315, Q7).
    #[test]
    fn over_a_selected_page_an_ask_of_one_row_reads_on_the_echo_row_until_a_message() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "fn main() {}\n"));
        editor.set_frame_size(FrameSize {
            rows: 30,
            columns: 120,
        });
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        editor
            .open_prompt("Find in page: ", Kind::Text { history: None })
            .unwrap();
        let echo = editor.frame().echo;
        let drawn = |editor: &Editor| {
            with_panes(editor, &statuses(editor), &mut Cells::default(), |panes| {
                let floats: Vec<_> = (panes.iter())
                    .filter(|pane| pane.layer >= Layer::FLOAT)
                    .map(|pane| (pane.region, pane.panel.is_some()))
                    .collect();
                (floats, panes.iter().any(|pane| pane.id == ECHO))
            })
        };
        let (floats, echo_pane) = drawn(&editor);
        assert!(!echo_pane, "the prompt has the row");
        assert!(!floats.is_empty());
        for (region, panel) in floats {
            assert!(!panel, "no panel");
            assert_eq!((region.row, region.rows), (echo.row, 1), "{region:?}");
        }
        editor.message("Zoom 125%");
        let (floats, echo_pane) = drawn(&editor);
        assert!(echo_pane && floats.is_empty(), "the message has it");
    }

    /// Under cards, a prompt on the editing area, as the selected window is too narrow, is on
    /// the grid of the top-left window, so that it stays inside the frame (ADR 0315); the tiled
    /// panes keep their own windows' grids.
    #[test]
    fn under_cards_a_float_s_panes_are_on_its_anchor_s_grid() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "fn main() {}\n"));
        editor.set_pixel_grid(frame::PixelGrid::new(10.0, 20.0));
        editor.set_cards(Some(frame::Cards {
            gap: 12,
            padding: 8,
            sides: 8,
        }));
        editor.set_surface(1000, 800);
        editor.split_window(frame::Way::Across, false).unwrap();
        editor.other_window(1);
        editor.split_window(frame::Way::Across, false).unwrap();
        editor.other_window(1);
        editor
            .open_prompt("Find: ", Kind::Text { history: None })
            .unwrap();
        let first = editor.frame().windows()[0].0;
        let top_left = editor.frame().regions(first).unwrap().origin();
        assert_ne!(editor.tiled_regions().origin(), top_left);
        with_panes(&editor, &[], &mut Cells::default(), |panes| {
            let floats: Vec<_> = (panes.iter())
                .filter(|pane| pane.layer >= Layer::FLOAT)
                .collect();
            assert!(!floats.is_empty());
            for pane in floats {
                assert_eq!(pane.origin, Some(top_left), "{:?}", pane.id);
            }
            let tiled = panes.iter().filter(|pane| pane.layer < Layer::FLOAT);
            assert!(tiled.into_iter().all(|pane| pane.origin.is_none()));
        });
    }
}
