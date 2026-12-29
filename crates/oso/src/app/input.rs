//! Input: key presses and the mouse wheel, from the window to the editor. The mouse's buttons
//! are `terminals::mouse`'s.
//!
//! Must not depend on: the render pipeline, beyond the size of a cell, or loading
//! files. Input changes the editor and asks for a frame; what a key does is
//! decided by the keymaps.

#[cfg(target_os = "macos")]
use std::time::Duration;
use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::buffer::Mode;
use oso_core::key::{Key, KeyPress, NamedKey};
use oso_core::window::{WheelRemainder, WindowId};
use oso_platform::window::{Held, KeyInput, Position, Wheel};

use super::App;
use super::cards::point_grid;
use super::shell::Loop;
#[cfg(feature = "dev")]
use crate::dev;
use crate::keys;

/// Rows one notch of a mouse wheel scrolls.
pub(super) const WHEEL_ROWS: f64 = 3.0;

/// Columns one notch of a sideways wheel scrolls: about as far as the rows, since a
/// cell is about half as wide as it is high.
pub(super) const WHEEL_COLUMNS: f64 = 6.0;

/// How long after a question of oso's own opens keys are dropped, so that typing under way answers
/// nothing.
#[cfg(target_os = "macos")]
pub(super) const DEAF: Duration = Duration::from_millis(500);

/// Whether a key at `now` is dropped by the question opened at `opened`: in its first [`DEAF`],
/// or a held key's repeat.
#[cfg(target_os = "macos")]
pub(super) fn drops(opened: Instant, now: Instant, repeat: bool) -> bool {
    repeat || now.saturating_duration_since(opened) < DEAF
}

/// Wheel and trackpad scrolling not yet worth a whole row or column, and the window it is
/// for: a wheel over another window starts anew (ADR 0112).
#[derive(Default)]
pub(super) struct Wheeling {
    window: Option<WindowId>,
    remainder: WheelRemainder,
}

/// Whether `key` from the window must not reach the innermost prompt, `innermost`: a question,
/// or a prompt that completes, that a control socket request opened, among `remote`. `C-g`
/// still closes it.
#[cfg(feature = "dev")]
fn held_from_the_window(
    remote: &[oso_core::minibuffer::PromptId],
    innermost: Option<oso_core::minibuffer::PromptId>,
    key: KeyPress,
) -> bool {
    key != oso_core::keymap::CANCEL && innermost.is_some_and(|id| remote.contains(&id))
}

/// Whether `key` in a buffer of `mode`, or in a question, is an answer and not something to repeat.
/// Where a letter answers, holding it must not go on through the rows, and some answers delete; in
/// a native session's plan's edit a chord answers too, while `sequence` says one is under way, on
/// its request's line every key but those that move, and in a question's answer input `RET`, `TAB`
/// and a chord, a letter repeating as text: no repeat of one answers (ADR 0182). The app also drops
/// the repeats of a press this was true of, as an answer can move the window to a file, where the
/// same letter would type, and a held `y` must answer once (ADR 0072).
fn answers_once(mode: Mode, question: bool, sequence: bool, key: KeyPress) -> bool {
    let letter = key.text().is_some();
    (question && letter)
        || match mode {
            Mode::Request => {
                (letter && key.text() != Some(' '))
                    || key.key == Key::Named(NamedKey::Return)
                    || sequence
            }
            Mode::Plan => sequence,
            // A questions' float: a digit, `RET`, `SPC` and its chords pick, send or decline, and
            // `q` hides it (ADR 0310). The mark moves on.
            Mode::Questions => letter || key.key == Key::Named(NamedKey::Return) || sequence,
            mode => mode.shows_copies() && letter,
        }
}

/// The key held down, as far as its repeats go.
#[derive(Debug, Default)]
pub(super) struct HeldKey {
    pressed: Option<KeyPress>,
    /// It does nothing more until it is pressed again.
    once: Option<KeyPress>,
    /// The device's buffer the first press went to, if one: its repeats go nowhere else (ADR 0357,
    /// step 4).
    device: Option<BufferId>,
}

