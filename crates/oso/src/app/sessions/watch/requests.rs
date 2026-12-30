//! What the commands of ADR 0121 step 3 ask, carried out: `*Spaces*` and its rows, showing a
//! session (in its space, Q2), spaces and zoom, a live explain, and a stop that asks first
//! while a session works or needs input (Q8); and step 5's sends and message follows, in
//! `sending`; and a native session's buffer's keys (ADR 0165), carried out in `hosting`; and
//! spaces off and on (ADR 0194), in `on_off`; and a space's switch to its orchestrator or first
//! session (ADR 0254), in `jump`. The question is the host's, as only the app
//! knows a session's state.
//!
//! Must not depend on: how a frame is drawn, or key presses.

mod jump;
pub(super) mod on_off;
mod space_keys;

use std::path::Path;

use oso_core::buffer::BufferId;
use oso_core::editor::{Editor, RowAction, SessionRequest, SpaceRequest};
use oso_core::project::same_place;

use crate::app::App;
use crate::commands::agent_sessions::SPACES_OFF;
use crate::sessions::list::{Key, Line};
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::{Refused, Zoom};
use crate::sessions::state::State;
use crate::sessions::worker::{Job, SessionKey};

/// What a refused space switch or zoom says.
const PROMPT_OPEN: &str = "Close the prompt first";

/// Whether `request` needs spaces on (ADR 0194): `*Spaces*` and its rows, a space switch, and
/// the space commands but `space-confirm`, which answers a question oso already asked.
fn needs_spaces(request: &SessionRequest) -> bool {
    match request {
        SessionRequest::ShowList
        | SessionRequest::TogglePane
        | SessionRequest::Space(_)
        | SessionRequest::Row { .. }
        | SessionRequest::Regroup
        | SessionRequest::CycleFolds
        | SessionRequest::PaneWidth(_)
        | SessionRequest::Refresh => true,
        SessionRequest::Spaces(request) => !matches!(request, SpaceRequest::Confirmed),
        _ => false,
    }
}

