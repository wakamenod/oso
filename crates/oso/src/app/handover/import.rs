//! The import of a restart, on the UI thread: taking over from the instance that exported its
//! state (ADR 0047, ADR 0055, ADR 0090, ADR 0133). Its files are opened again, each judged anew,
//! its texts put in, its terminals placed and its windows taken, and `import-state` is answered
//! once every carried file has a verdict.
//!
//! Must not depend on: sockets or threads. The texts were built off this thread.

use std::sync::mpsc;

use oso_core::buffer::{BufferId, Verdict};
use oso_core::frame::{FrameSize, Tiling};
use oso_core::load::LoadSnapshot;
use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use oso_core::window::WindowId;
use serde_json::json;

use super::super::App;
use super::super::sessions::{CarriedNative, with_transcripts_shown};
use super::super::terminals::float::FloatAt;
use super::ImportReply;
use crate::carry::{self, Reply};
use crate::sessions::driver::Driver;

impl App {
    /// `import-state`, replying now if it fails, and otherwise once every carried file has
    /// been judged, so that the emergency save covers it before the old instance goes
    /// (ADR 0062). The reply's generation is the one right after the import, which lets the
    /// supervisor close this instance while nothing has changed since.
    pub(in crate::app) fn answer_import(
        &mut self,
        state: carry::State,
        reply: mpsc::Sender<Reply>,
        parent: bool,
    ) -> Option<(mpsc::Sender<Reply>, Reply)> {
        if !parent && !state.terminals.is_empty() {
            let refused = super::super::terminals::carry::NOT_PARENT.to_owned();
            return Some((reply, Err(refused)));
        }
        // Which instances a bridge follows here, and which native sessions resume and show again,
        // are the parent's to say (ADR 0165, part 4c).
        let mut state = state;
        if !parent {
            state.follows.clear();
            state.native_resumes.clear();
            state.native_carried.clear();
            state.native_windows.clear();
            state.wakes.clear();
            state.letters.clear();
            state.notices.clear();
            state.runs.clear();
        }
        let judging = match self.import_state(state) {
            Ok(judging) => judging,
            Err(message) => return Some((reply, Err(message))),
        };
        let result = json!({
            "buffers": self.editor.buffers().count(),
            "generation": carry::generation(&self.editor),
        });
        self.handover.import = Some(ImportReply {
            reply,
            result,
            judging,
        });
        self.reply_to_import();
        None
    }

    /// Sends the import's reply once every carried file has a verdict, or has gone.
    pub(in crate::app) fn reply_to_import(&mut self) {
        let judged = self.handover.import.as_ref().is_some_and(|import| {
            import.judging.iter().all(|&id| {
                self.editor
                    .buffer(id)
                    .is_none_or(|buffer| buffer.verdict() != Verdict::Unjudged)
            })
        });
        if let Some(import) = self.handover.import.take_if(|_| judged) {
            // The old instance goes once this replies, and the text is then only here.
            self.dispatcher.publish_for_emergency(&self.editor);
            let _ = import.reply.send(Ok(import.result));
        }
    }

