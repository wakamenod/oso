//! Spaces on and off in the app (ADR 0194): `spaces-mode`'s switch carried out, `*Spaces*`
//! hidden as spaces go off and shown again as they come on, and spaces off from oso's start
//! when `[spaces] enabled = false` says so. The sides' trees are kept by
//! [`Spaces`](crate::sessions::spaces::Spaces).
//!
//! Must not depend on: how a frame is drawn, or key presses.

use crate::app::App;
use crate::app::sessions::spaces::scratch;
use crate::sessions::spaces::Refused;

/// What a refused switch says.
const PROMPT_OPEN: &str = "Close the prompt first";

/// What the switch says as it turns spaces on, and off.
const SPACES_ON: &str = "Spaces on";
const SPACES_TURNED_OFF: &str = "Spaces off; C-c t s turns them on";

/// What `*Spaces*` was as spaces went off, for when they come on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::app::sessions::watch) struct PaneLeft {
    /// It was shown in the side window.
    shown: bool,
    /// The side window was selected.
    selected: bool,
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

    /// The spaces side leaves the frame as a space switch leaves a space, and `*Spaces*` with
    /// it, which an oso that hid it does not count as hidden by the person.
    fn turn_spaces_off(&mut self) -> Result<(), Refused> {
        if self.editor.prompt().is_some() {
            return Err(Refused);
        }
        let shown = self.sessions_list_shown();
        let selected = shown && self.editor.side_window() == Some(self.editor.window().id());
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
        self.watch.view.left = PaneLeft { shown, selected };
        Ok(())
    }

    /// The spaces side comes back, and `*Spaces*` with it as it was, unless the person hid it.
    fn turn_spaces_on(&mut self) -> Result<(), Refused> {
        let scratch = scratch(&mut self.editor);
        self.watch.spaces.turn_on(&mut self.editor, scratch)?;
        let left = std::mem::take(&mut self.watch.view.left);
        if left.shown && !self.watch.view.hidden {
            self.show_sessions_side();
            if left.selected
                && let Some(side) = self.editor.side_window()
            {
                self.editor.select_window(side);
            }
        }
        Ok(())
    }
}
