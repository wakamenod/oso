//! Answering control socket requests on the UI thread, in dev builds
//! (ADR 0023, ADR 0044, ADR 0047).
//!
//! Must not depend on: sockets or threads, which stay behind `UiRequest`.
//! Plain functions of the editor state do not belong here either; this holds
//! what needs the window, the loads or the dispatcher.

use std::path::PathBuf;
use std::time::Instant;

use serde_json::json;

use oso_core::editor::Editor;
use oso_core::minibuffer::PromptId;

use super::App;
use super::draw::with_frame;
use super::sessions::Typing;
use super::shell::Loop;
use crate::dev;
use oso_platform::window::{Held, ImeEvent, InputSource, Mouse, MouseAction, Position, Wheel};

impl App {
    /// Answers a control socket request on the UI thread.
    pub(super) fn handle_control(&mut self, event_loop: &Loop<'_>, request: dev::UiRequest) {
        let dev::UiRequest {
            op,
            received,
            reply,
            passed,
        } = request;
        // `exit` only sets a flag, and the loop still delivers what is queued. An
        // edit run now would be confirmed and then lost with the process.
        if self.is_leaving(event_loop) {
            let _ = reply.send(Err("the editor is shutting down".into()));
            return;
        }
        self.drop_stale_texts();
        let newest = self.editor.prompts().last().map(|prompt| prompt.id());
        self.dispatcher.set_input_from_socket(true);
        let result = self.answer_control(event_loop, op, received, reply, passed);
        self.dispatcher.set_input_from_socket(false);
        if let Some((reply, result)) = result {
            self.note_remote_questions(newest);
            let _ = reply.send(result);
        }
    }

    /// Does what a request asks, and returns its reply unless one has gone or will go
    /// from elsewhere.
    fn answer_control(
        &mut self,
        event_loop: &Loop<'_>,
        op: dev::UiOp,
        received: Instant,
        reply: std::sync::mpsc::Sender<dev::Reply>,
        passed: dev::Passed,
    ) -> Option<(std::sync::mpsc::Sender<dev::Reply>, dev::Reply)> {
        let result = match op {
            // Keys from the dev socket stand in for the person's (ADR 0085).
            dev::UiOp::SendKeys(keys) if let Some(why) = self.agent_holds_keys(&keys) => {
                Err(why.into())
            }
            dev::UiOp::SendKeys(keys) => {
                if self.dev_keys_dropped(&keys) {
                    return Some((reply, Ok(json!({ "keys": 0 }))));
                }
                self.note_person_acted();
                let count = keys.len();
                let started = Instant::now();
                // A key on its own may answer a card from the composer (ADR 0180).
                let answers = matches!(keys[..], [key] if self.composer_key_answers(key));
                self.dispatcher.set_key_answers_card(answers);
                let timings = &mut self.timings;
                let log_gate = &self.log_gate;
                let mut watch = dev::SecretWatch::new(&self.editor);
                let effects =
                    self.dispatcher
                        .handle_keys_with(&mut self.editor, keys, |editor, effects| {
                            let withheld = watch.after_key(editor);
                            // So that what the keys after it log, until the batch ends, is held too.
                            log_gate.note(withheld);
                            let key = dev::HandledKey {
                                redraw: effects.redraw,
                                withheld,
                            };
                            timings.key_handled(received, key);
                        });
                self.dispatcher.take_key_answered_card();
                log::trace!("key handled in {:?}", started.elapsed());
                self.apply(event_loop, effects);
                Ok(json!({ "keys": count }))
            }
            dev::UiOp::OpenFile(path) => self.open_file(path),
            dev::UiOp::TakeTimings => Ok(self.take_timings()),
            dev::UiOp::GetState => Ok(self.get_state()),
            dev::UiOp::GetText { start_row, rows } => {
                // Only the check happens here; a background thread copies
                // the text and replies.
                match dev::get_text(&self.editor, start_row, rows) {
                    Ok(job) => {
                        job.spawn(reply);
                        return None;
                    }
                    Err(message) => Err(message),
                }
            }
            dev::UiOp::RunCommand { name, arg } => {
                let (effects, result) = self.dispatcher.run_command(&mut self.editor, &name, arg);
                self.note_logging();
                self.apply(event_loop, effects);
                result.map(|()| json!({ "command": name }))
            }
            op @ (dev::UiOp::ShowBuffer(_) | dev::UiOp::Fold { .. } | dev::UiOp::Unfold { .. }) => {
                self.dev_show(op)
            }
            op @ dev::UiOp::SetBlocks { .. } => self.dev_show(op),
            dev::UiOp::Screenshot => {
                self.take_screenshot(reply);
                return None;
            }
            dev::UiOp::DevMessage(text) => self.dev_message(text),
            dev::UiOp::Panic | dev::UiOp::EndUnasked => self.end_for_a_test(event_loop, &op),
            dev::UiOp::Ime(report) => self.report_ime(event_loop, report, received),
            dev::UiOp::Clipboard(op) => self.memory_clipboard(op),
            dev::UiOp::Wheel { delta, at } => self.dev_wheel(delta, at),
            dev::UiOp::Mouse { action, at, shift } => self.dev_mouse(action, at, shift),
            dev::UiOp::Focus(focused) => Ok(self.dev_focus(focused)),
            dev::UiOp::WindowFocus => {
                self.terminals.focused = true;
                self.note_window_in_front(true);
                self.window_gained_focus();
                Ok(json!({ "focused": true }))
            }
            dev::UiOp::InputSource { japanese } => Ok(self.dev_input_source(japanese)),
            dev::UiOp::PostNative(native) => self.dev_post_native(native),
            dev::UiOp::Exit { generation } => self.answer_exit(event_loop, generation),
            // The rest are a restart's: exporting and importing the state, its texts and its
            // terminals, and whether it may go.
            dev::UiOp::Restart(op) => return self.answer_restart(op, reply, passed),
        };
        Some((reply, result))
    }