impl App {
    /// Carries out `request`, one of step 3's. Returns it back if it is not one.
    pub(in crate::app) fn session_request(
        &mut self,
        request: SessionRequest,
    ) -> Option<SessionRequest> {
        // What needs spaces says so while they are off (ADR 0194); the commands refuse before
        // their prompts, and this holds for any other way in.
        if self.watch.spaces.is_off() && needs_spaces(&request) {
            self.editor.message(SPACES_OFF);
            return None;
        }
        match request {
            SessionRequest::SpacesMode(on) => self.set_spaces(on),
            // Whether agents' starts and restarts ask (ADR 0135, ADR 0230).
            SessionRequest::AgentStarts(allow) => self.hold_agent_starts(!allow),
            SessionRequest::AgentRestarts(allow) => self.hold_agent_restarts(!allow),
            SessionRequest::ShowList => self.select_sessions_list(),
            SessionRequest::TogglePane => self.toggle_sessions_pane(),
            hosts if super::super::hosts::is_hosts(&hosts) => self.hosts_request(hosts),
            // `session-search`'s rows and views (ADR 0145).
            SessionRequest::GoToConversation { session, .. } => self.go_to_conversation(&session),
            SessionRequest::ReadConversation { session, message } => {
                self.read_conversation(&session, message);
            }
            SessionRequest::ForkConversation { session } => self.fork_found(&session),
            SessionRequest::Switch(name) => match self.switched_to(&name) {
                Some(key) => self.show_session(key),
                None => self.editor.message(format!("No session {name}")),
            },
            SessionRequest::NextWaiting => self.go_to_waiting(true, false),
            SessionRequest::GoWaiting { quiet } => self.go_to_waiting(false, quiet),
            SessionRequest::Quiet { minutes } => self.quiet_sound(minutes),
            SessionRequest::TrySound => self.try_sound(),
            SessionRequest::Tidy { days } => {
                self.sessions_tidy(days.unwrap_or(crate::sessions::tidy::DAYS));
            }
            SessionRequest::NextDone => self.show_oldest(super::unseen_end, "is done"),
            // Its orchestrator, else its first session, as its row's `RET` (ADR 0254).
            SessionRequest::Space(name) => match self.watch.spaces.named(&name) {
                Some(at) => self.jump_to_space(at),
                None => self.editor.message(format!("No space {name}")),
            },
            SessionRequest::Zoom => match self.watch.spaces.zoom(&mut self.editor) {
                // The zoomed tree, which may hold large wraps, is freed off the UI thread.
                Ok((Zoom::In | Zoom::Out, zoomed)) => self.freer.free(zoomed),
                Err(Refused) => self.editor.message(PROMPT_OPEN),
            },
            SessionRequest::Explain(buffer) => match self.hosting.table().by_buffer(buffer) {
                Some(session) => self.explain_session(session.key),
                None => self.editor.message("This buffer holds no session"),
            },
            SessionRequest::Row { line, action } => self.on_row(line, action),
            SessionRequest::OnBuffer(buffer, action) => {
                match self.hosting.table().by_buffer(buffer).map(|s| s.key) {
                    Some(key) => self.on_session(key, action),
                    None => self.editor.message("This buffer holds no session"),
                }
            }
            SessionRequest::Native {
                buffer,
                line,
                action,
            } => self.native_key(buffer, line, action),
            SessionRequest::Spaces(request) => self.space_request(request),
            SessionRequest::Pick(act) => self.on_pick(act),
            SessionRequest::Regroup => self.watch.list.regroup(),
            SessionRequest::CycleFolds => {
                if !self.watch.list.cycle_folds() {
                    self.editor.message("S-TAB folds the tree; s shows it");
                }
            }
            SessionRequest::PaneWidth(columns) => self.change_pane_width(columns),
            SessionRequest::Refresh => self.relist_projects(),
            SessionRequest::Send { to, parts } => self.send_request(&to, &parts),
            SessionRequest::FollowMessage(buffer) => self.follow_message(buffer),
            SessionRequest::SwitchMode(buffer) => self.switch_session_mode(buffer),
            SessionRequest::RenameTo(name) => self.session_rename_answered(&name),
            SessionRequest::VisitPick(picked) => self.visit_picked(&picked),
            SessionRequest::RequestText(text) => self.request_written(&text),
            SessionRequest::ReportRefresh => self.compare_report_again(),
            SessionRequest::ReportVisit { line } => self.visit_reported(line),
            SessionRequest::Usage => self.usage_show(),
            SessionRequest::UsageRefresh => self.usage_refresh(),
            SessionRequest::UsageBreakdown => self.usage_toggle_breakdown(),
            SessionRequest::SideQuestion(question) => self.side_question(question),
            SessionRequest::SideQuestionSession(name) => self.side_picked(&name),
            other => return Some(other),
        }
        self.watch.stale = true;
        self.request_redraw();
        None
    }

    /// `C-c a o`: hidden, it shows and is selected; shown, it is selected; selected, the tree's
    /// window selected last is (ADR 0140, as amended on 2026-12-27).
    fn select_sessions_list(&mut self) {
        if !self.sessions_list_shown() {
            self.show_sessions_side();
        }
        let Some(side) = self.editor.side_window() else {
            return;
        };
        // Selected, it gives the keys back to the tree's window selected last, as `C-x o` does
        // from it (ADR 0140); `C-c a s` hides it.
        if self.editor.window().id() == side {
            self.editor.other_window(1);
        } else {
            self.editor.select_window(side);
            self.person_may_have_entered();
        }
    }

    /// `C-c a s` (ADR 0140, as amended on 2026-12-21): hidden, it shows, not selected; shown,
    /// it is hidden, and the tree's window selected last is selected if it was. Hidden, it stays
    /// so until asked for again, as after `C-x 0` in it.
    fn toggle_sessions_pane(&mut self) {
        if self.sessions_list_shown() {
            self.editor.hide_side_window();
        } else {
            self.show_sessions_side();
        }
    }