    /// Takes over from the instance that exported `state`: opens its files again, each
    /// judged anew, puts in the texts it carried, and moves the window. Returns the carried
    /// buffers whose paths are being judged. Then every carried text is in its buffer and
    /// every other file has begun to load. Refused without changing anything if this
    /// instance has opened something already or has been edited, or if a text has not all
    /// arrived, and left clean if a file cannot begin to load or be judged.
    #[expect(
        clippy::too_many_lines,
        reason = "one pass over the state's buffers, a few lines for each kind of entry: files, terminals and listings"
    )]
    fn import_state(&mut self, mut state: carry::State) -> Result<Vec<BufferId>, String> {
        let texts = self.handover.staging.take(state.export, &state.items);
        carry::import_allowed(&self.editor)?;
        let mut texts: Vec<_> = texts?.into_iter().map(Some).collect();
        let mut take = |item: usize| texts[item].take().ok_or("an item is claimed twice");
        // What could fail is worked out before anything changes.
        let kills = state
            .kills
            .iter()
            .map(|kill| split(take(kill.item)?.text(), &kill.pieces))
            .collect::<Result<Vec<_>, _>>()?;
        let carried_terminals = std::mem::take(&mut state.terminals);
        let follows = std::mem::take(&mut state.follows);
        let native_resumes = std::mem::take(&mut state.native_resumes);
        let native_carried = (std::mem::take(&mut state.native_carried).into_iter())
            .map(|entry| carried_native(entry, &mut take))
            .collect::<Result<Vec<_>, String>>()?;
        let native_composers = std::mem::take(&mut state.native_composers);
        let native_drafts = (std::mem::take(&mut state.native_drafts).into_iter())
            .map(|draft| take(draft.item).map(|text| (draft, text.text().clone())))
            .collect::<Result<Vec<_>, _>>()?;
        let native_outputs = (std::mem::take(&mut state.native_outputs).into_iter())
            .map(|output| {
                let texts = split(take(output.item)?.text(), &output.lengths)?;
                output
                    .with(&texts)
                    .ok_or_else(|| "an output does not read".to_owned())
            })
            .collect::<Result<Vec<_>, String>>()?;
        // Where the floating terminal shows, kept as the instance before kept it (ADR 0202).
        if let Some(at) = (state.float_at.as_deref()).and_then(FloatAt::from_name) {
            self.terminals.float_at = at;
        }
        // Whether agents' restarts ask, and whose restart this is (ADR 0230).
        self.agent_restarts_carried(state.agent_restarts_ask, state.restarted_by.as_deref());
        self.outputs_left_behind(state.native_outputs_held, state.restarted_by.as_deref());
        let remote_off = std::mem::replace(&mut state.native_remote_off, Ok(Vec::new()));
        let wakes = std::mem::take(&mut state.wakes);
        let letters = std::mem::take(&mut state.letters);
        self.notices_carried(std::mem::take(&mut state.notices));
        let runs = std::mem::take(&mut state.runs);
        let histories = state
            .histories
            .iter()
            .map(|history| {
                let parts = split(take(history.item)?.text(), &history.lengths)?;
                Ok((history.name.as_str(), parts))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let terminal_texts = carried_terminals
            .iter()
            .map(|terminal| take(terminal.item).map(|text| text.text().clone()))
            .collect::<Result<Vec<_>, _>>()?;
        let mut carried = Vec::new();
        for entry in &state.buffers {
            carried.push(match &entry.carried {
                Some(text) => Some((take(text.item)?, text.facts.clone())),
                None => None,
            });
        }
        let scratch = self.editor.window().buffer();
        // Each of the state's buffers as this instance names it, for the windows.
        let mut named = Vec::with_capacity(state.buffers.len());
        let mut added = Vec::new();
        let mut judging = Vec::new();
        let mut scratch_text = None;
        let mut stand_for = Vec::new();
        // Page buffers this build has no browser to show come back as `*scratch*` (ADR 0206,
        // B2c).
        #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
        let pages_left = (state.buffers.iter())
            .filter(|entry| entry.page.is_some())
            .count();
        for (entry, carried) in std::mem::take(&mut state.buffers).into_iter().zip(carried) {
            let (opened_by_agent, wraps, waits) = (entry.opened_by_agent, entry.wraps, entry.waits);
            let changed_by = entry.changed_by;
            if let Some(listing) = entry.listing {
                named.push(self.listing_handed_over(listing, &mut added));
                continue;
            }
            if let Some(page) = entry.page {
                #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
                named.push(self.page_handed_over(page, &mut added).unwrap_or(scratch));
                #[cfg(not(all(
                    feature = "browser",
                    target_os = "macos",
                    target_arch = "aarch64"
                )))]
                {
                    let _ = page;
                    named.push(scratch);
                }
                continue;
            }
            if let Some(device) = entry.device {
                #[cfg(target_os = "macos")]
                named.push(
                    self.device_handed_over(device, &mut added)
                        .unwrap_or(scratch),
                );
                #[cfg(not(target_os = "macos"))]
                {
                    let _ = device;
                    named.push(scratch);
                }
                continue;
            }
            // A carried terminal's window, once its buffer is made below.
            if let Some(terminal) = entry.terminal {
                stand_for.push((named.len(), terminal));
                named.push(scratch);
                continue;
            }
            let buffer = match (entry.path, carried) {
                // The old instance held it, so it opens without asking, whatever its size
                // (ADR 0087).
                (Some(path), None) => self.visit_in(path, (u64::MAX, false), entry.encoding),
                (Some(path), Some((text, facts))) => {
                    let buffer = self.visit_carried(path, text, facts);
                    judging.extend(buffer);
                    buffer
                }
                (None, carried) => {
                    scratch_text = carried.or(scratch_text);
                    Some(scratch)
                }
            };
            let Some(buffer) = buffer else {
                // Back to clean, so that this instance holds no text and can go.
                added.into_iter().for_each(|id| self.editor.kill_buffer(id));
                return Err(
                    "a file could not begin to load, so the old instance should stay".into(),
                );
            };
            if buffer != scratch {
                added.push(buffer);
                // Its saves still ask the person, as before the restart (ADR 0085).
                if opened_by_agent && let Some(buffer) = self.editor.buffer_mut(buffer) {
                    buffer.mark_opened_by_agent();
                }
                // An Org file still asks before it tangles again (ADR 0228, Q11).
                if let (Some(by), Some(buffer)) = (changed_by, self.editor.buffer_mut(buffer)) {
                    buffer.note_changed_by(by);
                }
                // What waited for the person still does: a restart lets nothing go (ADR 0118).
                if let Some(buffer) = self.editor.buffer_mut(buffer) {
                    buffer.carry_waits(waits.open, waits.save);
                    if waits.open_let_go {
                        buffer.carry_open_let_go();
                    }
                }
            }
            carry::restore_wraps(&mut self.editor, buffer, wraps);
            named.push(buffer);
        }
        #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
        if pages_left > 0 {
            self.editor.message(format!(
                "{pages_left} web pages were not carried: this oso has no browser"
            ));
        }
        // The terminals only once nothing can fail: their threads start here.
        self.place_terminals(carried_terminals, terminal_texts, &stand_for, &mut named);
        // Each side's floating terminal shown last, listed first again (ADR 0297).
        self.float_last_carried(&state.float_last);
        self.handover.follows = follows;
        // They resume once the instance before has gone (ADR 0165, part 4c).
        self.remote_turned_off_carried(remote_off);
        self.natives_carried(native_resumes);
        self.wakes_carried(wakes);
        self.letters_carried(letters);
        self.runs_carried(runs);
        self.natives_carried_running(native_carried);
        if let (Some((text, facts)), Some(buffer)) = (scratch_text, self.editor.buffer_mut(scratch))
        {
            buffer.apply_carried(text, facts);
        }
        self.carry_ring_and_histories(kills, histories);
        let reviews = std::mem::take(&mut state.reviews);
        let order: Vec<BufferId> = (state.order.iter())
            .filter_map(|&at| named.get(at).copied())
            .collect();
        self.take_view(&named, state);
        // Into their composers, once the windows are in (ADR 0165, "Drafts across `oso-restart`").
        self.native_composers_carried(native_composers);
        self.native_drafts_carried(native_drafts);
        self.native_outputs_carried(native_outputs);
        // After spaces are on or off as they were: the floating terminals of no space's side
        // are known now, a space's once the spaces are read (ADR 0297).
        self.resolve_carried_floats();
        let order = with_transcripts_shown(&self.editor, order);
        // After the windows, whose shows and selection would raise their buffers (ADR 0171).
        self.editor.restore_buffer_order(&order);
        // Each once its project is known and trusted (ADR 0122, step 6).
        self.reviews_handed_over(reviews);
        self.front_space_is_shown();
        Ok(judging)
    }

    /// Adopts the `terminals` a state carries, `texts` their states, and has each window that
    /// stood for one, by its place in `named`, show its buffer (ADR 0120, step 11).
    fn place_terminals(
        &mut self,
        terminals: Vec<carry::terminals::TerminalState>,
        texts: Vec<Rope>,
        stand_for: &[(usize, usize)],
        named: &mut [BufferId],
    ) {
        let adopted = self.adopt_terminals(terminals, texts);
        for &(at, terminal) in stand_for {
            if let (Some(&buffer), Some(slot)) = (adopted.get(terminal), named.get_mut(at)) {
                *slot = buffer;
            }
        }
    }

    /// Puts in the kill ring's entries and the histories a state carried.
    fn carry_ring_and_histories(
        &mut self,
        kills: Vec<Vec<Rope>>,
        histories: Vec<(&str, Vec<Rope>)>,
    ) {
        self.editor.carry_kills(
            kills
                .into_iter()
                .map(|pieces| pieces.into_iter().map(Into::into).collect())
                .collect(),
        );
        for (name, answers) in histories {
            let answers = answers.iter().map(Rope::to_string);
            self.editor.carry_history(name, answers);
        }
    }

    /// Lays the frame out as the state's windows were, each showing its buffer of `named` with
    /// its positions, in a window of the state's size and place, and feeds back its pending
    /// keys (ADR 0112).
    fn take_view(&mut self, named: &[BufferId], state: carry::State) {
        // The text's size before the frame's, whose cells it makes (ADR 0324).
        if let Some(size) = state.text_size {
            self.editor.zoom_text_to(Some(size));
            self.sync_font();
        }
        // And its family (ADR 0338).
        if let Some(family) = &state.font {
            self.carry_font(family);
        }
        // The size first, so that positions are restored against it. A system that applies
        // it at once says what it came to, with no `Resized`. Most apply it later, so the
        // view takes the size asked for now, and a `Resized` event corrects this if the
        // window ends up another size.
        if let (Some(view), Some(frame)) = (&mut self.view, state.frame) {
            if let Some((x, y)) = frame.position {
                view.window.set_outer_position(x, y);
            }
            let (width, height) = view
                .window
                .request_inner_size(frame.width, frame.height)
                .unwrap_or((frame.width, frame.height));
            self.resize(width, height);
        }
        // They win over the configuration file's, which a look not yet applied takes as the
        // baseline without applying them (ADR 0108).
        self.configuration.hand_over();
        // Whether buffers are highlighted (ADR 0111).
        if let Some(on) = state.font_lock {
            self.editor.set_font_lock(on);
        }
        // Whether `RET` indents (ADR 0115).
        if let Some(on) = state.electric_indent {
            self.editor.set_electric_indent(on);
        }
        // Whether typed brackets and quotes go in pairs (ADR 0218).
        if let Some(on) = state.electric_pair {
            self.editor.set_electric_pair(on);
        }
        // Before positions, so that what the aids lay out is there first (ADR 0097).
        if let Some(aids) = state.visual_aids {
            self.editor.set_visual_aids(aids);
        }
        // Before the windows, so that no space adopts them while spaces are off (ADR 0194).
        self.take_carried_spaces(state.spaces_off);
        let selected = state.windows.selected;
        let ids = self.take_windows(named, state.windows);
        // Before its keys, which were typed there (ADR 0165, part 4c-2).
        self.native_windows_carried(&state.native_windows, &ids, selected);
        // The other sides' first, each laid out in the frame's empty area and taken out
        // (ADR 0253), then the front side's.
        for (side, area) in state.areas {
            self.keep_carried_area(named, &side, area);
        }
        if let Some(area) = state.area {
            self.take_area(named, area);
        }
        // A page carried with no side is the side in front's (ADR 0253).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.own_unowned_pages();
        // The hosts' icons, for the carried pages' rows (ADR 0253, "Icons").
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.take_carried_icons(state.icons);
        // The restart's pages are taken instead of `browser/pages` (ADR 0253).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.saved_pages_give_way();
        self.try_restore_positions();
        self.dispatcher
            .restore_pending(&mut self.editor, &state.pending_keys);
        // A theme this build does not have leaves the one it read at its start.
        if let Some(theme) = state
            .theme
            .filter(|theme| self.editor.theme_name() != Some(theme))
        {
            let _ = self.editor.load_theme(&theme);
        }
        self.request_redraw();
    }

    /// Lays the browser area out again as the state says, each window on its page buffer of
    /// `named`; a window on a buffer that is no page's here, such as a page not carried, is
    /// left out by the editor (ADR 0234).
    fn take_area(&mut self, named: &[BufferId], area: carry::area::AreaEntry) {
        self.editor.set_area_layout(&area_layout(named, area));
    }

    /// Keeps the browser area of the side `key` names out of the frame, as the state says
    /// (ADR 0253); nothing for a key that names no side.
    fn keep_carried_area(&mut self, named: &[BufferId], key: &str, area: carry::area::AreaEntry) {
        let Some(side) = crate::sessions::spaces::AreaSide::parse(key) else {
            return log::warn!("a browser area of no side is not taken over");
        };
        let layout = area_layout(named, area);
        (self.watch.spaces_mut()).keep_carried_area(&mut self.editor, side, &layout);
    }

    /// Splits the frame as the state's layout says, shows each window's buffer, keeps each
    /// window's positions to restore, and selects the window that was selected. Each window is
    /// shown and restored where it is, none selected but the last, so that taking many costs
    /// one layout each. A layout this editor cannot take, or one of more windows than its frame
    /// can show, leaves one window, the state's first (ADR 0112). Returns the windows, by their
    /// places in the state.
    fn take_windows(&mut self, named: &[BufferId], windows: carry::Windows) -> Vec<WindowId> {
        let first = self.editor.tiled().0.id();
        let room = room_for_windows(self.editor.frame().size());
        let ids = match windows.layout {
            ref layout @ Tiling::Run { .. } if layout.windows() <= room => self
                .editor
                .set_tiling(layout)
                .unwrap_or_else(|_| vec![first]),
            _ => vec![first],
        };
        self.handover.restore.clear();
        for (id, entry) in ids.iter().zip(windows.windows) {
            let Some(&buffer) = named.get(entry.shown) else {
                continue;
            };
            self.editor.show_in(*id, buffer);
            let untouched = self
                .editor
                .window_by_id(*id)
                .map(|window| (window.selections.clone(), window.scroll()));
            self.handover.restore.push(carry::Restore {
                window: *id,
                buffer,
                selections: entry.selections,
                scroll: entry.scroll,
                top_is_row: entry.top_is_row,
                untouched,
            });
        }
        let selected = ids.get(windows.selected).copied().unwrap_or(first);
        self.editor.select_window(selected);
        ids
    }

    /// Applies positions from a handoff if their files have loaded far enough, and forgets
    /// those that no longer stand. Returns whether any window moved, so a frame is drawn.
    pub(in crate::app) fn try_restore_positions(&mut self) -> bool {
        let editor = &mut self.editor;
        let natives = &mut self.hosting.natives;
        let mut moved = false;
        self.handover.restore.retain(|restore| {
            let stands = restore.stands(editor);
            let over = restore.try_apply(editor);
            moved |= over && stands;
            if over && stands {
                // oso moved it, not the person.
                natives.carried_window_moved(editor, restore.window);
            }
            !over
        });
        moved
    }
}

