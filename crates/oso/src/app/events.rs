//! The event loop's handler: sends each event from the window and from other
//! threads to the part of the app that deals with it. Events come in oso's own
//! types, `oso_platform::window`'s, from winit's adapter or the native layer (ADR 0070).
//! Each callback of the loop goes to one method of the app, here or in the concern it
//! belongs to (`open_window`, `ending`), so a window layer only translates.
//!
//! Must not depend on: what a key does or how a frame is drawn. A new event adds
//! an arm here, and its handling goes in a module beside this one.

use std::time::Instant;

use oso_platform::window::Event;
#[cfg(feature = "dev")]
use oso_platform::window::{ImeEvent, MouseAction};

use super::shell::Loop;
use super::{App, UserEvent};
use crate::emergency::Phase;

/// Whether `event` keeps what the app knows of the window true, rather than being input or a
/// frame. Missing a change of modifiers would leave Control held after a leave is taken back,
/// and every letter would then run a command.
fn keeps_state_true(event: &Event<'_>) -> bool {
    matches!(
        event,
        Event::ModifiersChanged(_) | Event::Resized { .. } | Event::ScaleFactorChanged(_)
    )
}

/// The kind of event `event` is, as a stall line names it (ADR 0279).
fn phase_of(event: &Event<'_>) -> Phase {
    match event {
        Event::Key(_) | Event::Ime(_) | Event::ModifiersChanged(_) | Event::InputSource(_) => {
            Phase::Key
        }
        Event::Mouse(_) | Event::Wheel { .. } => Phase::Mouse,
        Event::RedrawRequested => Phase::Frame,
        _ => Phase::Window,
    }
}

/// Whether `event` is a person's input: a key, text, a composition, a mouse button or the wheel.
/// A move of the pointer is none, as a window may open under one at rest.
#[cfg(feature = "dev")]
fn is_input(event: &Event<'_>) -> bool {
    match event {
        Event::Key(_) | Event::Wheel { .. } => true,
        Event::Mouse(mouse) => mouse.action != MouseAction::Moved,
        Event::Ime(ImeEvent::Preedit(text, _) | ImeEvent::Commit(text)) => !text.is_empty(),
        _ => false,
    }
}

/// Whether the window has the keyboard's focus after `event`, if it says: kept also while
/// leaving, as a leave can be taken back and a terminal's program is told (ADR 0120).
fn focus_after(event: &Event<'_>) -> Option<bool> {
    match event {
        Event::Focused => Some(true),
        Event::Unfocused => Some(false),
        _ => None,
    }
}

impl App {
    /// The window is in front again, as its event or the dev socket's `window-focus` says.
    pub(super) fn window_gained_focus(&mut self) {
        self.window_focused();
        self.look_at_motion();
        self.look_at_configuration_again();
        self.forget_flutter_looks();
        self.list_adoptable_on_focus();
        self.look_at_binary();
        self.reviews_look_now();
    }