    /// The hosted session that runs in `root` with a terminal, the one shown last first.
    pub(in crate::app) fn worktree_session(&self, root: &Path) -> Option<SessionKey> {
        let order = self.editor.buffers_by_recency();
        let table = self.hosting.table();
        table
            .iter()
            .filter(|session| !session.archived && session.runs())
            .filter(|session| same_place(&session.directory, root))
            .filter_map(|session| {
                let buffer = session
                    .buffer
                    .filter(|b| self.editor.buffer(*b).is_some())?;
                let at = order
                    .iter()
                    .position(|b| *b == buffer)
                    .unwrap_or(usize::MAX);
                Some((at, session.key))
            })
            .min_by_key(|(at, _)| *at)
            .map(|(_, key)| key)
    }

    /// The hosted session whose terminal's buffer is called `name`.
    pub(in crate::app) fn session_named(&self, name: &str) -> Option<SessionKey> {
        self.hosting.table().iter().find_map(|session| {
            let buffer = session.buffer?;
            (self.editor.buffer(buffer)?.name() == name).then_some(session.key)
        })
    }

    /// Shows the session in a state `wanted` that has been in it longest.
    fn show_oldest(&mut self, wanted: fn(State) -> bool, says: &str) {
        let oldest = self
            .watch
            .known
            .iter()
            .filter(|(key, known)| {
                wanted(known.state)
                    && self
                        .hosting
                        .table()
                        .get(**key)
                        .is_some_and(|s| !s.archived && s.buffer.is_some())
            })
            .min_by_key(|(_, known)| known.since)
            .map(|(key, _)| *key);
        match oldest {
            Some(key) => self.show_session(key),
            None => self.editor.message(format!("No session {says}")),
        }
    }

    /// Shows session `key` (Q2): in its space, switched to first, in the window that shows it
    /// there, else in the tree's selected window, which is then selected.
    pub(in crate::app) fn show_session(&mut self, key: SessionKey) {
        let Some(session) = self.hosting.table().get(key) else {
            return;
        };
        let Some(buffer) = session
            .buffer
            .filter(|id| self.editor.buffer(*id).is_some())
        else {
            let name = session.name.clone();
            return self.editor.message(format!(
                "Session {name} has no terminal yet: session-resume brings it back"
            ));
        };
        let space = self.space_of_session(session);
        let from = self.person_in();
        if let Some(at) = space
            && self.watch.spaces.current() != Some(at)
        {
            self.enter_space(at);
        }
        let shown = self
            .editor
            .windows()
            .find(|window| {
                window.buffer() == buffer && Some(window.id()) != self.editor.side_window()
            })
            .map(oso_core::window::Window::id);
        match shown {
            Some(window) => self.editor.select_window(window),
            None => {
                self.editor.show(buffer);
                if let Some(side) = self.editor.side_window()
                    && self.editor.window().id() == side
                {
                    self.editor.other_window(1);
                }
            }
        }
        self.come_into_composer(from, buffer);
        if let Some(at) = space {
            self.watch.spaces.showed(at, Some(buffer), None);
        }
    }

    /// Switches to space `at`, keeping the file buffer shown last in the space left. Nothing
    /// while spaces are off (ADR 0194): what asked shows its buffer in the frame's tree.
    pub(in crate::app) fn enter_space(&mut self, at: usize) {
        if self.watch.spaces.is_off() {
            return;
        }
        // The review layout leaving the frame keeps its state (ADR 0184).
        self.keep_review_layout_state();
        self.note_space_left();
        self.fill_first_entry(at);
        if self.watch.spaces.enter(&mut self.editor, at) == Err(Refused) {
            self.editor.message(PROMPT_OPEN);
        }
        // The modeline names the space in front (ADR 0159), and the space prompts' lists are its
        // or begin with it.
        self.sessions_touched();
    }

