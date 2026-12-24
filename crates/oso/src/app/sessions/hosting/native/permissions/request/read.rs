//! What of a native session's call the person was shown (ADR 0182, "Reading"): what the window that
//! carries its line shows of its block, looked at after each event, as each frame was presented,
//! and before a key answers. And what of a plan, its card's window's rows, by the same rule.
//!
//! Must not depend on: key presses. What is read of it is the reading's own to say.
//!
//! - Only of the window the session's line is laid out in, and of its rows those that the composer's
//!   float and the line above it leave in view (ADR 0308, ADR 0353), and only while it, or what is
//!   docked in it, is selected, oso's window is in front and in sight, and nothing is open over the
//!   rows: a prompt, a menu, a float, a jump's labels, or an input method's candidates.
//! - Not of a row whose text reaches under what the last frame drew over it: the mark of the rows
//!   below, a hidden draft's pill, a message or the search card; nor of any while the key list
//!   shows ([`under`]). A call's questions in their float ask the same.
//! - A frame's view is taken as the frame was built, before it was drawn: what came after is another.
//! - Rows are laid out only while the request may be read: else a look costs a few seeks.

use std::time::Instant;

use oso_core::display_map::wrap_map::WrapSnapshot;
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::window::{DockSlot, Screen};

use crate::app::App;
use crate::app::draw::covered_from;
use crate::app::draw::over::Over;
use crate::app::sessions::hosting::native::NativeSessions;
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::app::sessions::hosting::native::permissions::Permissions;
use crate::app::sessions::hosting::native::permissions::card::card_shows_all;
use crate::sessions::native::asks::Ask;
use crate::sessions::native::card::Question;
use crate::sessions::native::request::reading::rows::rows;
use crate::sessions::native::request::reading::{Reading, Row, Under, View};
use crate::sessions::native::tail::Part;
use crate::sessions::worker::SessionKey;

/// Room for what a window shows, kept between looks.
#[derive(Default)]
pub(super) struct Room {
    screen: Screen,
    view: View,
    /// What each shown call's window shows as the frame under way was built, with the cells of that
    /// window's text, the first `framed`.
    frame: Vec<(SessionKey, Option<CellRect>, View)>,
    framed: usize,
}

impl std::fmt::Debug for Room {
    /// Leaves out the rows, as a screen's does.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Room").finish_non_exhaustive()
    }
}

/// Puts what the window that carries session `key`'s line shows of its block in `view`: attended
/// only if `watched`, which says that nothing is open over it and the person is at it. The cells of
/// that window's text, if its rows are looked at.
pub(super) fn view_of(
    editor: &Editor,
    natives: &NativeSessions,
    (key, watched): (SessionKey, bool),
    (screen, view): (&mut Screen, &mut View),
) -> Option<CellRect> {
    view.rows.clear();
    (view.window, view.columns) = (None, 0);
    (view.wraps, view.attended, view.across) = (false, false, false);
    let native = natives.map.get(&key)?;
    let (id, regions) = carrier(editor, native.buffer, DockSlot::Card)?;
    view.window = Some(id);
    // The window, or one docked in it, which is laid out in the one window that carries them.
    let (selected, _) = editor.tiled();
    let here = selected.id() == id
        || selected
            .docked()
            .is_some_and(|(host, _)| host == native.buffer);
    view.attended = watched && here;
    if !view.attended {
        return None;
    }
    if let Some(question) = (natives.permissions.asks.shown(key)).and_then(|ask| ask.question()) {
        return card_view(editor, natives, (key, question), (screen, view));
    }
    let (window, buffer) = (editor.window_by_id(id)?, editor.buffer(native.buffer)?);
    let display = buffer.display();
    editor.screen_of(id, screen);
    view.columns = regions.text.columns;
    // What is laid out, and not what the buffer asks for: a narrow window does not wrap.
    let wraps = (window.wrap_of(&display)).is_some_and(WrapSnapshot::wraps);
    view.wraps = wraps && window.scroll().left == 0;
    let body = native.part_place(Part::Body);
    view.across = rows(
        screen,
        &display,
        (
            uncovered(editor, native.buffer, regions),
            editor.frame().cell_height(),
        ),
        &body,
        &mut view.rows,
    );
    Some(regions.text)
}