impl HeldKey {
    /// `key` was pressed, which answers `once` or repeats, and goes to `device` if it names one.
    fn pressed(&mut self, key: KeyPress, once: bool, device: Option<BufferId>) {
        self.pressed = Some(key);
        self.device = device;
        self.once = once.then_some(key);
    }

    /// Whether the repeat of `key`, which would answer `once` where it goes, or go to `device`, is
    /// dropped.
    fn drops(&self, key: KeyPress, once: bool, device: Option<BufferId>) -> bool {
        once || self.once == Some(key) || self.device != device
    }

    /// The key pressed last did what its chord asks: its repeats, which alone are text, do nothing.
    pub(super) fn chord_done(&mut self) {
        self.once = self.pressed;
    }

    /// oso moved point: the key held down is not meant for where point is now.
    pub(super) fn point_moved(&mut self) {
        self.once = self.pressed;
    }
}

impl App {
    /// Remembers the modifier keys held, as the window system reports them.
    pub(super) fn set_modifiers(&mut self, modifiers: Held) {
        self.modifiers = modifiers;
    }

    /// Turns a key event from the window into a key press, and handles it.
    pub(super) fn handle_key_event(&mut self, event_loop: &Loop<'_>, input: &KeyInput<'_>) {
        if let Some(key) = keys::from_event(input, self.modifiers) {
            // The CEF install's question, and a page's, drop what was typed as they opened
            // (ADR 0206, B7b, B4e).
            if self.install_question_drops(input.repeat) {
                return;
            }
            let mode = self.editor.current().1.mode();
            let question = self
                .editor
                .prompt()
                .is_some_and(|prompt| prompt.kind().is_question());
            let sequence = self.dispatcher.keys_in_progress();
            let sends = mode == Mode::Composer && self.dispatcher.sends_from_composer(key);
            let once = sends || answers_once(mode, question, sequence, key);
            let device = self.dispatcher.device_for(&self.editor, key);
            if input.repeat {
                if self.held_key.drops(key, once, device) {
                    return;
                }
            } else {
                self.held_key.pressed(key, once, device);
            }
            self.dispatcher.set_key_repeats(input.repeat);
            if self.note_key_for_agent(key) {
                return;
            }
            #[cfg(feature = "dev")]
            if self.asked_remotely(key) {
                return;
            }
            self.handle_key(event_loop, key);
        } else if let Some(text) = keys::typed_text(input, self.modifiers) {
            self.handle_text(event_loop, text);
        } else if !input.repeat {
            // A key with no Emacs name still shows in `view-lossage` (ADR 0150).
            self.dispatcher.note_unnamed_key(&self.editor);
        }
    }

    /// Whether the innermost prompt is a question a control socket request asked, which `key`
    /// from the window must not answer. It says so, and only `C-g` goes through (ADR 0072).
    #[cfg(feature = "dev")]
    fn asked_remotely(&mut self, key: KeyPress) -> bool {
        let innermost = self.editor.prompt().map(|prompt| prompt.id());
        if !held_from_the_window(&self.remote_questions, innermost, key) {
            return false;
        }
        self.editor
            .prompt_says("Asked over the control socket: answer there, or C-g");
        self.request_redraw();
        true
    }

    /// Handles one key press from the window, through the keymaps and the
    /// command registry. Keys from the dev control socket take the same
    /// path, through [`crate::dispatch::Dispatcher::handle_keys_with`].
    fn handle_key(&mut self, event_loop: &Loop<'_>, key: KeyPress) {
        self.key_after_composition();
        self.note_person_acted();
        let started = Instant::now();
        #[cfg(feature = "dev")]
        let mut watch = dev::SecretWatch::new(&self.editor);
        let effects = self.dispatcher.handle_key(&mut self.editor, key);
        // Before anything more is logged, for a key that brought a secret buffer into view.
        self.note_logging();
        log::trace!("key handled in {:?}", started.elapsed());
        #[cfg(feature = "dev")]
        self.timings.key_handled(
            started,
            dev::HandledKey {
                redraw: effects.redraw,
                withheld: watch.after_key(&self.editor),
            },
        );
        let redraw = effects.redraw;
        self.apply(event_loop, effects);
        self.key_frame(redraw);
    }

