//! Terminals coming over a restart, in the new instance (ADR 0120, step 11; ADR 0133): the
//! import makes each carried terminal's buffer, or takes the one its session came back in,
//! and a thread restores its engine from its state; the masters come later,
//! masters, once the instance before has gone, and each terminal reads where that one
//! stopped. A hosted session keeps its id, name, space, parent and baseline, and the agent
//! channel is on for its bridge (ADR 0121, Q20). Masters that never come leave the terminals
//! ended, their last screen kept.
//!
//! Must not depend on: sockets; the server passes the descriptors. Nothing here reads a
//! terminal's text: its state goes from the items to its thread as bytes.

use std::io;
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::rope::Rope;
use oso_platform::process::pty::Size;
use oso_term::{Adopt, Encoding, Terminal};
use serde_json::{Value, json};

use super::carry::{CarryEvent, NOT_PARENT};
use crate::app::migemo::grouped;
use crate::app::{App, UserEvent};
use crate::carry::terminals::{self, TerminalState};
use crate::carry::{Passed, Reply};

/// How long carried terminals wait for their masters after the import.
const MASTERS_TIME: Duration = Duration::from_secs(30);

/// What an import that carried terminals keeps until their masters come.
#[derive(Default)]
pub(in crate::app) struct Coming {
    /// Each carried terminal's buffer, in the state's order, and its master once it came.
    terminals: Vec<(BufferId, Option<crate::carry::fds::Fd>)>,
    since: Option<Instant>,
    /// The terminals that came without their oldest lines, and how many each lost, said once
    /// they are this instance's.
    dropped: Vec<(BufferId, usize)>,
}

impl App {
    /// Makes the buffers of the terminals an import carries, `texts` their states in
    /// base64, and starts a thread for each that restores it. Returns each one's buffer, in
    /// order, for the windows that show them.
    pub(in crate::app) fn adopt_terminals(
        &mut self,
        carried: Vec<TerminalState>,
        texts: Vec<Rope>,
    ) -> Vec<BufferId> {
        let scrollback = self.terminal_settings().scrollback;
        let palette = self.terminal_palette();
        let mut buffers = Vec::with_capacity(carried.len());
        let mut sessions = false;
        let mut dropped = Vec::new();
        for (terminal, text) in carried.into_iter().zip(texts) {
            let buffer = self.carried_buffer(&terminal);
            sessions |= terminal.session.is_some();
            if terminal.lines_dropped > 0 {
                dropped.push((buffer, terminal.lines_dropped));
            }
            self.editor.set_running(buffer, true);
            self.editor.set_agent_reads(buffer, terminal.agent_reads);
            if terminal.char_mode {
                self.dispatcher.toggle_char_mode(buffer);
            }
            let size = Size {
                rows: terminal.rows,
                columns: terminal.columns,
                width: 0,
                height: 0,
            };
            if let Some(hosted) = self.terminals.map.get_mut(buffer) {
                // The size it had: a window of another size resizes it, and the program
                // redraws.
                hosted.sized = Some(size);
                hosted.carried = terminal.pid;
            }
            let adopt = Adopt {
                state: Vec::new(),
                encoding: if terminal.snapshot {
                    Encoding::Snapshot
                } else {
                    Encoding::Escapes
                },
                size,
                scrollback,
                palette,
                pid: terminal.pid,
                started: terminal.started,
            };
            self.restore_terminal(buffer, adopt, text);
            buffers.push(buffer);
        }
        self.handover.coming = Coming {
            terminals: buffers.iter().map(|&buffer| (buffer, None)).collect(),
            since: (!buffers.is_empty()).then(Instant::now),
            dropped,
        };
        if sessions {
            self.turn_agent_channel_on_for_a_session();
            self.remember_sessions();
        }
        buffers
    }