/// The most windows a frame of `size` can show, each with a row of text, a modeline and a
/// column of text beside a divider (ADR 0112): a state's layout of more is not taken.
fn room_for_windows(size: FrameSize) -> usize {
    let rows = size.rows.saturating_sub(1) / 2;
    let columns = size.columns.div_ceil(2);
    rows.max(1).saturating_mul(columns.max(1))
}

/// `text` cut into parts of `lengths`, each on a character boundary. O(the parts × log n).
fn split(text: &Rope, lengths: &[usize]) -> Result<Vec<Rope>, String> {
    let mut start = 0;
    lengths
        .iter()
        .map(|len| {
            let end = start + len;
            if end > text.len() || text.clip_offset(end, Bias::Left) != end {
                return Err("a part of an item ends inside a character".to_owned());
            }
            let part = text.slice(start..end);
            start = end;
            Ok(part)
        })
        .collect()
}

/// `area`'s layout, each window on its page buffer of `named`; a window on a buffer that is no
/// page's here, such as a page not carried, is left out by the editor (ADR 0234).
fn area_layout(named: &[BufferId], area: carry::area::AreaEntry) -> oso_core::editor::AreaLayout {
    let pages = (area.windows.iter())
        .filter_map(|at| at.and_then(|at| named.get(at).copied()))
        .collect();
    oso_core::editor::AreaLayout {
        pages,
        tiling: area.layout,
        selected: area.selected,
        hidden: area.hidden,
    }
}