    /// Typing asked for a frame: it does not wait behind a frame that was not typing's (ADR
    /// 0258). Called before the loop waits, which is when the frame gate is asked.
    pub(super) fn key_frame(&self, redraw: bool) {
        if redraw && let Some(view) = &self.view {
            view.window.key_frame();
        }
    }

    /// Whether the question to install a CEF build, a page's question, or the one to lend a device,
    /// drops a key or text: in its first moments, or a held key's repeat (ADR 0206, steps B7b and
    /// B4e; ADR 0357, step 7).
    pub(super) fn install_question_drops(&self, repeat: bool) -> bool {
        #[cfg(target_os = "macos")]
        if self.device_question_drops(repeat) {
            return true;
        }
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        return self.browser_answer_dropped(repeat);
        #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
        {
            let _ = repeat;
            false
        }
    }

    /// Handles text from one key press that types several characters.
    fn handle_text(&mut self, event_loop: &Loop<'_>, text: &str) {
        self.person_typed();
        self.key_after_composition();
        if self.install_question_drops(false) {
            return;
        }
        self.note_person_acted();
        let started = Instant::now();
        #[cfg(feature = "dev")]
        let mut watch = dev::SecretWatch::new(&self.editor);
        let effects = self.dispatcher.insert_text(&mut self.editor, text);
        self.note_logging();
        #[cfg(feature = "dev")]
        self.timings.key_handled(
            started,
            dev::HandledKey {
                redraw: effects.redraw,
                withheld: watch.after_key(&self.editor),
            },
        );
        log::trace!("text handled in {:?}", started.elapsed());
        let redraw = effects.redraw;
        self.apply(event_loop, effects);
        self.key_frame(redraw);
    }