    /// The space in front, as the frame's tree leaves it, keeps the session or the file buffer
    /// the tree's window shows, for its next first entry.
    pub(super) fn note_space_left(&mut self) {
        let shown = tree_buffer(&mut self.editor);
        let is_session = self.hosting.table().by_buffer(shown).is_some();
        if let Some(from) = self.watch.spaces.current() {
            let (session, file) = if is_session {
                (Some(shown), None)
            } else {
                (None, Some(shown))
            };
            self.watch.spaces.showed(from, session, file);
        }
    }

    /// `RET` on the row of the worktree at `path` (ADR 0131, step 2b): the session there, in
    /// the space that holds it (ADR 0136, step 1a); else that space's tree with its window
    /// selected; else `find-file`'s prompt in it.
    pub(super) fn enter_worktree(&mut self, space: &SpaceId, path: &Path) {
        // The row's space, where a worktree two spaces show is entered (ADR 0136, step 2).
        let row_space = self.watch.spaces.find(space);
        let there = self
            .hosting
            .table()
            .iter()
            .filter(|session| !session.archived && session.buffer.is_some())
            .filter(|session| row_space.is_none() || self.space_of_session(session) == row_space)
            .find(|session| oso_core::project::same_place(super::place(session), path))
            .map(|session| session.key);
        if let Some(key) = there {
            return self.show_session(key);
        }
        // A space that holds the worktree, or has it as a repository's main checkout: the row's
        // first. One it does not is no place to enter: a file is found in it instead.
        let holds = |at: usize| {
            self.watch
                .spaces
                .stored(at)
                .is_some_and(|stored| stored.holds_worktree(path) || stored.has_member(path))
        };
        let target = row_space
            .filter(|&at| holds(at))
            .or_else(|| self.watch.spaces.holding(path));
        match target {
            Some(at) => {
                if self.watch.spaces.current() != Some(at) {
                    self.enter_space(at);
                }
                tree_buffer(&mut self.editor);
            }
            None => {
                let effects = self.dispatcher.find_file_in(&mut self.editor, path);
                if effects.redraw {
                    self.request_redraw();
                }
            }
        }
    }

    /// Asks the worker to explain the last look at session `key`'s screen.
    fn explain_session(&mut self, key: SessionKey) {
        // A native session's state is its stream's: there is no screen to explain (ADR 0165).
        if self.hosting.natives.has(key) {
            return self
                .editor
                .message("A native session's state comes from its stream: nothing to explain");
        }
        let there = self.request_waits().holds_shown();
        match &self.sessions {
            Some(worker) => worker.send(Job::Explain(key, there)),
            None => self
                .editor
                .message("Sessions are not available: see the log"),
        }
    }

    /// A key of `*Spaces*` on line `line`.
    fn on_row(&mut self, line: usize, action: RowAction) {
        if let RowAction::Pull(act) = action {
            return self.row_pull(line, act);
        }
        let Some(row) = self.sessions_line(line).cloned() else {
            return;
        };
        let worktree = (self.watch.view.merged_at(line))
            .map(|(id, path)| Line::Worktree(id.clone(), path.clone()));
        if let Some(worktree) = worktree
            && self.on_shared_row(&row, &worktree, action)
        {
            return;
        }
        if matches!(
            action,
            RowAction::Finish | RowAction::Delete | RowAction::Move
        ) {
            return self.space_plan_on_row(&row, action);
        }
        let key = match row {
            _ if action == RowAction::Rename && !matches!(row, Line::Session(_)) => {
                return self
                    .editor
                    .message("R renames a session; the space menu's n renames a space");
            }
            _ if matches!(
                action,
                RowAction::Wake(_) | RowAction::WakesToggle | RowAction::Report
            ) && !matches!(row, Line::Session(_)) =>
            {
                return self
                    .editor
                    .message("Wakes and reports are a session's: on its row");
            }
            Line::Header(_) if action == RowAction::Fold => {
                return self.watch.list.fold(&row);
            }
            Line::Session(key) if action == RowAction::Fold => {
                return self.watch.list.fold(&Line::Session(key));
            }
            Line::Header(_) => return,
            Line::Worktree(id, path) if action == RowAction::Show => {
                return self.enter_worktree(&id, &path);
            }
            Line::Worktree(..) if action == RowAction::Stop => {
                return self.editor.message(
                    "worktree-remove removes a worktree whose work is done, from a buffer in it or *Worktrees*",
                );
            }
            Line::Space(_) | Line::ClosedSpace(_)
                if matches!(action, RowAction::Show | RowAction::Archive) =>
            {
                return self.on_space_row(&row, action);
            }
            Line::ClosedSpace(_) | Line::Blank => return,
            // A repository's row folds on `RET` too, as its worktrees are what it holds.
            Line::Space(_) | Line::Repository(..) | Line::Worktree(..) => {
                if matches!(action, RowAction::Fold | RowAction::Show) {
                    self.watch.list.fold(&row);
                }
                return;
            }
            Line::Session(Key::External(pid)) => {
                return self.editor.message(format!(
                    "Process {pid} runs that session outside oso: it is only listed"
                ));
            }
            Line::Session(Key::Hosted(key)) => key,
        };
        self.on_session(key, action);
    }

