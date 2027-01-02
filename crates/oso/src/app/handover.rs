//! Restarts on the UI thread, `oso dev`'s and `oso-restart`'s: exporting the state and the
//! texts it carries, and taking over from the instance that exported one (ADR 0047, ADR 0055,
//! ADR 0090, ADR 0133). The import, taking over, is `import`'s.
//!
//! Must not depend on: sockets or threads. The handoff's carry jobs copy and build the
//! texts off this thread, and this only clones ropes and installs what they built.

mod import;

use std::sync::mpsc;

use oso_core::buffer::BufferId;
use serde_json::{Value, json};

use super::App;
use super::restart::Ends;
use crate::carry::{self, pieces};
use crate::carry::{Op, Passed, Reply};

/// What a restart keeps on the UI thread.
#[derive(Default)]
pub(super) struct Handover {
    /// Positions handed over from the previous instance, each window's, until their files
    /// have loaded (ADR 0112).
    pub(super) restore: Vec<carry::Restore>,
    /// How many states this instance has exported, which names the latest.
    pub(super) exports: u64,
    /// The texts the latest export carries, for `export-text`.
    pub(super) exported: Option<pieces::Exported>,
    /// The texts `import-text` has brought for the import that follows.
    staging: pieces::Staging,
    /// The reply to an import that waits for its carried buffers to be judged.
    import: Option<ImportReply>,
    /// Terminals going to the next instance (ADR 0120, step 11).
    pub(super) going: super::terminals::carry::Going,
    /// Terminals the import carried, until their masters come.
    pub(super) coming: super::terminals::Coming,
    /// The instances this one took over from, the newest last, at most 16: what a session's
    /// bridge pinned to one of them looks for (ADR 0121).
    pub(super) follows: Vec<u32>,
    /// The new instance the export under way is for takes native sessions' drafts (ADR 0165,
    /// "Drafts across `oso-restart`").
    takes_drafts: bool,
    /// It takes the output of their shell commands (ADR 0374).
    takes_outputs: bool,
}

/// An import's reply, held until every carried buffer has a verdict.
struct ImportReply {
    reply: mpsc::Sender<Reply>,
    result: Value,
    judging: Vec<BufferId>,
}

/// How long an export waits for the reviews to be saved.
const REVIEWS_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

impl App {
    /// The OS window's place and size, if there is a window.
    pub(super) fn frame(&self) -> Option<carry::Frame> {
        let window = &self.view.as_ref()?.window;
        let (width, height) = window.inner_size();
        Some(carry::Frame {
            position: window.outer_position(),
            width,
            height,
        })
    }

    /// `export-state`: the state, with an O(1) snapshot of each text it carries kept for
    /// `export-text`, replacing the one before.
    pub(super) fn export_state(&mut self) -> Reply {
        self.resume_terminals();
        self.save_reviews_for_export();
        let (mut state, exported) = self.export_texts(None)?;
        self.add_natives(&mut state);
        self.add_float_at(&mut state);
        self.add_agent_restarts(&mut state);
        self.keep_export(exported);
        Ok(state)
    }

    /// Adds to the exported `state` what it says of the native sessions: last, as they never refuse
    /// the restart (ADR 0165, part 4c), and the windows after all else (part 4c-2).
    pub(super) fn add_natives(&mut self, state: &mut Value) {
        // Those of this very event too.
        self.keep_turn_ends();
        carry::natives::add(state, &self.native_resumes());
        carry::natives::add_turned_off(state, &self.remote_turned_off());
        carry::native_windows::add(state, &self.editor, &self.native_transcripts());
        carry::native_composers::add(state, &self.editor, &self.drafts_to_carry());
        // The wakes that wait, which never refuse it either (ADR 0302, section 8).
        carry::wakes::add(state, &self.wakes_to_carry());
        // Nor do the messages of agents that wait (ADR 0370, section 7).
        carry::letters::add(state, &self.letters_to_carry());
        // Nor what sessions told the person and nobody has seen (ADR 0393).
        carry::notices::add(state, &self.notices_to_carry());
        // Nor what the projects' runs left (ADR 0361, step 8c).
        carry::runs::add(state, &self.runs_to_carry());
        self.tell_exported_ends();
    }