/// What the state carries of a native session running, with its items' text taken by `take`. One of
/// a driver this oso does not know refuses the state, so that it runs on in the instance going:
/// nothing here could read it, and the instance going is gone by the time it would be taken over.
fn carried_native(
    entry: carry::native_carried::NativeCarried,
    take: &mut impl FnMut(usize) -> Result<LoadSnapshot, &'static str>,
) -> Result<CarriedNative, String> {
    // Only one that remembers nothing between lines can be taken over (`adopt`).
    let driver = Driver::of(entry.resume.driver.as_ref());
    if driver.and_then(Driver::lines).is_none() {
        return Err("a session that runs is on a driver this oso does not know".into());
    }
    let mut text = |item: usize| take(item).map(|text| text.text().to_string());
    let mut line = |item: Option<usize>| item.map(&mut text).transpose();
    let (init, control, todo) = (line(entry.init)?, line(entry.control)?, line(entry.todo)?);
    let asks = (entry.asks.iter())
        .map(|ask| text(ask.item))
        .collect::<Result<_, _>>()?;
    let sent = (entry.sent.iter())
        .map(|&item| text(item))
        .collect::<Result<_, _>>()?;
    let rest = match entry.rest.map(&mut text).transpose()? {
        Some(rest) => carry::terminals::unbase64(&rest).ok_or("a session's rest does not read")?,
        None => Vec::new(),
    };
    Ok(CarriedNative {
        entry,
        init,
        control,
        todo,
        asks,
        sent,
        rest,
    })
}