    /// The buffer a carried terminal comes back in: its hosted session's, as the sessions
    /// take it back, else a new one.
    fn carried_buffer(&mut self, terminal: &TerminalState) -> BufferId {
        if let Some(buffer) = self.host_carried_session(terminal) {
            return buffer;
        }
        let buffer = buffer_where_started(&mut self.editor, terminal);
        // One whose session did not come back still runs its `claude`: `terminal` never
        // switches to it (ADR 0156).
        // A floating terminal's comes back as one, each of them (ADR 0202, ADR 0297); its side
        // is known once the spaces are (`resolve_carried_floats`).
        if terminal.float && terminal.is_shell() {
            self.terminals.map.add_float(buffer);
            (self.terminals.float_carried).insert(buffer, terminal.float_side.clone());
        } else if terminal.is_shell() {
            self.terminals.map.add_shell(buffer);
        } else {
            self.terminals.map.add(buffer);
        }
        // Its shell may have moved since it started, so `C-~` always types its `cd`, even to
        // where it started (ADR 0202).
        if let Some(hosted) = self.terminals.map.get_mut(buffer) {
            hosted.cd_asked = true;
        }
        buffer
    }

    /// Restores the terminal of `buffer` from `adopt` and `text`, its state in base64, on a
    /// thread: decoding and the engine's restore cost more than a frame.
    fn restore_terminal(&mut self, buffer: BufferId, mut adopt: Adopt, text: Rope) {
        let waker = self.waker.clone();
        let ready = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-adopt-terminal".into())
            .spawn(move || {
                let decoded = terminals::unbase64(&text.to_string());
                // Only the bytes are kept while the engine is restored.
                drop(text);
                let adopted = match decoded {
                    Some(state) => {
                        adopt.state = state;
                        let wake = Box::new(move || {
                            ready.send(UserEvent::Terminal(buffer));
                        });
                        Terminal::adopt(adopt, wake)
                    }
                    None => Err(io::Error::other("the terminal's state is not base64")),
                };
                waker.send(UserEvent::Carry(CarryEvent::Adopted(buffer, adopted)));
            });
        if spawned.is_err() {
            log::warn!("restart: no thread to restore a carried terminal");
            if let Some(hosted) = self.terminals.map.get_mut(buffer) {
                hosted.carried = None;
            }
        }
    }

    /// A carried terminal's thread started, or it could not be restored.
    pub(in crate::app) fn terminal_adopted(
        &mut self,
        buffer: BufferId,
        adopted: io::Result<Terminal>,
    ) {
        match adopted {
            Ok(terminal) => {
                if !self.install_terminal(buffer, terminal, &[]) {
                    return;
                }
                self.attach_masters();
            }
            Err(error) => self.terminal_failed(buffer, &error.to_string()),
        }
    }

    /// `import-terminals`: the masters of the terminals the import carried, in their order,
    /// as the instance before has gone, or, with `None`, word that they stay with it. Only the
    /// parent may bring them. With no terminal carried, a count of 0 takes none, and
    /// `handover`'s `before_gone` resumes the native sessions named then (ADR 0165, part 4c).
    pub(in crate::app) fn import_terminals(
        &mut self,
        count: Option<usize>,
        passed: Passed,
    ) -> Reply {
        if !passed.parent {
            return Err(NOT_PARENT.into());
        }
        let Some(count) = count else {
            self.abandon_terminals();
            return Ok(Value::Null);
        };
        let coming = &mut self.handover.coming;
        if count != coming.terminals.len() || passed.brought.len() != count {
            return Err(format!(
                "the import carried {} terminals, not {count}, and {} masters came",
                coming.terminals.len(),
                passed.brought.len()
            ));
        }
        if coming.terminals.iter().any(|(_, master)| master.is_some()) {
            return Err("the terminals' masters came already".into());
        }
        for ((_, master), fd) in coming.terminals.iter_mut().zip(passed.brought) {
            *master = Some(fd);
        }
        self.attach_masters();
        self.say_lines_dropped();
        self.write_follows();
        Ok(json!({ "terminals": count }))
    }

