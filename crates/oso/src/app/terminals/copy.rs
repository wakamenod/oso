//! Copy mode in the app (ADR 0203), as ghostel's: `C-c C-t` asks the selected terminal's thread
//! for its screen and scrollback as text, `oso-terminal-copy` builds that into a buffer's text,
//! and the copy, `NAME (copy)`, read-only, is shown in the terminal's window, at the line the
//! view showed: point at the cursor, with the mark there for `C-SPC`, at the prompt before for
//! `C-c M-p`, or a mouse drag's cells as the region; with `C-s`, `consult-line` opens over it,
//! and giving that up goes back to the terminal (step 4). From the floating terminal the copy
//! shows in the same float, at its place and size, and the window beneath is not touched (ADR
//! 0268). Leaving it shows the terminal again at its bottom, where the copy showed, drops the
//! copy off the UI thread, and sends the key that left, if one did; hiding the float leaves it
//! too. Its text has the terminal's foreground colors, as the theme's 16 (step 3). Its program
//! keeps running meanwhile. The copy follows its terminal for the agent
//! channel: withheld unless the person let agents read the terminal, and while its program
//! reads a password.
//!
//! Must not depend on: how a frame is drawn. Nothing here logs the text.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use oso_core::buffer::{BufferId, CopyMarks, Mode};
use oso_core::display_map::TabWidth;
use oso_core::editor::{CopyAt, Editor};
use oso_core::key::KeyPress;
use oso_core::load::{Reloaded, decode_all};
use oso_core::rope::Rope;
use oso_core::selection::{MarkActive, Selection, SelectionSet};
use oso_core::window::{Scroll, WindowId};
use oso_term::{Copied, Place, ScreenCell};

use crate::terminal::colors::{CopyLooks, LookRun, look_runs};

use super::super::{App, UserEvent};

mod float;
mod links;

/// What the echo area says on entering a copy.
const ENTERED: &str =
    "Copy mode: q or a typed key goes back to the terminal; M-w copies the region";

/// The terminals in copy mode, by their buffers, and the asks made.
#[derive(Default)]
pub(in crate::app) struct Copies {
    /// The last ask's number; each ask has a new one.
    asked: u64,
    by_terminal: HashMap<BufferId, Copying>,
}

/// One terminal's copy, from the ask on.
struct Copying {
    ask: u64,
    at: CopyAt,
    /// The window it was asked in, which shows the copy once it is built: the float's, for the
    /// floating terminal's.
    window: WindowId,
    /// What that window shows until then: the terminal.
    shows: BufferId,
    /// It is the floating terminal's, in the float (ADR 0268).
    float: bool,
    /// The copy's buffer, once it shows.
    buffer: Option<BufferId>,
    /// `C-s`'s search is open over it: giving it up goes back to the terminal.
    searching: bool,
    /// Its OSC 8 links, byte ranges of its text with their targets, once it shows.
    links: Vec<(Range<usize>, Arc<str>)>,
    /// The link whose target the echo area last showed as point came onto it, by its index.
    link_shown: Option<usize>,
}

/// A copy built off the UI thread.
pub(crate) struct Built {
    terminal: BufferId,
    ask: u64,
    text: Reloaded,
    /// Where the view's first row starts, point, and the mark, as offsets in the text.
    top: usize,
    point: usize,
    mark: Option<usize>,
    /// Where each prompt's input starts.
    prompts: Vec<usize>,
    /// The terminal's columns, where the copy's rows break (ADR 0268, step 2).
    columns: usize,
    /// The text's looks, as its terminal draws them (ADR 0268, step 2), its links underlined.
    looks: Vec<LookRun>,
    /// Its OSC 8 links, byte ranges of the text with their targets (ADR 0120, as amended).
    links: Vec<(Range<usize>, Arc<str>)>,
    /// The scrollback's rows left out to keep within the bound.
    cut: usize,
    /// What the echo area says of where point went, when it did not go where asked.
    note: Option<&'static str>,
}

/// Its text is the terminal's, which no log line holds.
impl std::fmt::Debug for Built {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Built")
            .field("terminal", &self.terminal)
            .field("ask", &self.ask)
            .finish_non_exhaustive()
    }
}