    /// `exit`: checked here on the UI thread, and nothing runs after it (see
    /// `handle_control`), so no edit can come between the check and the exit. With a
    /// generation, terminals handed over go now: the next instance has their masters
    /// (ADR 0120, step 11).
    fn answer_exit(&mut self, event_loop: &Loop<'_>, generation: Option<u64>) -> dev::Reply {
        self.exit_for_restart(event_loop, generation)
    }

    /// Remembers the questions a request opened, and the prompts that complete, those newer
    /// than `newest` was before it, so that keys from the window cannot answer them: a person
    /// typing does not see a question an agent asked appear under their fingers, nor run a
    /// command an agent chose (ADR 0072, ADR 0076). The window's `C-g` still closes one.
    fn note_remote_questions(&mut self, newest: Option<PromptId>) {
        let opened = opened_questions(&self.editor, newest);
        // What an agent typed into `M-x` is not the person's history.
        for &id in &opened {
            self.editor.keep_out_of_history(id);
        }
        self.remote_questions.extend(opened);
        let prompts = self.editor.prompts();
        self.remote_questions
            .retain(|id| prompts.iter().any(|prompt| prompt.id() == *id));
    }

    /// Ends the process as the emergency save's flows need (ADR 0062): by a panic outside the
    /// command boundary, whose message quotes the text, or with nobody having agreed to it.
    fn end_for_a_test(&self, event_loop: &Loop<'_>, op: &dev::UiOp) -> dev::Reply {
        if *op == dev::UiOp::Panic {
            panic!("a deliberate panic: {}", self.editor.current().1.text());
        }
        event_loop.exit();
        Ok(json!({ "ending": true }))
    }

