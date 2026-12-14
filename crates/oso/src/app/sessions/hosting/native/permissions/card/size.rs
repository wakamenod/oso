//! What a native session's permission card is drawn at (ADR 0170, ADR 0180): the width of the
//! window that carries it, and for a question's or a plan's card, which grows to what it says, the
//! rows that window has for it.
//!
//! Must not depend on: key presses or how a frame is drawn; it reads the frame's layout.
//!
//! A card no window shows keeps the size it was drawn at: nothing is drawn again for a session
//! the person is not in.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::WindowRegions;
use oso_core::window::{DockSlot, WindowId};

use crate::app::App;
use crate::sessions::native::card::{self, Question};
use crate::sessions::worker::SessionKey;

/// What a card is drawn at while no window shows its session.
pub(super) const UNSHOWN: (usize, usize) = (80, card::UNSHOWN_ROWS);
/// The rows of the transcript a card that grows leaves.
const TRANSCRIPT: usize = 4;
/// The most rows a card that grows takes: what its dock gives it.
const MOST: usize = 60;

/// The rows of a session's footer: a card that grows leaves them, whether it shows now or gave way
/// to it, so that its room is the same either way.
const FOOTER: usize = 1;

/// The rows of an empty composer's float, its text's row and its edges, which a card that grows
/// leaves while the float is hidden by a short host, as it does the float's rows while it shows
/// (ADR 0308).
const FLOAT: usize = 3;

/// The most rows the strip takes (ADR 0170).
const STRIP: usize = 6;

/// The rows a card that grows may take of a window that gives its transcript `transcript` rows
/// now, the composer's float over them among them, the card `card`, a float `float` rows high,
/// whether the footer shows, and how many rows the strip wants that it does not have: it leaves
/// those to the strip, as the composer's float leaves the host no rows of slack for it (ADR 0308).
fn room(transcript: usize, card: usize, float: usize, (footer, strip): (bool, usize)) -> usize {
    let hidden = if footer { 0 } else { FOOTER };
    (transcript + card)
        .saturating_sub(TRANSCRIPT + float + hidden + strip)
        .min(MOST)
}

/// The rows a card that grows may take of `carrier`, which carries what is docked under `transcript`
/// and shows `card` rows of it.
pub(in crate::app::sessions::hosting::native::permissions) fn room_of(
    editor: &Editor,
    transcript: BufferId,
    (id, carrier): (WindowId, &WindowRegions),
    card: usize,
) -> usize {
    let frame = editor.frame();
    let composer = editor.dock_window(transcript, DockSlot::Composer);
    // The rows of its float, or those it would have, unless the person hid it or it does not float.
    let floats = composer.filter(|_| !editor.dock_hidden(transcript, DockSlot::Composer));
    let floats = floats.and_then(|composer| editor.window_by_id(composer));
    let floats = floats.filter(|window| editor.shown(window).mode() == Mode::Composer);
    let float = floats.map_or(0, |window| {
        frame.floated(window.id()).map_or(FLOAT, |cells| cells.rows)
    });
    // The rows the strip wants and gave to the card.
    let strip = editor.dock_window(transcript, DockSlot::Strip);
    let strip = strip.and_then(|id| Some((editor.window_by_id(id)?, editor.regions(id))));
    let strip = strip.map_or(0, |(window, regions)| {
        let wants = editor.shown(window).text().line_count().min(STRIP);
        wants.saturating_sub(regions.map_or(0, |regions| regions.text.rows))
    });
    let footer = frame.footer(id).is_some();
    room(carrier.text.rows, card, float, (footer, strip))
}