    /// Scrolls the view for the mouse wheel or the trackpad: of the window under the pointer
    /// `at`, without selecting it, or of the selected one where no window is (ADR 0112).
    /// Returns the window and whether its view moved, or `None` before the window opens.
    pub(super) fn handle_wheel(
        &mut self,
        delta: Wheel,
        at: Option<Position>,
    ) -> Option<(WindowId, bool)> {
        let turns = match delta {
            Wheel::Lines { x, y } => x != 0.0 || y != 0.0,
            Wheel::Pixels { x, y } => x != 0.0 || y != 0.0,
        };
        let view = self.view.as_ref()?;
        let grid = view.render_state.pixel_grid();
        // Through the window's own grid under cards (ADR 0298).
        let cell = at.and_then(|at| self.editor.frame().cell_at(grid, at.x, at.y));
        // Over a request's line, the transcript above it (ADR 0182).
        let window = self.wheel_over_request(self.editor.wheel_window(cell));
        // Positive deltas move the content down and right: the view moves the other
        // way.
        let (rows, columns) = match delta {
            Wheel::Lines { x, y } => (-f64::from(y) * WHEEL_ROWS, -f64::from(x) * WHEEL_COLUMNS),
            Wheel::Pixels { x, y } => {
                let metrics = view.render_state.cell_metrics();
                (
                    -y / f64::from(metrics.height).max(1.0),
                    -x / f64::from(metrics.width).max(1.0),
                )
            }
        };
        let wheeling = &mut self.wheel;
        if wheeling.window != Some(window) {
            *wheeling = Wheeling {
                window: Some(window),
                remainder: WheelRemainder::default(),
            };
        }
        let (rows, columns) = wheeling.remainder.add(rows, columns);
        // Over the completion popup, the wheel scrolls its rows; elsewhere it puts the popup's
        // preview in and closes it, and scrolls what is under the pointer (ADR 0269).
        if let Some(moved) = self.wheel_popup(rows, at, turns) {
            return Some((window, moved));
        }
        // Over a float that shows a buffer (ADR 0193) or a server's description at point
        // (ADR 0138), the wheel scrolls it, and elsewhere what is under the pointer.
        // A menu hides the float, and the wheel scrolls what is under it.
        let float = !self.dispatcher.menu_open() && over(self.editor.buffer_float_layout(), cell);
        // Over the floating terminal, the wheel goes to its terminal, as over a tiled one
        // (ADR 0202).
        if float && let Some((shown, _)) = self.float_shown() {
            self.wheel_terminal(shown, (rows, columns), at);
            return Some((shown, false));
        }
        // Over the picture viewer, it scrolls its picture, and with Control zooms it (ADR 0325).
        let viewer = (
            self.editor.current().0.id(),
            self.editor.current().1.is_image(),
        );
        if float && viewer.1 && self.wheel_picture(viewer.0, rows, columns) {
            return Some((viewer.0, false));
        }
        if let Some(moved) = self.wheel_float(float, rows, grid, at) {
            return Some((window, moved));
        }
        // Elsewhere it scrolls the view, which the description goes with.
        if self.editor.hover().is_some() {
            self.editor.close_hover();
            self.request_redraw();
        }
        // Over a terminal, the wheel scrolls its scrollback, on its thread (ADR 0120).
        if self.wheel_terminal(window, (rows, columns), at) {
            return Some((window, false));
        }
        // Over a device, it is a finger that drags (ADR 0357, step 3).
        #[cfg(target_os = "macos")]
        if self.wheel_device(window, delta, at) {
            return Some((window, false));
        }
        // Over a picture, the wheel scrolls it, and with Control zooms it (ADR 0231).
        if self.wheel_picture(window, rows, columns) {
            return Some((window, false));
        }
        if crate::dispatch::holds_input(&self.editor) {
            match self
                .held_wheel
                .iter_mut()
                .find(|(held, ..)| *held == window)
            {
                Some((_, held_rows, held_columns)) => {
                    *held_rows = held_rows.saturating_add(rows);
                    *held_columns = held_columns.saturating_add(columns);
                }
                None => self.held_wheel.push((window, rows, columns)),
            }
            return Some((window, false));
        }
        let moved_rows = rows != 0 && self.editor.scroll_view(window, rows);
        let moved_columns = columns != 0 && self.editor.scroll_view_sideways(window, columns);
        let moved = moved_rows || moved_columns;
        if moved {
            self.note_person_acted();
            self.request_redraw();
        }
        Some((window, moved))
    }
}

impl App {
    /// The wheel turned `rows` over the buffer float, if `float`, or over the description at
    /// point, either of which it scrolls: whether its view moved. `None` over neither.
    fn wheel_float(
        &mut self,
        float: bool,
        rows: isize,
        grid: oso_core::frame::PixelGrid,
        at: Option<Position>,
    ) -> Option<bool> {
        let hover = (self.editor.hover_layout(), point_grid(&self.editor, grid));
        if !float && !over_shifted(hover.0, hover.1, at) {
            return None;
        }
        let moved = rows != 0
            && if float {
                self.editor.scroll_buffer_float(rows)
            } else {
                self.editor.scroll_hover(rows)
            };
        if moved {
            self.request_redraw();
        }
        Some(moved)
    }

