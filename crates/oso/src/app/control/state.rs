//! The result of `get-state` on the UI thread, in dev builds (ADR 0023): the editor's state as
//! `dev::get_state` reads it, with what only the app knows, such as what it told the OS of the
//! input method, the pixel grid and where the cursor and the floats at its row are on it
//! (ADR 0246).
//!
//! Must not depend on: sockets or threads.

use serde_json::json;

use crate::app::App;
use crate::dev;

impl App {
    /// The result of `get-state`, with what the app has told the OS of the input method.
    pub(super) fn get_state(&self) -> serde_json::Value {
        let surface = self.view.as_ref().map(|v| v.render_state.surface_size());
        let mut state = dev::get_state(&self.editor, self.dispatcher.pending(), surface);
        let facts = dev::ImeFacts {
            wanted: self.ime_wanted(),
            allowed: self.ime_allowed(),
            area: self.ime_area(),
        };
        state["ime"] = dev::ime_state(&self.editor, &facts);
        // Only that some came, never what or how much.
        state["window_input"] = json!(self.window_input);
        state["clipboard"] = json!({ "waiting": self.dispatcher.waits_for_clipboard() });
        let base = self.view.as_ref().map(|v| v.render_state.pixel_grid());
        // Under cards, the selected window's own grid, which flows click its cells by (ADR 0298).
        let text = self.editor.tiled_regions().text;
        let selected = (self.editor.tiled().0.id(), text);
        let grid = base.map(|grid| crate::app::cards::text_grid(&self.editor, grid, selected));
        state["grid"] = dev::grid_state(grid);
        // Logical pixels to physical ones, for flows that size in logical pixels, as inline
        // images are (ADR 0246, PR 8).
        state["scale"] = json!(self.view.as_ref().map(|v| v.window.scale_factor()));
        // The presented frames' background alpha, which a plain screenshot does not show: it
        // draws opaque, unless asked `as_presented` (ADR 0260). In thousandths, as an f32 widened reads 0.6000000238.
        let alpha = (self.view.as_ref()).map(|v| v.render_state.background_alpha());
        state["background_alpha"] =
            json!(alpha.map(|alpha| (f64::from(alpha) * 1000.0).round() / 1000.0));
        // Where the cursor and the floats at its row are in pixels (ADR 0246).
        let floats = base.map(|grid| crate::app::cards::point_grid(&self.editor, grid));
        dev::add_pixels(&self.editor, floats, &mut state);
        // A menu hides a buffer float (ADR 0193).
        if self.dispatcher.menu_open() && !state["float"].is_null() {
            state["float"]["shown"] = json!(false);
        }
        // Where the window shows the resize pointer, which a screenshot does not (ADR 0298).
        state["pointer_areas"] = self.pointer_areas_state();
        // How each picture shows, which only the app's views know, as agents read it (ADR 0231).
        self.images.add_to_state(&self.editor, &mut state);
        // What the host hides until it is set up (ADR 0191).
        state["hidden_commands"] = json!(&self.editor.hidden_commands()[..]);
        // Whether enghi's lists are on their way, in which no change is taken: never what they hold (ADR 0193).
        state["enghi"] = json!({ "loading": self.enghi_lists_loading() });
        // An `M-v` held while a dictation's text is due (ADR 0175).
        state["paste_held"] = json!(self.dispatcher.checks_paste());
        // The dictation fixes under way (ADR 0175, step 2), and the dictations watched (step 3).
        state["dictation"] = json!({
            "fixes": self.dictation_fixes(),
            "watches": self.dictation_watches(),
        });
        state["agent_question"] = self.agent_question_state();
        state["answering"] = json!({
            "plan_takes_answer": self.plan_takes_answer(),
            "question_takes_answer": (self.plan_question_takes_answer())
                .or_else(|| self.unread_question_takes_answer())
                .or_else(|| self.remote_question_takes_answer()),
        });
        self.add_said(&mut state);
        // A call that waits (ADR 0182), and whether a call's questions' float sends (ADR 0310).
        state["request"] = json!(self.request_state());
        state["answering"]["takes_send"] = state["request"]["takes_send"].clone();
        // The menu open, as the channel's state names it (ADR 0117).
        state["menu"] = json!(self.dispatcher.menu_name());
        // Each terminal, for end-to-end flows (ADR 0120). The dev socket trusts the same user
        // (ADR 0044); the agent channel reads none of this.
        state["terminals"] = self.terminals_state();
        // Agent sessions' states, the list and the attention asked for (ADR 0121 step 3).
        state["sessions"] = self.sessions_state();
        // The steps of the last live resize and the frames drawn for them (ADR 0077): numbers
        // only, null on winit.
        let resize = self
            .view
            .as_ref()
            .and_then(|view| view.window.live_resize());
        state["live_resize"] = resize.map_or(
            serde_json::Value::Null,
            |(steps, frames)| json!({ "steps": steps, "frames": frames }),
        );
        // Whether the view gives the input method a context, which it does only while the IME
        // is on (ADR 0070), and whether AppKit's current context is it; null on winit.
        let context = self
            .view
            .as_ref()
            .and_then(|view| view.window.input_context());
        state["ime"]["input_context"] =
            context.map_or(serde_json::Value::Null, |(given, _)| given.into());
        state["ime"]["current_input_context"] =
            context.map_or(serde_json::Value::Null, |(_, current)| current.into());
        // How much of the cursor's line the window holds for the input method, never its
        // text, and none where none is given or while a buffer that may hold secrets is shown,
        // as `area` is withheld (ADR 0044, ADR 0070).
        let extent = (self.view.as_ref())
            .and_then(|view| view.window.ime_excerpt_extent())
            .filter(|_| !self.editor.shows_secret());
        state["ime"]["excerpt"] = extent.map_or(
            serde_json::Value::Null,
            |(len, cursor)| json!({ "len": len, "cursor": cursor }),
        );
        // Whether secure input is wanted, held by oso, and on for any process in the system
        // (ADR 0073): nothing a process of the same user cannot read already (ADR 0044).
        let secure = self
            .view
            .as_ref()
            .and_then(|view| view.window.secure_input());
        state["secure_input"] = secure.map_or(
            serde_json::Value::Null,
            |(wanted, held, system)| json!({ "wanted": wanted, "held": held, "system_any": system }),
        );
        state
    }

    /// Whether the agent's open question takes an answer yet, and how many wait for the person to
    /// go to them (ADR 0315), for flows that answer them.
    fn agent_question_state(&self) -> serde_json::Value {
        let waits = self.editor.waiting_prompts().len();
        json!({ "takes_answer": self.agent_question_takes_answer(), "waits": waits })
    }

    /// Adds the footer shown and the composer of the selected window's session to `state`,
    /// withheld as the modelines are (ADR 0170, ADR 0308).
    fn add_said(&self, state: &mut serde_json::Value) {
        // The footer shown, withheld as the modelines are (ADR 0170).
        if state["modeline"].is_string() {
            let natives = &self.hosting.natives;
            state["footer"] = json!(crate::app::draw::footer_said(&self.editor, natives));
            // The composer of the selected window's session (ADR 0305, ADR 0308).
            state["composer"] = crate::app::draw::composer_said(&self.editor, natives);
        }
    }
}