    /// Adds to the exported `state` where the floating terminals show (ADR 0202), and the one
    /// shown last (ADR 0297), which the next instance keeps.
    pub(super) fn add_float_at(&self, state: &mut Value) {
        carry::add_float_at(state, self.terminals.float_at.name());
        carry::add_float_last(state, &self.float_lasts());
    }

    /// The state and the texts it carries, numbered as the next export; `terminals` the
    /// running terminals it carries too, which the caller adds.
    pub(super) fn export_texts(
        &self,
        terminals: Option<(&[BufferId], usize)>,
    ) -> Result<(Value, pieces::Exported), String> {
        // What a native session's queue holds is lost by a restart: it is refused instead.
        self.refuse_unsent_queues()?;
        let reviews = self.reviews_to_hand_over();
        let drafts = self.handover.takes_drafts.then(|| self.drafts_to_carry());
        let outputs = self.outputs_to_carry(self.handover.takes_outputs)?;
        let (mut state, exported) = carry::export(
            &self.editor,
            self.dispatcher.pending_to_carry(),
            self.frame(),
            &self.handover.restore,
            self.handover.exports + 1,
            terminals,
            &reviews,
            drafts.as_deref(),
            &outputs,
        )?;
        carry::native_outputs::add_held(&mut state, self.outputs_held());
        // The page buffers, as their addresses and titles (ADR 0206, B2c).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.carry_pages(&mut state);
        // The devices' buffers (ADR 0357).
        #[cfg(target_os = "macos")]
        self.carry_devices(&mut state);
        // The other sides' browser areas, whose pages are carried now (ADR 0253).
        let away: Vec<(String, oso_core::editor::AreaLayout)> = (self.watch.spaces().away_areas())
            .into_iter()
            .map(|(side, area)| (side.key().to_owned(), area))
            .collect();
        carry::area::add_away(&mut state, &away);
        // The hosts' icons, last, in the room the rest leaves (ADR 0253, "Icons").
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.carry_icons(&mut state);
        Ok((state, exported))
    }

    /// The reviews are on disk before the next instance opens them again (ADR 0122, step 6;
    /// ADR 0184), waited for at most [`REVIEWS_WAIT`], only when one was handed over now: an
    /// export with terminals or without.
    pub(in crate::app) fn save_reviews_for_export(&mut self) {
        if self.hand_review_saves() {
            self.wait_review_saves(REVIEWS_WAIT);
        }
    }

    /// Keeps `exported` for `export-text`, as the latest export, dropping the one before.
    pub(super) fn keep_export(&mut self, exported: pieces::Exported) {
        self.handover.exports = exported.number();
        pieces::drop_later(self.handover.exported.replace(exported));
    }

