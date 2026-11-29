//! Spaces on and off in the app (ADR 0194): `spaces-mode`'s switch carried out, `*Spaces*`
//! hidden as spaces go off and shown again as they come on, and spaces off from oso's start
//! when `[spaces] enabled = false` says so, or as a restart's state carries them. The sides' trees are kept by
//! [`Spaces`](crate::sessions::spaces::Spaces).
//!
//! Must not depend on: how a frame is drawn, or key presses.

use oso_core::selection::SelectionSet;
use oso_core::window::Scroll;

use crate::app::App;
use crate::app::sessions::spaces::scratch;
use crate::sessions::spaces::Refused;

/// What a refused switch says.
const PROMPT_OPEN: &str = "Close the prompt first";

/// What the switch says as it turns spaces on, and off.
const SPACES_ON: &str = "Spaces on";
const SPACES_TURNED_OFF: &str = "Spaces off; C-c t s turns them on";

/// What `*Spaces*` was as spaces went off, for when they come on.
#[derive(Clone, Debug, Default)]
pub(in crate::app::sessions::watch) struct PaneLeft {
    /// It was shown in the side window.
    shown: bool,
    /// The side window was selected.
    selected: bool,
    /// The side window's point and scroll: a window shown again starts at the top, and a
    /// pane whose text did not change meanwhile is not rendered again to move it.
    positions: Option<(SelectionSet, Scroll)>,
}

impl App {
    /// `spaces-mode`: spaces on (`Some(true)`), off (`Some(false)`), or the other way (`None`),
    /// at once. Refused while a prompt is open.
    pub(in crate::app) fn set_spaces(&mut self, on: Option<bool>) {
        let was = !self.watch.spaces.is_off();
        let on = on.unwrap_or(!was);
        if on != was {
            let switched = if on {
                self.turn_spaces_on()
            } else {
                self.turn_spaces_off()
            };
            if switched == Err(Refused) {
                return self.editor.message(PROMPT_OPEN);
            }
            self.editor.set_spaces_on(on);
            // The modeline names the space in front, or none, and a space is adopted where
            // none was in front.
            self.sessions_touched();
            self.request_redraw();
        }
        self.editor
            .message(if on { SPACES_ON } else { SPACES_TURNED_OFF });
    }

    /// Spaces off from oso's start, as `[spaces] enabled = false` says: the frame's tree as it
    /// is becomes the plain side's, and `*Spaces*` goes.
    pub(in crate::app) fn start_spaces_off(&mut self) {
        if self.watch.spaces.is_off() {
            return;
        }
        if self.sessions_list_shown() {
            self.watch.view.shown = false;
            self.editor.hide_side_window();
        }
        self.watch.spaces.start_off();
        self.editor.set_spaces_on(false);
        self.sessions_touched();
    }

    /// Spaces as a restart's state carries them, which win over the configuration's start
    /// (ADR 0194): off as [`App::start_spaces_off`] turns them off, or on again where the
    /// launch's look turned them off before the state came.
    pub(in crate::app) fn take_carried_spaces(&mut self, off: bool) {
        if off {
            self.start_spaces_off();
        } else if self.watch.spaces.is_off() {
            self.watch.spaces.start_on();
            self.watch.view.left = PaneLeft::default();
            self.editor.set_spaces_on(true);
            self.sessions_touched();
        }
    }

    /// The spaces side leaves the frame as a space switch leaves a space, and `*Spaces*` with
    /// it, which an oso that hid it does not count as hidden by the person.
    fn turn_spaces_off(&mut self) -> Result<(), Refused> {
        if self.editor.prompt().is_some() {
            return Err(Refused);
        }
        let shown = self.sessions_list_shown();
        let side = self.editor.side_window().filter(|_| shown);
        let selected = side.is_some() && side == Some(self.editor.window().id());
        let positions = side
            .and_then(|side| self.editor.window_by_id(side))
            .map(|window| (window.selections.clone(), window.scroll()));
        // The review layout leaving the frame keeps its state (ADR 0184), and the space in
        // front what it showed last.
        self.keep_review_layout_state();
        self.note_space_left();
        if shown {
            self.watch.view.shown = false;
            self.editor.hide_side_window();
        }
        let scratch = scratch(&mut self.editor);
        if let Err(refused) = self.watch.spaces.turn_off(&mut self.editor, scratch) {
            if shown {
                self.show_sessions_side();
            }
            return Err(refused);
        }
        self.watch.view.left = PaneLeft {
            shown,
            selected,
            positions,
        };
        Ok(())
    }

    /// The spaces side comes back, and `*Spaces*` with it as it was, unless the person hid it.
    fn turn_spaces_on(&mut self) -> Result<(), Refused> {
        let scratch = scratch(&mut self.editor);
        self.watch.spaces.turn_on(&mut self.editor, scratch)?;
        let left = std::mem::take(&mut self.watch.view.left);
        if left.shown && !self.watch.view.hidden {
            self.show_sessions_side();
            if let Some(side) = self.editor.side_window() {
                if let Some((selections, scroll)) = left.positions {
                    self.editor.restore_positions_in(side, selections, scroll);
                }
                if left.selected {
                    self.editor.select_window(side);
                }
            }
        }
        Ok(())
    }
}