impl App {
    /// What session `key`'s card is drawn at now: its width, and the rows it has if it grows, else
    /// none; `None` while no window carries the session's docks.
    pub(super) fn card_size(&self, key: SessionKey) -> Option<(usize, usize)> {
        let native = self.hosting.natives.map.get(&key)?;
        let dock = |slot| {
            let window = self.editor.dock_window(native.buffer, slot)?;
            let text = self.editor.regions(window)?.text;
            (text.rows > 0 && text.columns > 0).then_some(text)
        };
        let shown = dock(DockSlot::Card);
        // A dock is inside the rows of the window that carries it, from its left edge.
        let inside = shown.or_else(|| dock(DockSlot::Composer));
        let (id, carrier) = (self.editor.frame().windows().iter()).find_map(|(id, regions)| {
            let window = self.editor.window_by_id(*id)?;
            let holds = inside.is_none_or(|inside| {
                (regions.text.row..regions.body().row + regions.body().rows).contains(&inside.row)
                    && (regions.gutter.column..=regions.text.column).contains(&inside.column)
            });
            let its = window.docked().is_none() && window.buffer() == native.buffer && holds;
            its.then_some((*id, regions))
        })?;
        if carrier.text.columns == 0 {
            return None;
        }
        let question = self.hosting.natives.permissions.asks.shown(key);
        let grows = (question.and_then(|ask| ask.question())).is_some_and(Question::grows);
        let rows = if grows {
            let card = shown.map_or(0, |shown| shown.rows);
            room_of(&self.editor, native.buffer, (id, carrier), card)
        } else {
            0
        };
        Some((carrier.gutter.columns + carrier.text.columns, rows))
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::{BufferId, Mode};
    use oso_core::editor::Editor;
    use oso_core::frame::FrameSize;
    use oso_core::window::DockSlot;

    use super::super::SETTLES;
    use super::{MOST, TRANSCRIPT, room, room_of};

    #[test]
    fn a_card_leaves_four_rows_and_the_float_at_most_sixty_and_stays_so_once_drawn() {
        let shown = (true, 0);
        assert_eq!(room(35, 0, 0, shown), 35 - TRANSCRIPT);
        assert_eq!(
            room(35, 0, 5, shown),
            35 - TRANSCRIPT - 5,
            "the float's rows"
        );
        // Drawn, it has the rows it took: its room is the same.
        for card in [5, 12, 31] {
            assert_eq!(room(35 - card, card, 3, shown), room(35, 0, 3, shown));
        }
        assert_eq!(room(200, 0, 3, shown), MOST);
        assert_eq!(room(3, 0, 0, shown), 0);
        // A footer or strip rows that gave way to it are not its own: its room is as with them.
        assert_eq!(room(36, 0, 3, (false, 0)), room(35, 0, 3, shown));
        assert_eq!(room(37, 0, 3, (true, 2)), room(35, 0, 3, shown));
    }

    /// A session whose card grows to its room, with a strip and a draft.
    struct Setup {
        editor: Editor,
        host: BufferId,
        card: BufferId,
        composer: BufferId,
    }

    fn lines(rows: usize) -> String {
        vec!["x"; rows].join("\n")
    }

    impl Setup {
        fn new(rows: usize, strip: usize) -> Self {
            let mut editor = Editor::default();
            let host = editor.add_native_session_buffer("*claude: s*");
            editor.show(host);
            let mut dock = |slot, mode, text: &str| {
                let id = editor.add_internal_buffer(format!("*{slot:?}*"), mode);
                editor.set_internal_text(id, text);
                editor.set_dock(host, slot, Some(id));
                id
            };
            dock(DockSlot::Strip, Mode::Todo, &lines(strip));
            let card = dock(DockSlot::Card, Mode::Card, "x");
            let composer = dock(DockSlot::Composer, Mode::Composer, "");
            editor.set_footer(host, Some(String::new()));
            editor.set_frame_size(FrameSize { rows, columns: 80 });
            Self {
                editor,
                host,
                card,
                composer,
            }
        }

        /// The card drawn again until its room is what it was drawn at: how often, and its rows.
        fn settle(&mut self) -> (usize, usize) {
            let mut drawn = 0;
            let mut at = self.editor.buffer(self.card).unwrap().text().line_count();
            loop {
                let id = self.editor.window().id();
                let regions = *self.editor.regions(id).unwrap();
                let card = self.editor.dock_window(self.host, DockSlot::Card).unwrap();
                let rows = self.editor.regions(card).map_or(0, |r| r.text.rows);
                let now = room_of(&self.editor, self.host, (id, &regions), rows).max(1);
                if now == at {
                    return (drawn, at);
                }
                drawn += 1;
                assert!(drawn < 20, "it goes on: {at} and {now}");
                at = now;
                self.editor.set_internal_text(self.card, &lines(now));
            }
        }
    }

    /// However the draft and the window change, the card's rows settle within the times it is drawn
    /// again, and the composer's float, the strip and the footer are there once they did.
    #[test]
    fn a_card_that_grows_settles_beside_a_composers_float_and_the_footer() {
        for strip_rows in [1, 6] {
            let mut setup = Setup::new(45, strip_rows);
            let mut most = setup.settle().0;
            for (rows, draft) in [
                (45, 4),
                (45, 10),
                (45, 1),
                (24, 1),
                (24, 10),
                (60, 10),
                (60, 1),
            ] {
                let size = FrameSize { rows, columns: 80 };
                setup
                    .editor
                    .set_internal_text(setup.composer, &lines(draft));
                setup.editor.set_frame_size(size);
                let (drawn, card) = setup.settle();
                most = most.max(drawn);
                let id = setup.editor.window().id();
                let composer = setup.editor.dock_window(setup.host, DockSlot::Composer);
                let frame = setup.editor.frame();
                if card > 1 {
                    assert!(frame.floated(composer.unwrap()).is_some(), "{rows} {draft}");
                    assert!(frame.footer(id).is_some(), "{rows} {draft}");
                    let strip = setup.editor.dock_window(setup.host, DockSlot::Strip);
                    let shown = setup.editor.regions(strip.unwrap()).unwrap().text.rows;
                    assert_eq!(shown, strip_rows, "{rows} {draft}");
                }
            }
            assert!(most < SETTLES, "{strip_rows}: {most}");
        }
    }
}