    /// Scrolls the picture or the PDF's page `window` shows by `rows` and `columns`, or with
    /// Control held zooms it a step, in for a turn up and out for a turn down, as Emacs's
    /// `C-<wheel-up>` and `C-<wheel-down>` do. False where it shows neither.
    fn wheel_picture(&mut self, window: WindowId, rows: isize, columns: isize) -> bool {
        use oso_core::editor::ImageRequest;
        let Some(buffer) = self
            .editor
            .windows()
            .find(|shown| shown.id() == window)
            .map(oso_core::window::Window::buffer)
        else {
            return false;
        };
        let Some(pdf) = self
            .editor
            .buffer(buffer)
            .and_then(|shown| (shown.is_image() || shown.is_pdf()).then(|| shown.is_pdf()))
        else {
            return false;
        };
        let control = self.modifiers.contains(Held::CONTROL);
        for change in wheel_changes(pdf, control, (rows, columns)) {
            self.editor.request_image(ImageRequest {
                window,
                buffer,
                change,
            });
        }
        self.sync_images();
        true
    }
}

/// What the wheel turned by `rows` and `columns` asks of a picture, or of a PDF's page if
/// `pdf`, with Control held if `control`: a zoom step, or a scroll. A PDF's page scrolls by
/// lines on to the next page or back to the one before at its edge, as `C-n` and `C-p` do,
/// saying nothing past the first or the last (ADR 0231, step 5c), and sideways within the
/// page.
fn wheel_changes(
    pdf: bool,
    control: bool,
    (rows, columns): (isize, isize),
) -> Vec<oso_core::editor::ImageChange> {
    use oso_core::editor::{ImageChange, ImageScroll, PdfChange};
    let lines = |count: isize| i64::try_from(count).unwrap_or_default();
    let zoom = |by: f64| {
        if pdf {
            ImageChange::Pdf(PdfChange::Zoom(by))
        } else {
            ImageChange::Zoom(by)
        }
    };
    if control {
        return match rows.signum() {
            -1 => vec![zoom(1.2)],
            1 => vec![zoom(0.8)],
            _ => Vec::new(),
        };
    }
    let down = (rows != 0).then(|| {
        if pdf {
            ImageChange::Pdf(PdfChange::LineOrPage(lines(rows)))
        } else {
            ImageChange::Scroll(ImageScroll::Lines(lines(rows)))
        }
    });
    let across = (columns != 0).then(|| {
        let by = ImageScroll::Columns(lines(columns));
        if pdf {
            ImageChange::Pdf(PdfChange::Scroll(by))
        } else {
            ImageChange::Scroll(by)
        }
    });
    [down, across].into_iter().flatten().collect()
}

/// Whether `cell`, a row and a column, is in the float `regions` lay out, while one shows.
/// [`over`] for a float at point, which is drawn its shift below its cells (ADR 0246): whether
/// the pointer `at` is over it.
pub(in crate::app) fn over_shifted(
    regions: Option<oso_core::frame::FloatRegions>,
    grid: oso_core::frame::PixelGrid,
    at: Option<Position>,
) -> bool {
    let shifted = regions.map(|regions| grid.moved(regions.shift as f32));
    let cell = (shifted.zip(at)).and_then(|(grid, at)| grid.cell_at(at.x, at.y));
    over(regions, cell)
}

pub(in crate::app) fn over(
    regions: Option<oso_core::frame::FloatRegions>,
    cell: Option<(usize, usize)>,
) -> bool {
    regions.zip(cell).is_some_and(|(regions, (row, column))| {
        let cells = regions.outer;
        (cells.row..cells.row + cells.rows).contains(&row)
            && (cells.column..cells.column + cells.columns).contains(&column)
    })
}

#[cfg(test)]
mod tests {
    use super::{answers_once, wheel_changes};
    use oso_core::buffer::Mode;
    use oso_core::editor::{ImageChange, ImageScroll, PdfChange};
    use oso_core::key::KeySequence;