    /// The methods of a restart but `exit`: their reply, if it is ready now.
    pub(super) fn answer_restart(
        &mut self,
        op: Op,
        reply: mpsc::Sender<Reply>,
        passed: Passed,
    ) -> Option<(mpsc::Sender<Reply>, Reply)> {
        if let Op::ExportState {
            native_drafts,
            native_outputs,
            ..
        } = &op
        {
            self.handover.takes_drafts = *native_drafts;
            self.handover.takes_outputs = *native_outputs;
        }
        let result = match op {
            Op::ExportState { library: None, .. } => self.export_state(),
            // Both orders ask for terminals of a build that takes native sessions over.
            Op::ExportState {
                library: Some(library),
                native_pipes,
                session_hosts,
                ..
            } => {
                let asked = (library.as_str(), native_pipes, session_hosts);
                return self.export_with_terminals(asked, passed.parent, reply);
            }
            op @ (Op::ExportText { .. } | Op::ImportText(_)) => {
                return self.carry_text(op, reply, passed.parent);
            }
            // Only the pair asks, as the parent: the hosts are the new instance's to look at (ADR
            // 0312).
            Op::NativeHosts if passed.parent => Ok(self.native_hosts()),
            Op::HostsLooked(looks) if passed.parent => {
                self.hosts_looked(&looks);
                Ok(Value::Null)
            }
            Op::NativeHosts | Op::HostsLooked(_) => Err("only the parent asks of hosts".into()),
            Op::HandOverTerminals { generation } => self.hand_over_terminals(generation, &passed),
            Op::ImportTerminals { count } => self.before_gone(count, passed),
            // A session's pipes come only from the process that started this instance, as the
            // masters do (ADR 0281).
            Op::ImportPipes { first, count } => self.native_pipes_imported(first, count, passed),
            // A session's pipes go only to the process that started this instance.
            Op::HandOverPipes {
                generation,
                first,
                count,
            } => self.hand_over_pipes((generation, first, count), &passed),
            #[cfg(feature = "dev")]
            Op::CheckHandover { terminals } => self.check_handover(terminals, passed.parent),
            Op::ImportState(state) => {
                return self.answer_import(*state, reply, passed.parent);
            }
        };
        Some((reply, result))
    }

    /// `import-terminals`: the instance before has gone, with `count` the masters of the
    /// terminals the import carried, or stays (`None`). The native sessions the import named
    /// resume here once it has gone (ADR 0165, part 4c), with no terminal too (a count of 0),
    /// and stay stopped otherwise, or if the masters do not match.
    fn before_gone(&mut self, count: Option<usize>, passed: Passed) -> Reply {
        let parent = passed.parent;
        let (terminals, natives) = (self.terminals_waiting(), self.natives_waiting());
        let taken = self.import_terminals(count, passed);
        if parent {
            let gone = count.is_some() && taken.is_ok();
            self.natives_before_gone(gone);
            if !gone {
                self.say_carried_given_up(terminals, natives);
            }
        }
        taken
    }

    /// Says that what was carried here was given up, the restart's thread having found it
    /// could not take it over (ADR 0296), if anything was.
    fn say_carried_given_up(&mut self, terminals: usize, natives: usize) {
        let lost: Vec<String> = [(terminals, "terminal"), (natives, "claude session")]
            .into_iter()
            .filter(|&(count, _)| count > 0)
            .map(|(count, what)| counted(count, what))
            .collect();
        if !lost.is_empty() {
            self.editor.error(format!(
                "oso-restart: could not take over {} from the oso before: the terminals keep \
                 their last screen and the sessions stay stopped",
                lost.join(" and ")
            ));
        }
    }

    /// The exit of a restart, checked here on the UI thread, and nothing runs after it, so no
    /// edit can come between the check and the exit: if the generation is still `generation`,
    /// terminals handed over go now, as the next instance has their masters (ADR 0120, step 11;
    /// ADR 0133). Without a generation, `oso dev`'s plain `exit`.
    pub(super) fn exit_for_restart(
        &mut self,
        event_loop: &super::shell::Loop<'_>,
        generation: Option<u64>,
    ) -> Reply {
        // A queue is not in the buffers' generation: it is looked at again.
        let allowed = carry::exit_allowed(&self.editor, generation).and_then(|()| {
            if generation.is_some() {
                self.refuse_unsent_queues()?;
                // A session started during `oso-restart` would be killed part way, and its
                // conversation is not the state's (ADR 0165, part 4c).
                if self.restart_going() && self.native_runs_or_starts() {
                    return Err("a session started during the restart".into());
                }
                // So would a shell command or an app that started since, unasked. `oso dev`'s
                // handoff looked at its start.
                if self.restart_going() {
                    self.refuse_running(&self.restart.ends)?;
                }
                self.natives_may_exit()?;
                self.exit_with_terminals()
            } else {
                Ok(())
            }
        });
        if allowed.is_err() {
            // That restart is over, and its snapshot need hold no text.
            self.forget_export();
        }
        allowed.map(|()| {
            self.leave(event_loop, true);
            json!({ "exiting": true })
        })
    }