impl App {
    /// `C-c C-t`, `C-SPC` or `C-c M-p` in a terminal: asks its thread for the screen and the
    /// scrollback. From the floating terminal, the copy will show in the float (ADR 0268).
    pub(super) fn copy_asked(&mut self, at: CopyAt) {
        let (window, terminal, float) = match self.float_shown() {
            Some((window, float)) => (window, float, true),
            None => {
                let window = self.editor.tiled().0;
                (window.id(), window.buffer(), false)
            }
        };
        self.ask_copy(window, terminal, at, None, float);
    }

    /// A mouse drag ended over the terminal `terminal`'s cells in `window`: copy mode with
    /// them as the region, as ghostel's (ADR 0203). A drag that selected nothing asks nothing.
    pub(in crate::app) fn copy_dragged(&mut self, window: WindowId, terminal: BufferId) {
        let ends = (self.terminals.map.get(terminal)).and_then(|h| h.grid.selection_ends());
        let Some((from, to)) = ends else {
            return;
        };
        let cell = |spot: crate::terminal::selection::Spot| ScreenCell {
            row: spot.line,
            column: spot.column,
        };
        // In the floating terminal, the copy shows in the float (ADR 0268).
        let float = self.float_shown().is_some_and(|(shown, _)| shown == window);
        self.ask_copy(
            window,
            terminal,
            CopyAt::Cursor,
            Some([cell(from), cell(to)]),
            float,
        );
    }

    /// Asks the terminal `terminal`'s thread for its copy, to show in `window`.
    fn ask_copy(
        &mut self,
        window: WindowId,
        terminal: BufferId,
        at: CopyAt,
        region: Option<[ScreenCell; 2]>,
        float: bool,
    ) {
        let shows = (self.editor.window_by_id(window)).map(oso_core::window::Window::buffer);
        let handle = (self.terminals.map.get(terminal)).and_then(|h| h.terminal.as_ref());
        let (Some(shows), Some(handle)) = (shows, handle) else {
            self.editor
                .message("No program runs in this terminal: nothing to copy");
            return;
        };
        let copies = &mut self.terminals.copies;
        if copies.by_terminal.contains_key(&terminal) {
            return;
        }
        copies.asked += 1;
        let ask = copies.asked;
        handle.read_copy(ask, region);
        copies.by_terminal.insert(
            terminal,
            Copying {
                ask,
                at,
                window,
                shows,
                float,
                buffer: None,
                searching: false,
                links: Vec::new(),
                link_shown: None,
            },
        );
    }

    /// The terminal `terminal`'s thread read its screen and scrollback for the copy asked:
    /// the text is built into a buffer's off the UI thread. A read no ask waits for any more
    /// goes.
    pub(super) fn copy_read(&mut self, terminal: BufferId, copied: Copied) {
        let at = (self.terminals.copies.by_terminal.get(&terminal))
            .filter(|copying| copying.ask == copied.ask && copying.buffer.is_none())
            .map(|copying| copying.at);
        let Some(at) = at else {
            return self.freer.free(copied);
        };
        // The rows the view shows: the cursor is shown with them, or point goes to the top.
        let rows = (self.terminals.map.get(terminal))
            .and_then(|hosted| hosted.sized)
            .map_or(0, |size| usize::from(size.rows));
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-terminal-copy".into())
            .spawn(move || {
                let built = build(terminal, copied, rows, at);
                let _ = waker.send(UserEvent::TerminalCopy(Box::new(built)));
            });
        if spawned.is_err() {
            self.terminals.copies.by_terminal.remove(&terminal);
            self.editor.message("The terminal's copy could not be made");
        }
    }