    /// Does `action` to hosted session `key`, from its row or from its own terminal's session
    /// mode (ADR 0132).
    pub(super) fn on_session(&mut self, key: SessionKey, action: RowAction) {
        match action {
            RowAction::Show => self.show_session(key),
            RowAction::Fold => {}
            RowAction::Pin => self.change_session(key, |session| session.pinned ^= true),
            RowAction::Archive => {
                self.change_session(key, |session| session.archived ^= true);
                // Its images go with it (ADR 0142); brought back, it has none.
                if let Some(session) = self.hosting.table().get(key)
                    && session.archived
                {
                    self.drop_session_images(session.id.clone());
                    // Running, it runs on; its buffers close once it ended (ADR 0275).
                    self.archived_buffers_close(key);
                } else {
                    self.bring_back_closed(key);
                }
            }
            RowAction::Resume => {
                // Archived, with its buffers closed, it comes back first, as `A` brings it back.
                self.bring_back_closed(key);
                match self.hosting.table().get(key).and_then(|s| s.buffer) {
                    Some(buffer) => self.resume_session(buffer),
                    None => self
                        .editor
                        .message("That session has no terminal to resume in"),
                }
            }
            RowAction::Stop => self.stop_session(key, false),
            RowAction::Explain => self.explain_session(key),
            RowAction::Rename => self.ask_session_rename(key),
            RowAction::Wake(name) => self.set_session_wake(key, name),
            RowAction::WakesToggle => self.toggle_session_wakes(key),
            RowAction::Report => self.show_report(key),
            // A row's pull request is its worktree's, which a row of `*Spaces*` names.
            RowAction::Pull(_) => self.editor.message("o and y act on a row of *Spaces*"),
            // A space's row only, which `on_row` takes.
            RowAction::Finish | RowAction::Delete | RowAction::Move => {}
        }
    }

    /// Changes session `key` as `change` does, and remembers it.
    fn change_session(
        &mut self,
        key: SessionKey,
        change: fn(&mut crate::sessions::hosted::Hosted),
    ) {
        if let Some(session) = self.hosting.table.get_mut(key) {
            change(session);
            self.remember_sessions();
        }
    }

    /// `k` (Q8): hangs up session `key`'s terminal, asking first while it works or needs
    /// input. The yes runs `session-stop` again, which finds the question answered. On a row it
    /// has with its worktree, `shared`, it says what was stopped.
    pub(super) fn stop_session(&mut self, key: SessionKey, shared: bool) {
        if let Some((prompt, asked, shared)) = self.watch.stop.take()
            && !self.editor.prompts().iter().any(|p| p.id() == prompt)
        {
            // The yes to the question: the session asked about, whatever row point is on now.
            return self.hang_up_on_row(asked, shared);
        }
        // A stopped session whose host another oso has: that host, asked about (ADR 0312,
        // step 6b).
        if self.ask_stop_left_host(key) {
            return;
        }
        let Some(session) = self.hosting.table().get(key) else {
            return;
        };
        let state = self.watch.known.get(&key).map(|known| known.state);
        let busy = matches!(state, Some(State::Working | State::NeedsInput(_)));
        if let Some(state) = state.filter(|_| busy) {
            let question = format!("Session {} is {state}; hang it up?", session.name);
            match self.editor.ask(question, "session-stop") {
                Ok(prompt) => self.watch.stop = Some((prompt, key, shared)),
                Err(e) => self.editor.error(e.to_string()),
            }
            return;
        }
        self.hang_up_on_row(key, shared);
    }