    /// What follows every event, before the next is read: the input method's part, then the
    /// agent channel's (ADR 0069, ADR 0085).
    pub(super) fn after_event(&mut self, event_loop: &Loop<'_>) {
        // First: what follows places pages and sizes terminals by the cells (ADR 0324).
        self.sync_font();
        self.sync_ime_after_event(event_loop);
        // What commands asked of dictation, and its text once a composition ended (ADR 0175).
        self.sync_dictation();
        // What commands asked of jejeje (ADR 0191). Before the browser's: a submit's language,
        // picked in its prompt, is taken here before `sync_submission` sees the prompt closed.
        self.sync_jejeje();
        // And of Flutter (ADR 0343).
        self.sync_flutter();
        // And of the devices (ADR 0357).
        #[cfg(target_os = "macos")]
        self.sync_devices();
        // What commands asked of a file's previews, and what an edit or a move changed (ADR 0360).
        self.sync_previews();
        // What the lists of search results asked (ADR 0368).
        self.sync_results();
        // What `diff-goto-source` asked to look for (ADR 0334).
        self.serve_diff_visits();
        // The conflicts smerge-mode asked to find again (ADR 0335).
        self.serve_conflict_scans();
        // What commands asked of enghi (ADR 0191).
        self.sync_enghi();
        // What `compile` and the errors' commands asked (ADR 0361).
        self.sync_compiles();
        // What `M-!`, `M-&` and their keys asked, and commands whose buffer went (ADR 0261).
        self.sync_shell_commands();
        // What the tangle commands asked (ADR 0228).
        self.sync_tangle();
        // What image-mode's keys asked of its views (ADR 0231).
        self.sync_images();
        // The picture viewer, once its float closed or its next picture loaded (ADR 0325).
        self.sync_viewer();
        // The outlines Org's visibility commands asked for, of buffers too large to read
        // here (ADR 0228, step 10).
        self.sync_org_outlines();
        // What commands asked of the browser: its updater, an install, CEF, and its pages'
        // places after a resize (ADR 0206).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.sync_browser();
        // What the person's events changed is looked at before the agent channel's turn, so
        // that what the channel changes is told apart (ADR 0127).
        self.sync_git(false, false);
        // A native session's permission question takes its answer before any other agent
        // question opens, as opening one forgets the last `y`, and opens only once theirs are
        // taken (ADR 0165, step 2).
        self.sync_permissions();
        self.sync_agent();
        self.sync_previews_unasked();
        self.sync_restart();
        self.sync_sessions();
        self.sync_reviews();
        self.sync_git(false, true);
        self.gits.by_agent = false;
        // Before the terminals' and the native sessions': they see the buffers it closed.
        self.sync_archived_buffers();
        self.sync_terminals();
        // After the terminals: a TUI's end is said as its handle is dropped, and its session
        // is taken back natively only now (ADR 0165, part 4d-2), before its native sync.
        self.take_back_due();
        self.sync_native_sessions();
        // After both: a finish waits for the sessions it stopped to end (ADR 0275).
        self.sync_finish();
        self.sync_servers();
        // After the servers', which take its prompts' answers: a prompt of the binding of an Xcode
        // project that closed with none ends it (ADR 0346).
        self.sync_xcode();
        self.sync_pane_directory();
        // After what may change what its window shows.
        self.sync_requests();
        // Once for all the changes the event made to the sessions (ADR 0121).
        self.save_sessions();
        // And to the recent files (ADR 0148).
        self.sync_recent_files();
        self.sync_prompt_history();
        // What the person chose from the completion popup (ADR 0295).
        self.sync_completion_history();
        // At once, not at the next wait: a buffer that turned secret gets no slice after this.
        self.drop_syntax();
        // After what may have changed the layout: the resize pointer's areas (ADR 0298).
        self.show_edge_pointer();
    }