    /// A copy is built: it shows in the window it was asked in, if that still shows what it
    /// showed, the float's in the float's place; else it goes.
    pub(in crate::app) fn copy_built(&mut self, built: Built) {
        let Built {
            terminal,
            ask,
            text,
            top,
            point,
            mark,
            prompts,
            columns,
            looks,
            links,
            cut,
            note,
        } = built;
        let Some(copying) = (self.terminals.copies.by_terminal.get(&terminal))
            .filter(|copying| copying.ask == ask && copying.buffer.is_none())
        else {
            return self.freer.free(text);
        };
        let (window, float, at) = (copying.window, copying.float, copying.at);
        let shows = (self.editor.window_by_id(window)).is_some_and(|w| w.buffer() == copying.shows);
        let name = (self.editor.buffer(terminal)).map(|b| format!("{} (copy)", b.name()));
        let (true, Some(name)) = (shows, name) else {
            self.terminals.copies.by_terminal.remove(&terminal);
            return self.freer.free(text);
        };
        // The drag's cells are the region from now on.
        self.clear_terminal_selection(terminal);
        let copy = self.editor.add_internal_buffer(name, Mode::TerminalCopy);
        follow_terminal_for_agents(&mut self.editor, terminal, copy);
        self.editor.set_wraps(copy, true);
        let left = self.editor.set_internal_reloaded(copy, text);
        self.freer.free(left);
        // The terminal's looks (ADR 0268, step 2), which its terminal keeps while it shows.
        if let Some(hosted) = self.terminals.map.get_mut(terminal) {
            let before = std::mem::replace(
                &mut hosted.copy_looks,
                CopyLooks {
                    buffer: Some(copy),
                    runs: looks,
                },
            );
            self.freer.free(before.runs);
        }
        // Its rows break at the terminal's columns, and its modeline is the terminal's.
        let marks = CopyMarks {
            prompts,
            columns,
            terminal: Some(terminal),
        };
        self.editor.set_copy_marks(copy, marks);
        if float {
            self.show_copy_in_float(copy);
        } else {
            self.editor.show_in(window, copy);
        }
        self.editor.restore_positions_in(
            window,
            selections(point, mark),
            Scroll {
                start: top,
                left: 0,
            },
        );
        if let Some(copying) = self.terminals.copies.by_terminal.get_mut(&terminal) {
            copying.buffer = Some(copy);
            copying.searching = at == CopyAt::Search;
            copying.links = links;
        }
        let said = match (note, cut) {
            (Some(note), _) => format!("{ENTERED}. {note}"),
            (None, 0) => ENTERED.to_owned(),
            (None, cut) => format!("{ENTERED}. {cut} rows older than these were left out (64 MiB)"),
        };
        self.editor.message(said);
        // `C-s`: the lines' search, as `M-s l` there (step 4).
        if at == CopyAt::Search {
            let _ = self.dispatcher.run_as_key(&mut self.editor, "consult-line");
        }
        self.request_redraw();
    }

    /// `q`, `M-w` or a typed key in a copy: its terminal shows again at its bottom where the
    /// copy showed, in the float for the floating terminal's (ADR 0268), the copy goes, and
    /// `keys` go to the program.
    pub(super) fn copy_left(&mut self, keys: Vec<KeyPress>) {
        // The window keys went to: the float's, while it shows the floating terminal's copy.
        let window = self.editor.current().0;
        let (window, copy) = (window.id(), window.buffer());
        let Some(terminal) = (self.terminals.copies.by_terminal.iter())
            .find(|(_, copying)| copying.buffer == Some(copy))
            .map(|(terminal, _)| *terminal)
        else {
            return;
        };
        self.leave_copy(terminal, copy, window);
        if !keys.is_empty() && self.editor.buffer(terminal).is_some() {
            self.dispatcher
                .send_keys_to(&mut self.editor, terminal, keys);
            for (buffer, send) in self.dispatcher.take_terminal_sends(&mut self.editor) {
                self.terminal_send(buffer, send);
            }
        }
        self.request_redraw();
    }

    /// Something is sent to `terminal`'s program, as a session's command sends it from its
    /// copy: copy mode is left first, as a typed key leaves it (ADR 0268, step 2).
    pub(super) fn leave_copy_of(&mut self, terminal: BufferId) {
        let shown = (self.terminals.copies.by_terminal.get(&terminal))
            .and_then(|copying| Some((copying.buffer?, copying.window)));
        if let Some((copy, window)) = shown {
            self.leave_copy(terminal, copy, window);
        }
    }

    /// `terminal` shows again where its copy `copy` showed in `window`, and the copy goes.
    fn leave_copy(&mut self, terminal: BufferId, copy: BufferId, window: WindowId) {
        let Some(copying) = self.terminals.copies.by_terminal.remove(&terminal) else {
            return;
        };
        let shows = (self.editor.window_by_id(window)).is_some_and(|w| w.buffer() == copy);
        if self.editor.buffer(terminal).is_some() {
            if copying.float {
                self.show_float_again(terminal, copy, window);
            } else if shows {
                self.editor.show_in(window, terminal);
            }
        }
        self.drop_copy(terminal, copy);
    }