    /// Sends the hang-up to session `key`'s terminal: oso stopped it, so its end is no failure.
    /// A worktree's removal stops the worktree's idle sessions so too (ADR 0121 step 4).
    pub(in crate::app) fn hang_up_session(&mut self, key: SessionKey) {
        if !self.stop_quietly(key) {
            self.editor.message("That session does not run");
        }
    }

    /// As [`App::hang_up_session`], saying nothing: whether the hang-up was sent. An agent's
    /// archive stops an idle session here, outside the tools' own files, as a worktree's removal
    /// stops one through `stop_idle_sessions_in` (ADR 0179).
    pub(in crate::app) fn stop_quietly(&mut self, key: SessionKey) -> bool {
        let sent = self.hang_up_native(key) || self.hang_up_terminal(key);
        if sent {
            // oso stopped it: its end, by the signal or the closed stream, is no failure (Q8).
            self.watch.hung_up.insert(key);
        }
        sent
    }

    /// Ends native session `key` for a restart that connects it again (ADR 0181): stopped, as
    /// [`App::hang_up_session`] stops it, but not told that Remote Control is off.
    pub(in crate::app) fn stop_for_restart(&mut self, key: SessionKey) {
        if self.end_native_for_restart(key) {
            self.watch.hung_up.insert(key);
        }
    }

    /// Sends the hang-up to session `key`'s terminal, if it has one that runs: whether it did.
    /// Not noted as a stop: [`App::hang_up_session`] notes it, a switch back to native does not
    /// (ADR 0165, part 4d-2).
    pub(in crate::app) fn hang_up_terminal(&mut self, key: SessionKey) -> bool {
        let buffer = self.hosting.table().get(key).and_then(|s| s.buffer);
        let terminal = buffer
            .and_then(|buffer| self.terminals.map.get(buffer))
            .and_then(|hosted| hosted.terminal.as_ref());
        let Some(terminal) = terminal else {
            return false;
        };
        terminal.hang_up();
        true
    }

    /// Drops a stop whose question closed without a yes, so that a later `k` asks again.
    pub(in crate::app) fn drop_unasked_stop(&mut self) {
        if let Some((prompt, ..)) = self.watch.stop
            && !self.editor.prompts().iter().any(|p| p.id() == prompt)
        {
            self.watch.stop = None;
        }
    }
}

/// The buffer the tree's window shows, never the side window's `*Spaces*`: from the side
/// window, the tree's window selected last is selected first, as the tree's commands do
/// (ADR 0121). With a prompt open, the window beneath it.
pub(super) fn tree_buffer(editor: &mut Editor) -> BufferId {
    let side = editor.side_window();
    if editor.prompt().is_none() && side.is_some() && side == Some(editor.tiled().0.id()) {
        // From the side window, `C-x o` selects the tree's window selected last.
        editor.other_window(1);
    }
    editor.tiled().0.buffer()
}

impl super::Watch {
    /// Whether oso hung session `key` up, and its end has not come yet.
    pub(in crate::app) fn is_hung_up(&self, key: SessionKey) -> bool {
        self.hung_up.contains(&key)
    }

    /// Whether the person is asked whether to stop session `key`.
    pub(in crate::app) fn stop_asked(&self, key: SessionKey) -> bool {
        self.stop.is_some_and(|(_, asked, _)| asked == key)
    }
}