#[cfg(test)]
mod tests {
    use super::{carried_native, room_for_windows};
    use crate::carry::native_carried::{CarriedAsk, NativeCarried, Turn};
    use crate::carry::natives::NativeResume;
    use crate::carry::terminals::CarriedBridge;
    use oso_core::frame::FrameSize;
    use oso_core::load::{Builder, LoadSnapshot};

    fn snapshot(text: &str) -> LoadSnapshot {
        let mut builder = Builder::new(None, Default::default());
        builder.push_text(text);
        builder.finish();
        builder.snapshot()
    }

    /// A session carried running takes its items' texts: its lines, and its rest from base64
    /// (ADR 0281); a rest that does not read refuses the state.
    #[test]
    fn a_session_carried_running_takes_its_items() {
        let items = ["init", "control", "call\nresult", "ask", "sent", "YWI="];
        let mut entry = NativeCarried {
            resume: NativeResume {
                id: "0123abcd-0123-4567-89ab-0123456789ab".into(),
                mode: None,
                model: None,
                effort: None,
                remote: None,
                driver: None,
            },
            process: CarriedBridge {
                pid: 4300,
                started: std::time::SystemTime::UNIX_EPOCH,
            },
            bridge: None,
            turn: Turn::default(),
            init: Some(0),
            control: Some(1),
            todo: Some(2),
            next_request: 3,
            asks: vec![CarriedAsk {
                request_id: "q".into(),
                item: 3,
            }],
            sent: vec![4],
            steers: Vec::new(),
            background: 0,
            rest: Some(5),
        };
        let mut take = |item: usize| Ok(snapshot(items[item]));
        let carried = carried_native(entry.clone(), &mut take).unwrap();
        assert_eq!(carried.todo.as_deref(), Some("call\nresult"));
        assert_eq!(
            (carried.asks, carried.sent),
            (vec!["ask".to_owned()], vec!["sent".to_owned()])
        );
        assert_eq!(carried.rest, b"ab");
        // Of a driver this oso does not know, or cannot take over running, it refuses the state
        // (ADR 0341, step 4).
        for (named, taken) in [("claude", true), ("opencode", false), ("unknown", false)] {
            entry.resume.driver = Some(named.into());
            let carried = carried_native(entry.clone(), &mut take);
            assert_eq!(carried.is_ok(), taken, "{named}");
        }
        entry.resume.driver = None;
        entry.rest = Some(1);
        assert!(
            carried_native(entry, &mut take).is_err(),
            "control is no base64"
        );
    }

    #[test]
    fn a_frame_takes_no_more_windows_than_it_can_show() {
        let room = |rows, columns| room_for_windows(FrameSize { rows, columns });
        // 23 rows above the echo area: 11 windows a column; 80 columns: 40 a row.
        assert_eq!(room(24, 80), 440);
        assert_eq!(room(0, 0), 1, "one, always");
        assert_eq!(room(3, 1), 1);
    }
}