/// [`view_of`] of session `key`'s card, which asks `question`: its rows of the plan, in bytes of that.
/// Each is as wide as the card, so that none wraps, while its window shows all of the card.
fn card_view(
    editor: &Editor,
    natives: &NativeSessions,
    (key, question): (SessionKey, &Question),
    (screen, view): (&mut Screen, &mut View),
) -> Option<CellRect> {
    let host = natives.map.get(&key)?.buffer;
    let id = editor.dock_window(host, DockSlot::Card)?;
    let text = editor.regions(id)?.text;
    (view.window, view.columns) = (Some(id), text.columns);
    view.wraps = card_shows_all(editor, natives, key);
    editor.screen_of(id, screen);
    let rows = screen.rows().iter().take(text.rows).enumerate();
    view.rows.extend(rows.filter_map(|(at, row)| {
        let (bytes, cells) = question.line(row.line)?;
        Some(Row {
            start: bytes.start,
            end: bytes.end,
            at,
            cells,
            under: None,
        })
    }));
    Some(text)
}

/// What of `over` lies over a row's text, which starts at the frame's cell `(row, column)` and is
/// `cells` wide. `floating` rows are a buffer float's, which is over what the windows' text has over
/// it. The one answer for a call's block and for a call's questions.
pub(super) fn under(
    over: &[Over],
    (row, column, cells): (usize, usize, usize),
    floating: bool,
) -> Option<Under> {
    let on = |cover: CellRect| {
        (cover.row..cover.row + cover.rows).contains(&row)
            && cover.column < column + cells
            && column < cover.column + cover.columns
    };
    let mut float = None;
    for over in over {
        match *over {
            Over::KeyList => return Some(Under::KeyList),
            Over::Toast(cells) if on(cells) => return Some(Under::Message),
            Over::SearchCard(cells) if on(cells) => float = Some(Under::Float),
            Over::Below(cells) | Over::Pill(cells) if !floating && on(cells) => {
                float = Some(Under::Float);
            }
            Over::Toast(_) | Over::SearchCard(_) | Over::Below(_) | Over::Pill(_) => {}
        }
    }
    float
}

/// Whether something that takes the keys is open over the windows of `editor`, and over the buffer
/// float; or, unless the rows are that float's, `floating`, whether one shows.
pub(super) fn is_open_over(editor: &Editor, floating: bool) -> bool {
    editor.prompt().is_some()
        || editor.hover().is_some()
        || editor.completion_popup().is_some()
        || editor.jump().is_some()
        || (!floating && editor.buffer_float_layout().is_some())
}

/// Notes in `view`, of a window whose text has the cells `text`, what of `over` lies over each row.
fn lie_over(view: &mut View, text: Option<CellRect>, over: &[Over]) {
    let Some(text) = text else {
        return;
    };
    let across = view.across;
    for row in &mut view.rows {
        let on = |at| under(over, (text.row + at, text.column, row.cells), false);
        row.under = on(row.at).or_else(|| on(row.at + 1).filter(|_| across));
    }
}

/// The rows of `regions`' text that what lies over its bottom leaves in view, from its top: those
/// above the composer's float docked under `transcript`, and above its request's line right over that
/// float, as they cover the rest (ADR 0308, ADR 0353).
pub(super) fn uncovered(
    editor: &Editor,
    transcript: oso_core::buffer::BufferId,
    regions: &oso_core::frame::WindowRegions,
) -> usize {
    let text = regions.text;
    covered_from(editor, transcript)
        .filter(|top| (text.row..text.row + text.rows).contains(top))
        .map_or(text.rows, |top| top - text.row)
}

/// What of the call or the plan `ask` shows was read.
fn reading(ask: &Ask) -> Option<&Reading> {
    let call = ask.request().map(|request| &request.reading);
    call.or_else(|| ask.question().map(|question| &question.reading))
}

/// [`reading`], to look at more of it.
fn reading_mut(ask: &mut Ask) -> Option<&mut Reading> {
    if ask.request().is_some() {
        return ask.request_mut().map(|request| &mut request.reading);
    }
    ask.question_mut().map(|question| &mut question.reading)
}

impl Permissions {
    /// The sessions that show what is read before it is allowed: a call or questions, or a plan's card.
    fn read_keys(&self) -> impl Iterator<Item = SessionKey> {
        let cards = self.drawn.iter().map(|&(key, _)| key);
        (self.requests.waiting.iter().map(|waiting| waiting.key)).chain(cards)
    }
}