    /// A thread sent the event loop something.
    #[expect(clippy::too_many_lines, reason = "one arm for each event")]
    pub(super) fn handle_user_event(&mut self, event_loop: &Loop<'_>, event: UserEvent) {
        let _busy = self.emergency.busy(Phase::Thread);
        self.begin_logging();
        // The dev socket's keys stand for the person's.
        #[cfg(feature = "dev")]
        let by_person = matches!(event, UserEvent::Control(_));
        #[cfg(not(feature = "dev"))]
        let by_person = false;
        match event {
            UserEvent::Load(buffer) => self.load_updated(buffer),
            UserEvent::Save(report) => self.save_ended(event_loop, report),
            UserEvent::Watch => self.watch_reported(),
            UserEvent::Configuration => self.configuration_reported(),
            UserEvent::UtcOffset(offset) => self.editor.set_utc_offset(offset),
            UserEvent::FontsListed(number, families) => self.fonts_listed(number, families),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            UserEvent::Browser(told) => self.browser_told(told),
            UserEvent::EmergencyNotice(notice) => self.emergency_notice(notice),
            UserEvent::Copies(event) => self.copies_event(event),
            UserEvent::Clipboard(event) => self.clipboard_event(event_loop, event),
            UserEvent::Dictation(generation, event) => self.dictation_event(generation, event),
            UserEvent::DictationFix(id, answer) => self.dictation_fixed(id, answer),
            UserEvent::DictationForgot(forgot) => self.dictation_forgot(forgot),
            UserEvent::PromptHistory(event) => self.prompt_history_event(event),
            UserEvent::CompletionHistory(event) => self.completion_history_event(event),
            UserEvent::TranscriptVisit(done) => self.transcript_visit_done(done),
            UserEvent::SomebodyThere(there) => self.sound_answered(there),
            UserEvent::SoundEnded { tried, played } => self.sound_ended(tried, played),
            UserEvent::DiffVisit(done) => self.diff_visit_done(done),
            UserEvent::ConflictScan(done) => self.conflict_scan_done(done),
            #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
            UserEvent::AddressOpened { said, withheld } => {
                self.say_address(said, withheld);
                self.request_redraw();
            }
            UserEvent::DictationLog(text, forgets) => self.show_dictation_log(text, forgets),
            UserEvent::Jejeje(done) => self.jejeje_done(done),
            UserEvent::Flutter(done) => self.flutter_done(done),
            #[cfg(target_os = "macos")]
            UserEvent::Device(done) => self.device_told(done),
            UserEvent::Preview(done) => self.preview_done(done),
            UserEvent::Xcode(done) => self.xcode_done(done),
            UserEvent::Shell(event) => self.shell_event(event),
            UserEvent::RunPlace(looked) => self.run_place_looked(looked),
            UserEvent::RunListed(listed) => self.run_errors_listed(listed),
            UserEvent::Enghi(done) => self.enghi_done(done),
            UserEvent::Tangle(done) => self.tangle_done(event_loop, done),
            UserEvent::OrgOutline(read) => self.org_outline_read(*read),
            UserEvent::UsageProbed(probed) => self.usage_probed(probed),
            UserEvent::Trim(report) => self.trim_reported(report),
            UserEvent::Search(report) => self.isearch_reported(report),
            UserEvent::Wrap(report) => self.wrap_reported(report),
            UserEvent::Viewed => self.viewed(),
            UserEvent::NotViewed(slot, not_asked) => self.not_viewed(slot, not_asked),
            UserEvent::PictureFound(found) => self.picture_found(*found),
            UserEvent::PdfOpened(said) => self.pdf_opened(said),
            UserEvent::Syntax(report) => self.syntax_reported(report),
            // `before_waiting` asks for the job again.
            UserEvent::WrapLost => {}
            UserEvent::Completion(report) => self.completion_reported(event_loop, report),
            UserEvent::CompletionFailed => self.completion_failed(),
            UserEvent::Listed => self.listed(),
            UserEvent::FileOps => self.file_ops_reported(),
            UserEvent::OpenedExternally(done) => self.opened_externally(*done),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            UserEvent::FilePageChecked(checked) => self.file_page_checked(checked),
            UserEvent::Projects => self.projects_found(),
            UserEvent::EditorConfig => self.editorconfigs_read(),
            UserEvent::Migemo(read) => self.migemo_dictionary_read(*read),
            UserEvent::Walked(walked) => self.walked(event_loop, walked),
            UserEvent::Scanned(scanned) => self.scanned(scanned),
            UserEvent::Grepped(found) => self.grepped(event_loop, found),
            UserEvent::LinesFound(found) => self.lines_found(event_loop, found),
            UserEvent::ResultsFound(found) => self.results_found(*found),
            UserEvent::Applying(number, step) => self.applying_stepped(number, *step),
            UserEvent::Previewed(read) => self.previewed(read),
            UserEvent::Conversations(report) => self.conversations_reported(event_loop, report),
            UserEvent::DiagnosticsListed(rows) => self.diagnostics_listed(rows),
            UserEvent::XrefsListed(generation, rows) => self.xrefs_listed(generation, rows),
            UserEvent::Looked(number, found) => self.places_looked_at(number, found),
            UserEvent::RenamePreviewed(generation, built, parts) => {
                self.rename_previewed(generation, built, parts);
                self.step_rename();
            }
            UserEvent::Trust => self.trust_reported(),
            #[cfg(feature = "dev")]
            UserEvent::Control(request) => self.handle_control(event_loop, request),
            UserEvent::Agent(request) => self.handle_agent(event_loop, request),
            UserEvent::AgentStarted(started) => self.agent_started(started),
            UserEvent::AgentPicture(row) => self.agent_picture_ended(&row),
            UserEvent::AgentOutline(row) => self.agent_log_often(row),
            UserEvent::SessionSocket(request) => self.handle_session_socket(request),
            UserEvent::SessionSocketStarted(started) => self.sessions_socket_started(started),
            UserEvent::Sessions(out) => self.sessions_reported(out),
            UserEvent::SessionStart(report) => self.session_start_reported(report),
            UserEvent::NativeSession(key, out) => self.native_reported(key, out),
            UserEvent::NativeAdopted(key, stream) => self.native_adopted(key, *stream),
            #[cfg(unix)]
            UserEvent::EarlierRead(key, number, read) => self.earlier_read(key, number, *read),
            #[cfg(unix)]
            UserEvent::HostsFound(found, names, restarted) => {
                self.names_taken(names);
                self.hosts_found(*found, restarted);
            }
            #[cfg(unix)]
            UserEvent::HostsEnded(ended) => self.hosts_unfinished(ended),
            #[cfg(unix)]
            UserEvent::HostAttached(pid, found, names) => {
                self.names_taken(names);
                self.host_attached(pid, *found);
            }
            #[cfg(unix)]
            UserEvent::HostsListed(token, listed) => self.hosts_listed(token, *listed),
            UserEvent::StoppedPast(key, past) => self.native_stopped_past(key, *past),
            UserEvent::RemoteLooked(looked) => self.remote_looked(looked),
            UserEvent::ImageKept(key, kept) => self.image_kept(key, *kept),
            UserEvent::PicturesKept(key, kept, lost) => self.pictures_kept(key, kept, lost),
            UserEvent::SentFiles(key, id, files) => self.sent_files_read(key, &id, *files),
            UserEvent::Adoptable(found) => self.adoptable_found(*found),
            UserEvent::SessionTitles(found) => self.session_titles_found(*found),
            UserEvent::MoveLooked(token, found) => self.move_looked(token, *found),
            UserEvent::ArchiveLooked(token, found) => self.archive_looked(token, *found),
            UserEvent::SpaceCloseLooked(token, found) => self.space_close_looked(token, found),
            UserEvent::MoveWaited(token, step) => self.move_waited(token, step),
            UserEvent::SessionChanges(key, changed) => self.session_changes(key, changed),
            UserEvent::Worktree(report) => self.worktree_reported(event_loop, *report),
            UserEvent::Review(event) => self.review_reported(event),
            UserEvent::Git(event) => self.git_reported(event),
            UserEvent::Graph(event) => self.graph_reported(event),
            UserEvent::Blame(event) => self.blame_reported(event),
            UserEvent::Pr(event) => self.pr_reported(event),
            UserEvent::Servers => self.servers_reported(),
            UserEvent::GitRun(event) => self.git_run_reported(event),
            UserEvent::Terminal(buffer) => self.terminal_ready(buffer),
            UserEvent::TerminalStarted(started) => self.terminal_started(*started),
            UserEvent::TerminalCopy(built) => self.copy_built(*built),
            UserEvent::TerminalLink(looked) => self.terminal_link_looked(looked),
            UserEvent::Carry(event) => self.carry_event(event),
            UserEvent::Restart(asked) => self.restart_asked(event_loop, asked),
            UserEvent::BinaryChanged(found) => self.binary_found(&found),
            UserEvent::RestartLooked(token, looked) => self.restart_looked(token, *looked),
            // `after_event` looks at the deadlines.
            UserEvent::AgentDeadline => {}
        }
        // Before `after_event` takes a move for the person's, who alone has a preview drawn
        // (ADR 0360).
        if !by_person {
            self.sync_previews_unasked();
        }
        self.after_event(event_loop);
        self.note_logging();
    }