    #[test]
    fn the_wheel_scrolls_a_pdf_s_pages_as_c_n_does_and_sideways_within_one() {
        assert_eq!(
            wheel_changes(true, false, (3, -2)),
            [
                ImageChange::Pdf(PdfChange::LineOrPage(3)),
                ImageChange::Pdf(PdfChange::Scroll(ImageScroll::Columns(-2))),
            ]
        );
        assert_eq!(
            wheel_changes(true, false, (-1, 0)),
            [ImageChange::Pdf(PdfChange::LineOrPage(-1))]
        );
        assert!(wheel_changes(true, false, (0, 0)).is_empty());
        // With Control, a step in for a turn up, out for a turn down, as for a picture.
        assert_eq!(
            wheel_changes(true, true, (-4, 0)),
            [ImageChange::Pdf(PdfChange::Zoom(1.2))]
        );
        assert_eq!(
            wheel_changes(true, true, (2, 5)),
            [ImageChange::Pdf(PdfChange::Zoom(0.8))]
        );
        // A picture's, as before.
        assert_eq!(
            wheel_changes(false, false, (3, -2)),
            [
                ImageChange::Scroll(ImageScroll::Lines(3)),
                ImageChange::Scroll(ImageScroll::Columns(-2)),
            ]
        );
        assert_eq!(
            wheel_changes(false, true, (-1, 0)),
            [ImageChange::Zoom(1.2)]
        );
    }

    fn key(name: &str) -> oso_core::key::KeyPress {
        let keys: KeySequence = name.parse().unwrap();
        keys.0[0]
    }

    #[cfg(feature = "dev")]
    #[test]
    fn a_question_the_socket_asked_takes_only_c_g_from_the_window() {
        use super::held_from_the_window;
        let mut editor = oso_core::editor::Editor::default();
        let asked = editor.ask("Exit?", "keyboard-quit").unwrap();
        let mine = editor.ask("Again?", "keyboard-quit").unwrap();
        assert!(held_from_the_window(&[asked], Some(asked), key("y")));
        assert!(held_from_the_window(&[asked], Some(asked), key("n")));
        assert!(!held_from_the_window(&[asked], Some(asked), key("C-g")));
        assert!(
            !held_from_the_window(&[asked], Some(mine), key("y")),
            "asked by a key"
        );
        assert!(!held_from_the_window(&[asked], None, key("y")));
    }

    #[test]
    fn a_held_answer_answers_once_and_what_moves_or_edits_repeats() {
        let once = [
            (Mode::CopyList, false, false, "d"),
            (Mode::CopyView, false, false, "r"),
            // A questions' float: a digit picks, `RET` and `SPC` take, a chord sends or declines.
            (Mode::Questions, false, false, "3"),
            (Mode::Questions, false, false, "RET"),
            (Mode::Questions, false, false, "SPC"),
            (Mode::Questions, false, false, "q"),
            (Mode::Questions, false, true, "C-c"),
            // A request's line's, its chord and an argument's key among them.
            (Mode::Request, false, false, "y"),
            (Mode::Request, false, false, "n"),
            (Mode::Request, false, false, "N"),
            // A plan's own (ADR 0353).
            (Mode::Request, false, false, "a"),
            (Mode::Request, false, false, "A"),
            (Mode::Request, false, false, "e"),
            (Mode::Request, false, false, "RET"),
            (Mode::Request, false, false, "S-RET"),
            (Mode::Request, false, true, "C-k"),
            (Mode::Request, false, true, "C-u"),
            // In a plan's edit, what comes in a chord.
            (Mode::Plan, false, true, "C-c"),
            (Mode::Plan, false, true, "C-A"),
            // A question.
            (Mode::Fundamental, true, false, "y"),
            (Mode::Plan, true, false, "y"),
        ];
        for (mode, question, sequence, name) in once {
            assert!(
                answers_once(mode, question, sequence, key(name)),
                "{mode:?} {name}"
            );
        }
        let repeats = [
            (Mode::CopyList, false, false, "C-n"),
            (Mode::CopyList, false, false, "<down>"),
            (Mode::Request, false, false, "SPC"),
            (Mode::Request, false, false, "DEL"),
            (Mode::Request, false, false, "C-v"),
            // Its mark moves, and it scrolls.
            (Mode::Questions, false, false, "C-n"),
            (Mode::Questions, false, false, "<up>"),
            (Mode::Questions, false, false, "M-n"),
            (Mode::Questions, false, false, "C-v"),
            (Mode::Plan, false, false, "x"),
            (Mode::Plan, false, false, "RET"),
            (Mode::Plan, false, false, "C-k"),
            (Mode::Plan, false, false, "DEL"),
            (Mode::Fundamental, false, false, "d"),
            (Mode::Fundamental, false, true, "C-c"),
        ];
        for (mode, question, sequence, name) in repeats {
            assert!(
                !answers_once(mode, question, sequence, key(name)),
                "{mode:?} {name}"
            );
        }
    }