    /// The result of `get-state`, with what the app has told the OS of the input method.
    fn get_state(&self) -> serde_json::Value {
        let surface = self.view.as_ref().map(|v| v.render_state.surface_size());
        let mut state = dev::get_state(&self.editor, self.dispatcher.pending(), surface);
        let facts = dev::ImeFacts {
            wanted: self.ime_wanted(),
            allowed: self.ime_allowed(),
            area: self.ime_area(),
        };
        state["ime"] = dev::ime_state(&self.editor, &facts);
        state["clipboard"] = json!({ "waiting": self.dispatcher.waits_for_clipboard() });
        state["grid"] = dev::grid_state(self.view.as_ref().map(|v| v.render_state.pixel_grid()));
        // A menu hides a buffer float (ADR 0193).
        if self.dispatcher.menu_open() && !state["float"].is_null() {
            state["float"]["shown"] = json!(false);
        }
        // How each picture shows, which only the app's views know, as agents read it (ADR 0231).
        self.images.add_to_state(&self.editor, &mut state);
        // What the host hides until it is set up (ADR 0191).
        state["hidden_commands"] = json!(&self.editor.hidden_commands()[..]);
        // An `M-v` held while a dictation's text is due (ADR 0175).
        state["paste_held"] = json!(self.dispatcher.checks_paste());
        // The dictation fixes under way (ADR 0175, step 2), and the dictations watched (step 3).
        state["dictation"] = json!({
            "fixes": self.dictation_fixes(),
            "watches": self.dictation_watches(),
        });
        // Whether the agent's open question takes an answer yet, for flows that answer it.
        state["agent_question"] = json!({ "takes_answer": self.agent_question_takes_answer() });
        state["card"] = json!({
            "takes_answer": self.card_takes_answer(),
            "plan_takes_answer": self.plan_takes_answer(),
            "question_takes_answer": (self.plan_question_takes_answer())
                .or_else(|| self.unread_question_takes_answer())
                .or_else(|| self.remote_question_takes_answer()),
        });
        // The footer shown, withheld as the modelines are (ADR 0170).
        if state["modeline"].is_string() {
            let natives = &self.hosting.natives;
            state["footer"] = json!(super::draw::footer_said(&self.editor, natives));
        }
        // A call that waits (ADR 0182).
        state["request"] = json!(self.request_state());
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

    /// The result of `clipboard`: what the clipboard in memory holds, but never text marked
    /// concealed, or that it now holds the text given. Refused with the system's, so that
    /// no client reads it through oso (ADR 0074).
    fn memory_clipboard(&self, op: dev::ClipboardOp) -> dev::Reply {
        let memory = self
            .clipboard
            .as_ref()
            .and_then(oso_platform::clipboard::Clipboard::memory)
            .ok_or("clipboard needs an editor started with --clipboard memory")?;
        Ok(match op {
            // Concealed text may be a secret kill's, which the socket never shows.
            dev::ClipboardOp::Get => match memory.get() {
                Some((_, true)) => json!({ "text": null, "concealed": true }),
                Some((text, false)) => json!({ "text": text, "concealed": false }),
                None => json!({ "text": null, "concealed": false }),
            },
            dev::ClipboardOp::Set {
                text,
                concealed,
                types,
            } => {
                memory.set_marked(text, concealed, types);
                json!({ "set": true })
            }
            dev::ClipboardOp::SetImage {
                kind,
                bytes,
                concealed,
            } => {
                memory.set_image(kind, bytes, concealed);
                json!({ "set": true })
            }
        })
    }

    /// The result of `ime`: the report goes where the OS's would, through the same
    /// handler, and is timed as a key (ADR 0069). While oso has the IME off it is
    /// refused, as the OS would send nothing.
    fn report_ime(
        &mut self,
        event_loop: &Loop<'_>,
        report: dev::ImeReport,
        received: Instant,
    ) -> dev::Reply {
        if !self.ime_allowed() {
            return Err("the input method is off".into());
        }
        let mut watch = dev::SecretWatch::new(&self.editor);
        let cleared = || ImeEvent::Preedit(String::new(), None);
        let events = match report {
            dev::ImeReport::Preedit { text, range } => vec![ImeEvent::Preedit(text, range)],
            // As the OS does, an empty preedit first.
            dev::ImeReport::Commit(text) => vec![cleared(), ImeEvent::Commit(text)],
            dev::ImeReport::Clear => vec![cleared()],
            dev::ImeReport::Disabled => vec![ImeEvent::Disabled],
        };
        let mut redraw = false;
        for event in events {
            redraw |= self.ime_event(event_loop, event);
        }
        let key = dev::HandledKey {
            redraw,
            withheld: watch.after_key(&self.editor),
        };
        self.timings.key_handled(received, key);
        Ok(json!({ "ime": true }))
    }

    /// The person's input source is a Japanese mode, or not, whatever the window system says of it from
    /// then on (ADR 0182), and what follows the input source takes Japanese, or not, as if the person
    /// chose it there (ADR 0158).
    fn dev_input_source(&mut self, japanese: bool) -> serde_json::Value {
        let source = match japanese {
            true => InputSource::Japanese,
            false => InputSource::Other,
        };
        self.ime.source.pin(source, Instant::now());
        self.note_source(source);
        self.point_back_if_japanese();
        json!({ "japanese": japanese })
    }

    /// Posts keys or a click to oso's own event queue (ADR 0206, B3a and B3b).
    fn dev_post_native(&self, native: dev::Native) -> dev::Reply {
        match native {
            dev::Native::Keys(keys) => self.dev_post_native_keys(&keys),
            dev::Native::Click(at) => self.dev_post_native_click(at),
        }
    }

    /// Posts `keys` to oso's own event queue, which AppKit sends on as the person's once this
    /// event is over (ADR 0206, B3a). Only oso's own window layer can.
    fn dev_post_native_keys(&self, keys: &[dev::NativeKey]) -> dev::Reply {
        #[cfg(target_os = "macos")]
        {
            let Some(view) = &self.view else {
                return Err("no window".into());
            };
            let posted = keys
                .iter()
                .take_while(|&&key| view.window.post_key(key))
                .count();
            if posted < keys.len() {
                return Err(format!("posted {posted} of {} keys", keys.len()));
            }
            Ok(json!({ "posted": posted }))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = keys;
            Err("post-native-keys needs oso's own macOS window layer".into())
        }
    }

    /// Posts a left click at `at` to oso's own event queue, which AppKit sends on as the
    /// person's once this event is over (ADR 0206, B3b). Only oso's own window layer can.
    fn dev_post_native_click(&self, at: dev::WheelAt) -> dev::Reply {
        let at = self.dev_place(at).ok_or("the window is not open yet")?;
        #[cfg(target_os = "macos")]
        {
            let view = self.view.as_ref().ok_or("no window")?;
            let pixel = |n: f64| {
                // Checked below: a place on the window, in its pixels.
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "a place on the window"
                )]
                let n = n.max(0.0).min(f64::from(u32::MAX)) as u32;
                n
            };
            if !view.window.post_click(pixel(at.x), pixel(at.y)) {
                return Err("not a place in the window's content".into());
            }
            Ok(json!({ "posted": true }))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = at;
            Err("post-native-click needs oso's own macOS window layer".into())
        }
    }

    /// Whether `keys` do nothing: the first may be text typed as point came to a request's line, as
    /// one from the window may (ADR 0182).
    fn dev_keys_dropped(&mut self, keys: &[oso_core::key::KeyPress]) -> bool {
        (keys.first()).is_some_and(|&key| self.typed_as_point_came(Typing::Key(key)))
    }

    /// What changes what the selected window shows: `show-buffer`, and `fold` and `unfold`
    /// (ADR 0229) and `set-blocks` (ADR 0250) on its buffer. A frame shows what it did.
    fn dev_show(&mut self, op: dev::UiOp) -> dev::Reply {
        let result = match op {
            dev::UiOp::ShowBuffer(buffer) => dev::show_buffer(&mut self.editor, buffer),
            dev::UiOp::Fold {
                ranges,
                placeholder,
            } => dev::fold(&mut self.editor, ranges, &placeholder),
            dev::UiOp::Unfold { start, end } => dev::unfold(&mut self.editor, start, end),
            dev::UiOp::SetBlocks { lines, blocks } => {
                dev::set_blocks(&mut self.editor, lines, &blocks)
            }
            _ => return Err("not an op on what the window shows".into()),
        };
        if result.is_ok() {
            self.request_redraw();
        }
        result
    }

    /// Takes the keyboard's focus or loses it, as the window's focus event would: only
    /// whether the window has the keys, which a session's look and a terminal's focus reports
    /// follow (ADR 0120, ADR 0121).
    fn dev_focus(&mut self, focused: bool) -> serde_json::Value {
        self.terminals.focused = focused;
        self.note_window_in_front(focused);
        json!({ "focused": focused })
    }

    /// The result of `wheel`: scrolls as the wheel would with the pointer `at` a pixel, or the
    /// middle of a cell, so that a cell goes through the same grid as a real pointer
    /// (ADR 0112). Says which window it scrolled and whether its view moved, but not of a
    /// buffer that may hold secrets.
    fn dev_wheel(&mut self, delta: Wheel, at: Option<dev::WheelAt>) -> dev::Reply {
        let at = at.and_then(|at| self.dev_place(at));
        let (window, moved) = self
            .handle_wheel(delta, at)
            .ok_or("the window is not open yet")?;
        Ok(dev::wheel_reply(&self.editor, window, moved))
    }

    /// A pixel, or the middle of a cell, which goes through the same grid as a real pointer
    /// (ADR 0112); `None` for a cell before the window opens.
    fn dev_place(&self, at: dev::WheelAt) -> Option<Position> {
        let grid = self.view.as_ref()?.render_state.pixel_grid();
        match at {
            dev::WheelAt::Pixel(at) => Some(at),
            dev::WheelAt::Cell { row, column } => {
                let cell = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
                let [left, top] = grid.cell(cell(row), cell(column));
                let [right, bottom] =
                    grid.cell(cell(row).saturating_add(1), cell(column).saturating_add(1));
                Some(Position {
                    x: (f64::from(left) + f64::from(right)) / 2.0,
                    y: (f64::from(top) + f64::from(bottom)) / 2.0,
                })
            }
        }
    }

    /// The result of `mouse`: a button pressed or released, or the pointer moved, as the
    /// window would report it (ADR 0120, step 4b-2).
    fn dev_mouse(&mut self, action: MouseAction, at: dev::WheelAt, shift: bool) -> dev::Reply {
        let at = self.dev_place(at).ok_or("the window is not open yet")?;
        let held = if shift { Held::SHIFT } else { Held::NONE };
        let _ = self.handle_mouse(Mouse { action, at, held });
        Ok(json!({ "mouse": true }))
    }

    /// The result of `open-file`: visits a file in the selected window.
    fn open_file(&mut self, path: PathBuf) -> dev::Reply {
        let visited = self.visit(path, crate::loader::UNASKED);
        let result = visited
            .map(|buffer| {
                self.editor.show(buffer);
                // As a person's visit, as `send-keys` counts as their keys (ADR 0148).
                self.await_recent(buffer, false);
                json!({ "opened": true })
            })
            .ok_or_else(|| "cannot start loading; see the log".to_owned());
        self.request_redraw();
        result
    }

    /// The result of `take-timings`: the samples, and the GPU they ran on.
    fn take_timings(&mut self) -> serde_json::Value {
        let mut timings = self.timings.take();
        let gpu = self.view.as_ref().map(|v| v.render_state.gpu_info());
        timings["gpu"] = gpu.map_or(
            serde_json::Value::Null,
            |gpu| json!({ "name": gpu.name, "kind": gpu.kind }),
        );
        timings
    }

    /// Submits a capture of the frame. A background thread finishes it and
    /// replies, unless it is refused here.
    fn take_screenshot(&mut self, reply: std::sync::mpsc::Sender<dev::Reply>) {
        if let Err(message) = dev::screenshot_allowed(&self.editor) {
            let _ = reply.send(Err(message));
            return;
        }
        // What a web page's window shows, as the window's frame has it (ADR 0206, B3c).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        let (pages, icons) = {
            let mut pages = Vec::new();
            self.page_draws(&mut pages);
            let mut icons = Vec::new();
            self.page_list_icons(&mut icons);
            (pages, icons)
        };
        // What the windows that show pictures draw, as the window's frame has them (ADR 0231).
        let mut images = Vec::new();
        if let Some(view) = &self.view {
            let grid = view.render_state.pixel_grid();
            self.image_draws(grid, &mut images);
        }
        // Only the GPU submission happens here; the rest runs on a
        // background thread, which replies.
        let (Some(view), Some(dev)) = (self.view.as_mut(), self.dev.as_mut()) else {
            let _ = reply.send(Err("there is no window yet".into()));
            return;
        };
        let started = Instant::now();
        let mut statuses = Vec::new();
        super::draw::statuses_into(&self.editor, &mut statuses);
        let cells = &mut super::draw::Cells::default();
        // Marks as the window draws them (ADR 0231); the flash's beat is left out.
        cells.looks.marks_as_text = !self.configuration.marks_as_images();
        cells.images = images;
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        {
            cells.pages = pages;
            *cells.float_icons() = icons;
        }
        let open_menu = self.dispatcher.menu();
        let capture = view.with_thumbs_lent(cells, |render_state, cells| {
            with_frame(
                (
                    &self.editor,
                    &self.terminals.map,
                    self.watch.pane_bands(),
                    Some(&self.hosting.natives),
                ),
                open_menu.as_ref(),
                &statuses,
                cells,
                |panes| render_state.capture(panes),
            )
        });
        log::debug!(
            "screenshot submitted on the UI thread in {:?}",
            started.elapsed()
        );
        match capture {
            Ok(capture) => dev.finish_screenshot(capture, reply),
            Err(e) => {
                let _ = reply.send(Err(e.to_string()));
            }
        }
    }
}