    /// `check-handover`: with `terminals`, whether the running terminals can go too, which
    /// only the parent may ask; without, a running terminal holds the restart.
    pub(super) fn check_handover(&self, terminals: bool, parent: bool) -> Reply {
        self.check_handover_ending(terminals, parent, &Ends::default())
    }

    /// [`App::check_handover`], for a restart that may end the shell commands and Flutter apps in
    /// `agreed`.
    pub(super) fn check_handover_ending(
        &self,
        terminals: bool,
        parent: bool,
        agreed: &Ends,
    ) -> Reply {
        if terminals && !parent {
            return Err(super::terminals::carry::NOT_PARENT.into());
        }
        if self.terminals_coming() {
            return Err(
                "cannot hand over: the terminals carried here wait for their masters".into(),
            );
        }
        self.refuse_unsent_queues()?;
        self.refuse_running(agreed)?;
        let answer = carry::check(&self.editor, terminals)?;
        if terminals {
            let running: Vec<BufferId> = self.editor.running_terminals().collect();
            self.terminals_may_go(&running)?;
        }
        Ok(answer)
    }

    /// What a thread of the restart of terminals found.
    pub(super) fn carry_event(&mut self, event: super::terminals::carry::CarryEvent) {
        match event {
            super::terminals::carry::CarryEvent::Encoded => self.carry_terminals(),
            super::terminals::carry::CarryEvent::Adopted(buffer, adopted) => {
                self.terminal_adopted(buffer, adopted);
            }
        }
    }

    /// Forgets the snapshot of the latest export, as the restart it was for is over.
    pub(super) fn forget_export(&mut self) {
        pieces::drop_later(self.handover.exported.take());
    }

    /// Forgets a snapshot `export-text` may no longer read, and pieces staged for an import
    /// that has stopped coming, off this thread. Run on each control request.
    pub(super) fn drop_stale_texts(&mut self) {
        if self
            .handover
            .exported
            .as_ref()
            .is_some_and(|e| e.is_stale())
        {
            self.forget_export();
        }
        self.handover.staging.drop_stale();
    }

    /// `export-text` and `import-text`. Only the lookup happens here: a background thread
    /// copies or builds the piece, and replies. Returns the reply if there is one now.
    pub(super) fn carry_text(
        &mut self,
        op: Op,
        reply: mpsc::Sender<Reply>,
        parent: bool,
    ) -> Option<(mpsc::Sender<Reply>, Reply)> {
        self.touch_carried();
        match op {
            Op::ExportText {
                export,
                item,
                offset,
            } => {
                // A terminal's state goes only to the parent (the author's choice).
                if !parent && self.is_terminal_item(export, item) {
                    let refused = super::terminals::carry::NOT_PARENT.to_owned();
                    return Some((reply, Err(refused)));
                }
                let job = self
                    .handover
                    .exported
                    .as_ref()
                    .ok_or_else(|| "nothing has been exported".to_owned())
                    .and_then(|exported| exported.piece(export, item, offset));
                match job {
                    Ok(job) => job.spawn(reply),
                    Err(message) => return Some((reply, Err(message))),
                }
            }
            Op::ImportText(piece) => self.handover.staging.spawn(piece, carry::MAX_ITEMS, reply),
            _ => return Some((reply, Err("not a method that carries text".into()))),
        }
        None
    }

    /// `dev-message`: what `oso dev` has to say, in the echo area and `*Messages*`.
    #[cfg(feature = "dev")]
    pub(super) fn dev_message(&mut self, text: String) -> Reply {
        self.editor.message(text);
        self.request_redraw();
        Ok(Value::Null)
    }
}

/// `count` of `what`, in words: `1 terminal`, `2 terminals`.
pub(in crate::app) fn counted(count: usize, what: &str) -> String {
    match count {
        1 => format!("1 {what}"),
        n => format!("{n} {what}s"),
    }
}