    /// What the startup check found: that emergency copies could not be kept, or that the last
    /// run crashed or hung. Said, and logged at the one level that reaches a terminal with no
    /// `RUST_LOG`.
    fn emergency_notice(&mut self, notice: String) {
        log::error!("{}", notice.escape_debug());
        self.editor.message(notice);
    }

    /// The UI thread is back from a hang the watchdog wrote copies for: they are removed, and
    /// the person is told, as the log may reach nobody (ADR 0279).
    fn say_if_a_hang_ended(&mut self) {
        if let Some(said) = self.emergency.hang_ended() {
            log::error!("{said}");
            self.editor.message(said);
        }
    }

    /// The event loop is about to wait for the next events.
    pub(super) fn before_waiting(&mut self, event_loop: &Loop<'_>) {
        let _busy = self.emergency.busy(Phase::TurnEnd);
        self.begin_logging();
        self.say_if_a_hang_ended();
        self.check_leaving(event_loop);
        self.scan_if_a_file_has_loaded();
        // Before the projects, whose worktrees are checked against the record as it is now.
        self.write_trust();
        self.find_projects();
        self.read_editorconfigs();
        self.read_migemo_dictionary_if_wanted();
        self.check_disk();
        self.free_replaced_keymap();
        // A load may have grown the buffer under isearch.
        self.start_searches();
        // A prompt closed outside a command, as an agent's question, may have uncovered a
        // project's search that looks again with a new dictionary (ADR 0116).
        self.start_project_search();
        // `!` replaces a slice a turn, an undo of a large step goes on (ADR 0119), and a
        // keyboard macro replays a little (ADR 0113).
        self.run_slices(event_loop);
        // Commands, a resize or a load may have left rows to wrap.
        self.start_wraps();
        // And text to highlight, or buffers to drop.
        self.start_syntax();
        self.add_quiet_walk(event_loop);
        self.start_completions(event_loop);
        // `M-g d` may have opened its list, whose rows are built off this thread.
        self.start_diagnostics_list();
        // Rows that came, or a move, may have selected another row to preview.
        self.start_preview_read();
        // A list built here after a listing ends a wait with no report.
        self.run_held_completion(event_loop);
        self.run_held_for_project(event_loop);
        // CEF starts here, when no event waits and input has paused (ADR 0206, E9, B5c).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.start_browser_when_idle(event_loop);
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.browser_install_due();
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.update_mark_due();
        self.start_mark_due();
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.page_shots_due();
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.page_calls_due();
        self.take_hidden_snapshots();
        self.handover_due();
        self.sessions_due();
        self.notice_due();
        self.ask_for_a_frame_if_status_changed();
        self.draw_flash_if_due();
        self.done_word_due();
        self.show_jump_labels_if_due();
        self.show_key_list_if_due();
        self.diagnostic_at_point_if_due();
        self.going_on_if_due();
        self.xrefs_if_due();
        self.completion_if_due();
        self.inlay_hints_if_due();
        self.review_layout_due();
        self.image_refit_due();
        self.image_frame_due();
        self.preview_due();
        #[cfg(target_os = "macos")]
        self.devices_due();
        self.review_watch_due();
        self.review_ask_due();
        self.add_dirs_due(std::time::Instant::now());
        self.space_closes_due();
        self.held_starts_due();
        self.wakes_due();
        self.sync_restart_resumes();
        self.stopped_pasts_due();
        self.dictation_watches_due();
        self.quit_if_idle(event_loop);
        self.restart_if_idle(event_loop);
        // Last, once every deadline is known.
        self.set_wake(event_loop);
        self.note_logging();
    }