/// The open questions, and prompts that complete, newer than `newest`, which every prompt open
/// before a request was at most. A completion's answer runs a command, so one a request opened
/// is answered over the socket too (ADR 0076). Ids only grow, so a request that closes one
/// prompt and opens another is told apart.
fn opened_questions(editor: &Editor, newest: Option<PromptId>) -> Vec<PromptId> {
    editor
        .prompts()
        .iter()
        .filter(|prompt| {
            let held = prompt.kind().is_question() || prompt.candidates().is_some();
            held && newest.is_none_or(|id| prompt.id() > id)
        })
        .map(|prompt| prompt.id())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::opened_questions;
    use oso_core::complete::Candidate;
    use oso_core::editor::Editor;
    use oso_core::minibuffer::Kind;

    #[test]
    fn a_question_opened_where_a_prompt_closed_counts_as_opened() {
        let mut editor = Editor::default();
        let before = editor.ask("Asked by a key?", "keyboard-quit").unwrap();
        let number = Kind::Number { history: None };
        let prompt = editor.open_prompt("Go to line: ", number).unwrap();
        // A request closes the prompt and opens a question: the count stays the same.
        editor.quit();
        let asked = editor.ask("Exit?", "keyboard-quit").unwrap();
        assert_eq!(opened_questions(&editor, Some(prompt)), [asked]);
        assert_eq!(opened_questions(&editor, None), [before, asked]);
    }

    #[test]
    fn a_prompt_that_completes_counts_as_opened_and_one_that_reads_a_number_does_not() {
        let mut editor = Editor::default();
        let number = Kind::Number { history: None };
        let before = editor.open_prompt("Go to line: ", number).unwrap();
        let items: std::sync::Arc<[Candidate]> = [Candidate::new("yank", "C-y", "")].into();
        let completing = editor.open_completion("M-x", "command", items).unwrap();
        assert_eq!(opened_questions(&editor, None), [completing]);
        assert_eq!(opened_questions(&editor, Some(before)), [completing]);
        assert_eq!(opened_questions(&editor, Some(completing)), []);
    }
}