    /// After each event: goes back from a copy whose search `C-s` opened was given up, drops
    /// the floating terminal's copy once the float no longer shows it (ADR 0268), forgets copies
    /// whose buffer went, and keeps each copy as readable to the agent channel as its terminal
    /// is.
    pub(super) fn sync_copies(&mut self) {
        self.after_searches();
        self.show_copy_link();
        self.drop_hidden_float_copy();
        let editor = &self.editor;
        (self.terminals.copies.by_terminal).retain(|_, copying| {
            copying
                .buffer
                .is_none_or(|copy| editor.buffer(copy).is_some())
        });
        let shown: Vec<(BufferId, BufferId)> = (self.terminals.copies.by_terminal.iter())
            .filter_map(|(terminal, copying)| Some((*terminal, copying.buffer?)))
            .collect();
        for (terminal, copy) in shown {
            follow_terminal_for_agents(&mut self.editor, terminal, copy);
        }
    }

    /// A search `C-s` opened that closed: given up with `C-g`, the copy goes back to its
    /// terminal, as ghostel's consult-line given up leaves the terminal as it was; answered,
    /// the copy stays at the line picked.
    fn after_searches(&mut self) {
        let given_up = self.dispatcher.take_given_up().contains(&"consult-line");
        if self.editor.prompt().is_some() {
            return;
        }
        // The selected window's: the float's, for the floating terminal's copy (ADR 0268).
        let shown = self.editor.current().0.buffer();
        let mut leave = false;
        for copying in self.terminals.copies.by_terminal.values_mut() {
            if copying.searching {
                copying.searching = false;
                leave |= given_up && copying.buffer == Some(shown);
            }
        }
        if leave {
            self.copy_left(Vec::new());
        }
    }

    /// Drops the copy `copy` of `terminal`, off the UI thread, and takes the terminal's view
    /// to its bottom.
    fn drop_copy(&mut self, terminal: BufferId, copy: BufferId) {
        if let Some(buffer) = self.editor.remove_internal_buffer(copy) {
            self.freer.free(buffer);
        }
        let Some(hosted) = self.terminals.map.get_mut(terminal) else {
            return;
        };
        let looks = std::mem::take(&mut hosted.copy_looks);
        self.freer.free(looks.runs);
        if let Some(handle) = hosted.terminal.as_ref() {
            handle.scroll(oso_term::Scroll::Bottom);
        }
    }
}

/// One cursor at `point`, with the mark at `mark` and active, if there is one.
fn selections(point: usize, mark: Option<usize>) -> SelectionSet {
    let Some(mark) = mark else {
        return SelectionSet::new(point);
    };
    let selection = Selection {
        mark: Some(mark),
        ..Selection::at(point)
    };
    let mut set =
        SelectionSet::from_parts(vec![selection], 0).unwrap_or_else(|| SelectionSet::new(point));
    set.set_mark_active(MarkActive::Active);
    set
}

/// Withholds the copy `copy` from the agent channel unless agents may read its terminal and
/// its program reads no password, or when the terminal went.
fn follow_terminal_for_agents(editor: &mut Editor, terminal: BufferId, copy: BufferId) {
    let readable =
        (editor.buffer(terminal)).is_some_and(|buffer| buffer.agent_reads() && !buffer.is_secret());
    if let Some(buffer) = editor.buffer_mut(copy)
        && buffer.withheld_from_agents() == readable
    {
        buffer.set_withheld_from_agents(!readable);
    }
}