    /// A held `DEL` neither scrolls the line point went to, nor deletes a draft it came back to.
    #[test]
    fn a_held_key_does_nothing_where_oso_moved_point() {
        use super::HeldKey;
        let mut held = HeldKey::default();
        held.pressed(key("DEL"), false, None);
        assert!(!held.drops(key("DEL"), false, None), "it repeats");
        held.point_moved();
        assert!(held.drops(key("DEL"), false, None));
        assert!(!held.drops(key("C-f"), false, None), "another one");
        held.pressed(key("DEL"), false, None);
        assert!(!held.drops(key("DEL"), false, None), "pressed again");
        held.pressed(key("y"), true, None);
        assert!(held.drops(key("y"), false, None), "it answered");
        // One that did nothing as point came, wherever point goes then.
        held.pressed(key("RET"), true, None);
        held.point_moved();
        assert!(held.drops(key("RET"), false, None));
        // `A` on a space's row of `*Spaces*`: held, it closes that space and no other.
        held.pressed(key("A"), false, None);
        held.point_moved();
        assert!(held.drops(key("A"), false, None));
        // `C-c y` in a composer, held: no `y` goes into the draft, until it is pressed again.
        held.pressed(key("y"), false, None);
        held.chord_done();
        assert!(held.drops(key("y"), false, None));
        held.pressed(key("y"), false, None);
        assert!(!held.drops(key("y"), false, None));
    }

    /// `RET` that sends from a composer sends once however long it is held, also when it was
    /// pressed in a prompt that put a command there; a line break repeats (ADR 0340).
    #[test]
    fn a_held_ret_that_sends_sends_once() {
        use super::HeldKey;
        let mut dispatcher = crate::dispatch::Dispatcher::new();
        assert!(!dispatcher.sends_from_composer(key("RET")));
        dispatcher.set_ret_sends(true);
        assert!(!dispatcher.sends_from_composer(key("S-RET")));
        assert!(!dispatcher.sends_from_composer(key("C-c")));
        let sends = dispatcher.sends_from_composer(key("RET"));
        assert!(sends);
        let mut held = HeldKey::default();
        held.pressed(key("RET"), sends, None);
        assert!(held.drops(key("RET"), sends, None));
        // Pressed in a prompt, where it repeats, and held as the composer comes back.
        held.pressed(key("RET"), false, None);
        assert!(!held.drops(key("RET"), false, None));
        assert!(held.drops(key("RET"), sends, None));
    }

    #[test]
    fn a_chord_in_a_plans_edit_is_answered_by_keys_pressed() {
        use oso_core::buffer::Buffer;
        use oso_core::editor::Editor;
        let mut plan = Buffer::from_text("*plan: s*", "Do it\n");
        assert!(plan.set_mode(Mode::Plan));
        let mut editor = Editor::with_buffer(plan);
        let mut dispatcher = crate::dispatch::Dispatcher::new();
        dispatcher.handle_key(&mut editor, key("C-c"));
        let sequence = dispatcher.keys_in_progress();
        assert!(answers_once(Mode::Plan, false, sequence, key("C-c")));
        // Pressed, it ends the chord.
        dispatcher.handle_key(&mut editor, key("C-c"));
        let asked = editor.take_session_requests();
        assert_eq!(asked.len(), 1, "{asked:?}");
    }
}