    /// Says which terminals came without their oldest lines (ADR 0133, "Scrollback that does
    /// not fit, as amended").
    fn say_lines_dropped(&mut self) {
        let dropped = std::mem::take(&mut self.handover.coming.dropped);
        let named = (dropped.into_iter())
            .filter_map(|(buffer, lines)| Some((self.editor.buffer(buffer)?.name(), lines)))
            .collect();
        if let Some(said) = dropped_said(named) {
            self.say_of_the_restart(said);
        }
    }

    /// Gives each carried terminal whose thread has started its master, once it came.
    fn attach_masters(&mut self) {
        let terminals = &mut self.terminals.map;
        self.handover
            .coming
            .terminals
            .retain_mut(|(buffer, master)| {
                let Some(terminal) = terminals.get(*buffer).and_then(|h| h.terminal.as_ref())
                else {
                    // Gone with its buffer: its master closes here.
                    return terminals.get(*buffer).is_some();
                };
                match master.take() {
                    Some(fd) => {
                        terminal.attach(fd);
                        false
                    }
                    None => true,
                }
            });
        if self.handover.coming.terminals.is_empty() {
            self.handover.coming.since = None;
        }
    }

    /// The carried terminals' masters will not come: each ends, its last screen kept.
    fn abandon_terminals(&mut self) {
        let coming = std::mem::take(&mut self.handover.coming);
        for (buffer, _) in coming.terminals {
            match self
                .terminals
                .map
                .get(buffer)
                .and_then(|hosted| hosted.terminal.as_ref())
            {
                Some(terminal) => terminal.abandon(),
                None => self.terminal_failed(buffer, "it stayed with the instance before"),
            }
        }
    }

    /// Before the event loop waits: masters that never came leave their terminals ended, and
    /// the person is told.
    pub(in crate::app) fn coming_terminals_due(&mut self) {
        if self
            .handover
            .coming
            .since
            .is_some_and(|since| since.elapsed() >= MASTERS_TIME)
        {
            log::warn!("restart: the carried terminals' masters did not come");
            let count = self.handover.coming.terminals.len();
            self.abandon_terminals();
            self.editor.error(format!(
                "oso-restart: gave up {} carried here, as their masters did not come in {} s: \
                 each keeps its last screen",
                crate::app::handover::counted(count, "terminal"),
                MASTERS_TIME.as_secs()
            ));
        }
    }

    /// The restart's thread holds the carried terminals' masters until the instance before has
    /// gone, with no time limit (ADR 0296): they no longer wait on [`MASTERS_TIME`].
    pub(in crate::app) fn carried_masters_held(&mut self) {
        self.handover.coming.since = None;
    }

    /// How many carried terminals still wait for their masters.
    pub(in crate::app) fn terminals_waiting(&self) -> usize {
        self.handover.coming.terminals.len()
    }

    /// When the event loop wakes for the carried terminals.
    pub(in crate::app) fn coming_terminals_deadline(&self) -> Option<Instant> {
        self.handover.coming.since.map(|since| since + MASTERS_TIME)
    }

    /// Whether carried terminals still wait for their masters, which holds a restart.
    pub(in crate::app) fn terminals_coming(&self) -> bool {
        !self.handover.coming.terminals.is_empty()
    }

    /// Writes the record of the instances this one took over from, for a session's bridge
    /// pinned to one of them (ADR 0121; the author's choice).
    fn write_follows(&self) {
        crate::channel::mcp::write_follows(&self.handover.follows);
    }
}

/// The buffer a carried `terminal` comes back in, unless a session took it back, standing where
/// it started, or where the session that did not come back ran, as before the restart (ADR 0141): a
/// new buffer takes the directory of the one in front here, which says nothing of it, so only a
/// state from before leaves it that.
fn buffer_where_started(editor: &mut Editor, terminal: &TerminalState) -> BufferId {
    let buffer = editor.add_terminal_buffer(&terminal.name);
    let session = (terminal.session.as_ref()).map(|session| &session.directory);
    if let Some(directory) = terminal.directory.as_ref().or(session) {
        editor.set_buffer_directory(buffer, directory.clone());
    }
    buffer
}