/// The copy as a buffer's text, with where its view, point and the mark start, as `at` asks:
/// point at the cursor while the cursor is among the `rows` the view shows from its top, else
/// at the top; the mark there too for [`CopyAt::Mark`]; for [`CopyAt::PreviousPrompt`], point
/// at the input of the last prompt before the cursor. A region asked with the copy is the
/// region, point at its end.
fn build(terminal: BufferId, copied: Copied, rows: usize, at: CopyAt) -> Built {
    let Copied {
        ask,
        text,
        view_top,
        cursor,
        cut,
        region,
        prompts,
        looks,
        columns,
        links,
    } = copied;
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    let offset = |place: Place| {
        let start = starts.get(place.line).copied().unwrap_or(text.len());
        (start + place.byte).min(text.len())
    };
    let top = offset(view_top);
    let prompts: Vec<usize> = prompts.into_iter().map(offset).collect();
    let shown = |place: &Place| place.line >= view_top.line && place.line < view_top.line + rows;
    let at_cursor = cursor.filter(shown).map_or(top, offset);
    let mut note = None;
    let (point, mark) = match (region, at) {
        (Some([start, end]), _) => (offset(end), Some(offset(start))),
        (None, CopyAt::Cursor | CopyAt::Search) => (at_cursor, None),
        (None, CopyAt::Mark) => (at_cursor, Some(at_cursor)),
        (None, CopyAt::PreviousPrompt) => {
            let from = cursor.map_or(text.len(), offset);
            match prompts.iter().rev().find(|&&input| input < from) {
                Some(&input) => (input, None),
                None => {
                    note = Some(if prompts.is_empty() {
                        "No prompt is marked here: the shell marks none (OSC 133)"
                    } else {
                        "No prompt before the cursor"
                    });
                    (at_cursor, None)
                }
            }
        }
        (None, CopyAt::NewestLink) => {
            let bottom = offset(Place {
                line: view_top.line + rows,
                byte: 0,
            });
            match links::newest_in(&links, top..bottom) {
                Some(start) => (start, None),
                None => {
                    note = Some("No link on the screen");
                    (at_cursor, None)
                }
            }
        }
    };
    let looks = look_runs(&text, &links::underlined(&looks, &links));
    let text = decode_all(text.as_bytes(), TabWidth::default()).compared_with(&Rope::new());
    Built {
        terminal,
        ask,
        text,
        top,
        point,
        mark,
        prompts,
        columns: usize::from(columns),
        looks,
        links,
        cut,
        note,
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::BufferId;
    use oso_core::editor::CopyAt;
    use oso_term::{Copied, Place};

    use super::{build, follow_terminal_for_agents};

    fn copied(text: &str, view_top: Place, cursor: Option<Place>) -> Copied {
        Copied {
            ask: 7,
            text: text.to_owned(),
            view_top,
            cursor,
            ..Copied::default()
        }
    }

    fn at(line: usize, byte: usize) -> Place {
        Place { line, byte }
    }

    fn id() -> BufferId {
        let mut editor = oso_core::editor::Editor::default();
        editor.add_internal_buffer("t", oso_core::buffer::Mode::Fundamental)
    }

    #[test]
    fn point_is_at_the_cursor_shown_and_else_at_the_views_top() {
        let text = "a\nbb\nccc\n$ x";
        let cursor = Some(Place { line: 3, byte: 2 });
        let built = build(id(), copied(text, at(1, 0), cursor), 3, CopyAt::Cursor);
        assert_eq!(
            (built.top, built.point, built.mark, built.ask),
            (2, 11, None, 7)
        );
        let scrolled_back = build(id(), copied(text, at(0, 0), cursor), 2, CopyAt::Cursor);
        assert_eq!((scrolled_back.top, scrolled_back.point), (0, 0));
    }

    #[test]
    fn places_past_the_text_come_back_to_its_end() {
        let built = build(id(), copied("ab", at(4, 9), None), 1, CopyAt::Cursor);
        assert_eq!((built.top, built.point), (2, 2));
    }

    /// `C-SPC` marks at the cursor; a drag's region is the region, point at its end.
    #[test]
    fn the_mark_goes_at_the_cursor_and_a_region_is_the_region() {
        let text = "one\ntwo\n$ x";
        let cursor = Some(at(2, 2));
        let marked = build(id(), copied(text, at(0, 0), cursor), 5, CopyAt::Mark);
        assert_eq!((marked.point, marked.mark), (10, Some(10)));
        let mut dragged = copied(text, at(0, 0), cursor);
        dragged.region = Some([at(0, 1), at(1, 2)]);
        let built = build(id(), dragged, 5, CopyAt::Cursor);
        assert_eq!((built.point, built.mark), (6, Some(1)));
    }

    /// The terminal's looks are the copy's runs, a line feed that ends a run apart, as its
    /// `C-c RET`: point on the newest link the view shows, its cells underlined; with none
    /// shown, at the cursor, and the echo area says so.
    #[test]
    fn the_newest_link_shown_takes_point_and_its_cells_are_underlined() {
        use oso_render::GridStyle;
        use std::sync::Arc;
        let text = "a old\nb new\nc\nd below";
        let mut linked = copied(text, at(0, 0), Some(at(2, 0)));
        linked.links = vec![
            (2..5, Arc::from("https://old/")),
            (8..11, Arc::from("https://new/")),
            (16..21, Arc::from("https://below/")),
        ];
        let built = build(id(), linked.clone(), 3, CopyAt::NewestLink);
        assert_eq!((built.point, built.note), (8, None));
        assert_eq!(built.links.len(), 3);
        let underlined: Vec<_> = (built.looks.iter())
            .filter(|run| run.look.style.contains(GridStyle::UNDERLINE))
            .map(|run| run.range())
            .collect();
        assert_eq!(underlined, [2..5, 8..11, 16..21]);
        linked.links.truncate(0);
        let none = build(id(), linked, 3, CopyAt::NewestLink);
        assert_eq!((none.point, none.note), (12, Some("No link on the screen")));
    }

    /// background goes on to the row's end.
    #[test]
    fn the_looks_are_the_copy_s_runs_and_a_line_s_end_goes_on() {
        use oso_render::{Face, GridColor};
        use oso_term::{Color, Look};
        let mut looked = copied("ab red\nbar\nx", at(0, 0), None);
        let red = Look {
            fg: Color::Indexed(1),
            ..Look::default()
        };
        let blue = Look {
            bg: Color::Indexed(4),
            ..Look::default()
        };
        looked.looks = vec![(3..6, red), (7..11, blue)];
        let built = build(id(), looked, 5, CopyAt::Cursor);
        let runs: Vec<_> = (built.looks.iter())
            .map(|run| (run.range(), run.to_end))
            .collect();
        assert_eq!(runs, [(3..6, false), (7..10, false), (10..11, true)]);
        let fg = built.looks[0].look.fg;
        assert_eq!(fg, GridColor::Face(Face::TerminalColor1));
        let plain = build(id(), copied("ab", at(0, 0), None), 5, CopyAt::Cursor);
        assert!(plain.looks.is_empty(), "none with no look");
    }

    /// `C-c M-p` in a terminal: point at the last prompt's input before the cursor, or at the
    /// cursor, said so, with none marked.
    #[test]
    fn the_previous_prompt_is_the_last_before_the_cursor() {
        let text = "$ ls\nout\n$ pwd\nout\n$ ";
        let mut prompting = copied(text, at(0, 0), Some(at(4, 1)));
        prompting.prompts = vec![at(0, 2), at(2, 2), at(4, 1)];
        let built = build(id(), prompting.clone(), 10, CopyAt::PreviousPrompt);
        assert_eq!((built.point, built.prompts.clone()), (11, vec![2, 11, 20]));
        assert_eq!(built.note, None);
        let mut none = prompting;
        none.prompts.clear();
        let built = build(id(), none, 10, CopyAt::PreviousPrompt);
        assert_eq!(built.point, 20);
        assert!(built.note.is_some_and(|note| note.contains("OSC 133")));
    }

    /// The copy follows its terminal for the agent channel: readable only while the person lets
    /// agents read the terminal and its program reads no password, and withheld once it goes.
    #[test]
    fn a_copy_follows_its_terminals_leave_to_read_and_its_password_prompt() {
        let mut editor = oso_core::editor::Editor::default();
        let terminal = editor.add_terminal_buffer("*terminal*");
        let copy =
            editor.add_internal_buffer("*terminal* (copy)", oso_core::buffer::Mode::TerminalCopy);
        let withheld =
            |editor: &oso_core::editor::Editor| editor.buffer(copy).unwrap().withheld_from_agents();
        follow_terminal_for_agents(&mut editor, terminal, copy);
        assert!(withheld(&editor), "agents may not read the terminal");
        editor.set_agent_reads(terminal, true);
        follow_terminal_for_agents(&mut editor, terminal, copy);
        assert!(!withheld(&editor), "allowed");
        editor.set_echo_off(terminal, true);
        follow_terminal_for_agents(&mut editor, terminal, copy);
        assert!(withheld(&editor), "its program reads a password");
        editor.set_echo_off(terminal, false);
        follow_terminal_for_agents(&mut editor, terminal, copy);
        assert!(!withheld(&editor), "the prompt is over");
        editor.set_agent_reads(terminal, false);
        follow_terminal_for_agents(&mut editor, terminal, copy);
        assert!(withheld(&editor), "taken back");
        editor.set_agent_reads(terminal, true);
        follow_terminal_for_agents(&mut editor, terminal, copy);
        editor.kill_buffer(terminal);
        follow_terminal_for_agents(&mut editor, terminal, copy);
        assert!(withheld(&editor), "the terminal went");
    }
}