    /// An event from the window.
    pub(super) fn handle_window_event(&mut self, event_loop: &Loop<'_>, event: Event<'_>) {
        let _busy = self.emergency.busy(phase_of(&event));
        self.begin_logging();
        if let Some(focused) = focus_after(&event) {
            self.terminals.focused = focused;
            self.note_window_in_front(focused);
            // Before the next frame, so that focus draws opaque at once (ADR 0257).
            self.apply_translucency();
            // The card in use's edge is the focused one only while oso has the focus (ADR 0298).
            self.request_redraw();
        }
        if let Event::Occluded(hidden) = event {
            self.note_window_hidden(hidden);
        }
        // An exit only sets a flag, and the loop still delivers what is queued. Input
        // handled now, by any path, would be lost with the process. But a leave can be
        // taken back, so what the window's state depends on still counts.
        if self.view.is_none() || (self.is_leaving(event_loop) && !keeps_state_true(&event)) {
            return;
        }

        #[cfg(feature = "dev")]
        {
            self.window_input |= is_input(&event);
        }
        // A key, the input method, the wheel or the mouse holds CEF's start back (ADR 0206,
        // B5c); a move of the pointer that did nothing returns before it counts, and oso's own
        // turning the IME off is no input of the person's.
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        let input = match &event {
            Event::Key(_) | Event::Wheel { .. } | Event::Mouse(_) => true,
            Event::Ime(ime) => self.persons_ime_event(ime),
            _ => false,
        };
        let frame = matches!(event, Event::RedrawRequested);
        match event {
            // ---- Close window ----
            Event::CloseRequested => self.close_requested(event_loop),

            // ---- Resize ----
            Event::Resized { width, height } => self.resize(width, height),

            // ---- Moved to a display with another scale: reload the font ----
            Event::ScaleFactorChanged(scale_factor) => self.set_scale(scale_factor),

            // ---- Visible again: frames skipped while occluded need a redraw ----
            Event::Occluded(false) => {
                self.sessions_occluded(false);
                self.reviews_occluded(false);
                self.request_redraw();
            }

            // ---- In front again: another program may have changed open files ----
            Event::Focused => self.window_gained_focus(),

            // ---- Elsewhere: kept above, for a terminal's program that asks (ADR 0120); a
            // drag ends, as its release may go to another program ----
            Event::Unfocused => self.end_drag(),

            // ---- Redraw ----
            Event::RedrawRequested => self.draw_frame(),

            // ---- Mouse wheel and trackpad ----
            Event::Wheel { delta, at } => {
                self.handle_wheel(delta, at);
            }

            // ---- Mouse buttons and the pointer (ADR 0120, step 4b-2) ----
            // A move that did nothing, as most do, needs nothing after it.
            Event::Mouse(mouse) => {
                if !self.handle_mouse(mouse) {
                    self.note_logging();
                    return;
                }
            }

            // ---- Keyboard input ----
            Event::ModifiersChanged(held) => self.set_modifiers(held),
            Event::Key(input) => self.handle_key_event(event_loop, &input),

            // ---- Input method ----
            Event::Ime(ime) => {
                let redraw = self.ime_event(event_loop, ime);
                self.key_frame(redraw);
            }

            // A flash ends with the window out of sight (ADR 0097).
            Event::Occluded(true) => {
                self.sessions_occluded(true);
                self.reviews_occluded(true);
                self.end_flash();
                self.end_motion();
            }
            Event::InputSource(source) => self.input_source_chosen(source),
            Event::Other => {}
        }
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        if input {
            self.note_browser_input();
        }
        self.after_event(event_loop);
        // The loop waits right after a frame, whose marks may have set when they move next.
        if frame {
            self.set_wake(event_loop);
        }
        self.note_logging();
    }
}