impl App {
    /// Whether the person is at oso's window with nothing open over its rows, a buffer float's own if
    /// `floating`, as a row read then was seen. What is drawn over them and takes no keys is
    /// [`under`]'s.
    pub(super) fn rows_are_seen(&self, floating: bool) -> bool {
        self.window_seen_since().is_some()
            && !is_open_over(&self.editor, floating)
            && !self.dispatcher.menu_open()
            && !self.composing()
    }

    /// Looks at what session `key`'s call's window, or its plan's card's, shows, at `now`.
    pub(in crate::app::sessions::hosting::native::permissions) fn look_at_request(
        &mut self,
        key: SessionKey,
        now: Instant,
    ) {
        let watched = self.rows_are_seen(false);
        let mut room = std::mem::take(&mut self.hosting.natives.permissions.requests.room);
        let text = view_of(
            &self.editor,
            &self.hosting.natives,
            (key, watched),
            (&mut room.screen, &mut room.view),
        );
        lie_over(&mut room.view, text, self.drawn_over());
        self.looked(key, &room.view, false, now);
        self.hosting.natives.permissions.requests.room = room;
    }

    /// Looks at what each plan's card's window shows, at `now`.
    pub(super) fn look_at_cards(&mut self, now: Instant) {
        for at in 0..self.hosting.natives.permissions.drawn.len() {
            let (key, _) = self.hosting.natives.permissions.drawn[at];
            self.look_at_request(key, now);
        }
    }

    /// What session `key`'s call's window showed at `now` was `view`, a frame of it `presented` or
    /// not.
    fn looked(&mut self, key: SessionKey, view: &View, presented: bool, now: Instant) {
        let permissions = &mut self.hosting.natives.permissions;
        let reading = permissions.asks.shown_mut(key).and_then(reading_mut);
        if !reading.is_some_and(|reading| reading.look(view, presented, now)) {
            return;
        }
        // What the line says of it may be another thing now; a question's choices say nothing of it.
        if let Some(waiting) = permissions.requests.waiting(key) {
            waiting.drawn.stale = true;
        }
        // It is read once a frame of it was presented.
        if view.attended && !presented {
            self.request_redraw();
        }
    }

    /// A frame is about to be drawn: what it shows of each shown call is kept.
    pub(in crate::app) fn note_frame_of_requests(&mut self) {
        let NativeSessions { permissions, .. } = &mut self.hosting.natives;
        permissions.requests.room.framed = 0;
        if permissions.requests.waiting.is_empty() && permissions.drawn.is_empty() {
            return;
        }
        // Where the frame shows it.
        self.fit_rooms_above();
        let NativeSessions { permissions, .. } = &mut self.hosting.natives;
        let mut room = std::mem::take(&mut permissions.requests.room);
        let watched = self.rows_are_seen(false);
        for key in self.hosting.natives.permissions.read_keys() {
            if room.framed == room.frame.len() {
                (room.frame).push((key, None, View::default()));
            }
            let (of, text, view) = &mut room.frame[room.framed];
            *of = key;
            let into = (&mut room.screen, view);
            *text = view_of(&self.editor, &self.hosting.natives, (key, watched), into);
            room.framed += 1;
        }
        self.hosting.natives.permissions.requests.room = room;
    }

    /// The frame was drawn, and `presented` or not: what it showed was seen from now on.
    pub(in crate::app) fn frame_of_requests_drawn(&mut self, presented: bool) {
        let requests = &mut self.hosting.natives.permissions.requests;
        if requests.room.framed == 0 {
            return;
        }
        requests.drawn_now = true;
        let mut room = std::mem::take(&mut requests.room);
        for (key, text, view) in room.frame.iter_mut().take(room.framed) {
            lie_over(view, *text, self.drawn_over());
            self.looked(*key, view, presented, Instant::now());
            // What a message lay over in a call's questions is in view once it went.
            self.look_again_at_questions(*key);
            self.draw_line(*key);
        }
        self.hosting.natives.permissions.requests.room = room;
    }

    /// When what is in view of a call is read, if nothing changes first.
    pub(in crate::app::sessions::hosting::native) fn request_read_deadline(
        &self,
    ) -> Option<Instant> {
        let permissions = &self.hosting.natives.permissions;
        (permissions.read_keys())
            .filter_map(|key| reading(permissions.asks.shown(key)?)?.due())
            .min()
    }
}

#[cfg(test)]
#[path = "read_tests.rs"]
mod tests;