/// The most terminals the notice of dropped lines names, those that lost the most.
const NAMED: usize = 3;

/// What the person is told of the terminals that came without their oldest lines, each by its
/// name and how many it lost; nothing if none did.
fn dropped_said(mut dropped: Vec<(&str, usize)>) -> Option<String> {
    if dropped.is_empty() {
        return None;
    }
    dropped.sort_by_key(|&(_, lines)| std::cmp::Reverse(lines));
    let mut each: Vec<String> = (dropped.iter().take(NAMED))
        .map(|(name, lines)| format!("{name} {}", grouped(*lines)))
        .collect();
    if dropped.len() > NAMED {
        each.push(format!("and {} more", dropped.len() - NAMED));
    }
    Some(format!(
        "oso-restart: dropped the oldest lines of {} to fit: {}",
        crate::app::handover::counted(dropped.len(), "terminal"),
        each.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use oso_core::editor::Editor;

    use super::{buffer_where_started, dropped_said};
    use crate::carry::terminals::{SessionState, TerminalState};

    /// An absolute path on this system.
    fn at(name: &str) -> PathBuf {
        Path::new(if cfg!(windows) { r"C:\w" } else { "/w" }).join(name)
    }

    fn carried(directory: Option<PathBuf>) -> TerminalState {
        TerminalState {
            item: 0,
            snapshot: true,
            name: "*float-terminal*".to_owned(),
            rows: 24,
            columns: 80,
            pid: Some(4200),
            started: None,
            agent_reads: false,
            char_mode: false,
            session: None,
            shell: Some(true),
            float: true,
            float_side: None,
            directory,
            lines_dropped: 0,
        }
    }

    #[test]
    fn a_carried_terminal_stands_where_it_started_and_not_where_the_buffer_in_front_does() {
        let mut editor = Editor::default();
        let front = editor.add_listing(at("notes"));
        editor.show(front);
        let id = buffer_where_started(&mut editor, &carried(Some(at("oso/src"))));
        assert_eq!(
            editor.buffer(id).unwrap().directory(),
            Some(&*at("oso/src"))
        );
        assert_eq!(editor.default_directory(id), at("oso/src"));
        // A state from before says none: it stands where the buffer in front does, as ever.
        let old = buffer_where_started(&mut editor, &carried(None));
        assert_eq!(editor.default_directory(old), at("notes"));
    }

    #[test]
    fn a_terminal_whose_session_did_not_come_back_stands_where_the_session_ran() {
        let mut editor = Editor::default();
        let front = editor.add_listing(at("notes"));
        editor.show(front);
        let terminal = TerminalState {
            session: Some(SessionState {
                id: "0123abcd-0123-4567-89ab-0123456789ab".to_owned(),
                name: "work".to_owned(),
                directory: at("oso"),
                root: None,
                parent: None,
                origin: None,
                baseline: None,
                pinned: false,
                changed: 0,
                launched_as: None,
                bridge: None,
            }),
            ..carried(None)
        };
        let id = buffer_where_started(&mut editor, &terminal);
        assert_eq!(editor.default_directory(id), at("oso"));
    }

    #[test]
    fn the_notice_names_the_terminals_that_lost_the_most() {
        assert_eq!(dropped_said(Vec::new()), None);
        assert_eq!(
            dropped_said(vec![("zsh", 900)]).unwrap(),
            "oso-restart: dropped the oldest lines of 1 terminal to fit: zsh 900"
        );
        let many = vec![
            ("zsh", 900),
            ("docs", 3_400),
            ("a", 12),
            ("api", 13_500),
            ("b", 7),
        ];
        assert_eq!(
            dropped_said(many).unwrap(),
            "oso-restart: dropped the oldest lines of 5 terminals to fit: api 13,500, \
             docs 3,400, zsh 900, and 2 more"
        );
    }
}