/// The earliest of `deadlines`, or none.
fn earliest(deadlines: impl IntoIterator<Item = Option<Instant>>) -> Option<Instant> {
    deadlines.into_iter().flatten().min()
}

impl App {
    /// Sets when the event loop wakes with no event: the earliest of the deadlines it is told
    /// to wake for, or never (ADR 0097). The only place that sets it, as `wake_at` holds one
    /// deadline and a second caller would cancel the first's. The agent channel's opens
    /// wake it through an event of their own.
    pub(super) fn set_wake(&self, event_loop: &Loop<'_>) {
        // A frame owed while the frame gate is shut (ADR 0258).
        let frame = self
            .view
            .as_ref()
            .and_then(|view| view.window.pace_frames());
        let deadlines = [
            frame,
            self.leaving.next_wake(),
            self.tangle_exit_deadline(),
            self.clipboard_exit_deadline(),
            self.flash.next_wake(),
            self.done_word.next_wake(),
            self.notice.next_wake(),
            self.jump_timer.next_wake(),
            self.key_list_timer.next_wake(),
            self.diagnostic_at_point_deadline(),
            self.going_on_deadline(),
            self.xrefs_deadline(),
            self.completion_deadline(),
            self.inlay_hints_deadline(),
            self.save_format_deadline(),
            self.code_actions_deadline(),
            self.reload_deadline(),
            self.quiet_walk_deadline(),
            self.slice_deadline(),
            self.hidden_terminals_deadline(),
            self.sessions_deadline(),
            self.review_layout_deadline(),
            self.image_refit_deadline(),
            self.image_frame_deadline(),
            self.preview_deadline(),
            #[cfg(target_os = "macos")]
            self.devices_deadline(),
            self.review_watch_deadline(),
            self.review_ask_deadline(),
            self.add_dirs_deadline(),
            self.handover_deadline(),
            self.idle_quit.next_wake(),
            self.restart_wait_deadline(),
            self.held_starts_deadline(),
            self.wakes_deadline(),
            self.start_mark_deadline(),
            self.opencode_deadline(),
            self.hosting.natives.restart_resumes_deadline(),
            self.dictation_watch_deadline(),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            self.browser_start_deadline(),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            self.browser_install_deadline(),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            self.update_mark_deadline(),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            self.page_shots_deadline(),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            self.page_calls_deadline(),
        ];
        match earliest(deadlines) {
            Some(deadline) => event_loop.wake_at(deadline),
            None => event_loop.sleep_when_idle(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{earliest, focus_after, keeps_state_true};
    use oso_platform::window::{Event, Held};

    /// What a flow fails by: anything that types, clicks or scrolls, and nothing a window gets
    /// with nobody at it.
    #[cfg(feature = "dev")]
    #[test]
    fn input_is_a_key_text_a_button_or_the_wheel() {
        use super::is_input;
        use oso_platform::window::{
            ImeEvent, KeyInput, Mouse, MouseAction, MouseButton, Position, SystemKey, Wheel,
        };
        let mouse = |action| {
            let at = Position { x: 1.0, y: 1.0 };
            let held = Held::NONE;
            Event::Mouse(Mouse { action, at, held })
        };
        let preedit = |text: &str| Event::Ime(ImeEvent::Preedit(text.to_owned(), None));
        let (key, base) = (SystemKey::Character("x"), SystemKey::Character("x"));
        let key = KeyInput {
            key,
            base,
            repeat: false,
        };
        assert!(is_input(&Event::Key(key)));
        assert!(is_input(&preedit("か")));
        assert!(is_input(&Event::Ime(ImeEvent::Commit("か".to_owned()))));
        assert!(is_input(&mouse(MouseAction::Press(MouseButton::Left))));
        let delta = Wheel::Lines { x: 0.0, y: 1.0 };
        assert!(is_input(&Event::Wheel { delta, at: None }));
        // A window that opens under the pointer, and oso's own end of a composition.
        assert!(!is_input(&mouse(MouseAction::Moved)));
        assert!(!is_input(&preedit("")));
        assert!(!is_input(&Event::Ime(ImeEvent::Disabled)));
        assert!(!is_input(&Event::ModifiersChanged(Held::NONE)));
        assert!(!is_input(&Event::Focused));
        assert!(!is_input(&Event::RedrawRequested));
    }

    #[test]
    fn only_what_keeps_the_windows_state_true_passes_while_leaving() {
        assert!(keeps_state_true(&Event::ModifiersChanged(Held::NONE)));
        assert!(keeps_state_true(&Event::Resized {
            width: 1,
            height: 1
        }));
        assert!(keeps_state_true(&Event::ScaleFactorChanged(2.0)));
        assert!(!keeps_state_true(&Event::RedrawRequested));
        assert!(!keeps_state_true(&Event::CloseRequested));
        assert!(!keeps_state_true(&Event::Other));
        assert!(
            !keeps_state_true(&Event::Focused),
            "kept by `focus_after` instead"
        );
    }

    #[test]
    fn focus_is_kept_whether_leaving_or_not() {
        assert_eq!(focus_after(&Event::Focused), Some(true));
        assert_eq!(focus_after(&Event::Unfocused), Some(false));
        assert_eq!(focus_after(&Event::RedrawRequested), None);
    }

    #[test]
    fn the_wake_is_the_earliest_deadline_or_none() {
        let now = std::time::Instant::now();
        let later = now + std::time::Duration::from_secs(1);
        assert_eq!(earliest([Some(later), None, Some(now)]), Some(now));
        assert_eq!(earliest([None, Some(later)]), Some(later));
        assert_eq!(earliest([None, None]), None);
    }
}
