//! An agent's restart (ADR 0230): `oso-restart`'s path, asked for by the session tool
//! `restart`. What it would refuse is said before anyone is asked; the installed binary and the
//! configuration a start would apply are looked at on `oso-restart-look`; once agreed to, the
//! restart waits, as `oso-restart`'s does, and also while the person is busy, then begins as
//! the person's does. Whether agents' restarts ask is kept here: as `config.toml` said at oso's
//! start, and `agent-restarts-ask`, which the state a restart carries keeps.
//!
//! Must not depend on: the renderer, the window, sockets or processes. The look's thread reads
//! files only: the binary's checks and the configuration's.

use oso_core::buffer::BufferId;

use super::super::{App, UserEvent};
use crate::carry::notice::Identity;
use crate::config::LaunchOnly;

/// What agents' restarts keep.
#[derive(Debug, Default)]
pub(in crate::app) struct AgentRestart {
    /// The identity of the binary this instance came from, as it started.
    pub(super) own: Option<Identity>,
    /// `[sessions] agents_restart_without_asking`, as the launch's look applied it.
    pub(in crate::app) allowed: bool,
    /// `agent-restarts-ask` since, here or before a restart: every agent's restart asks.
    pub(in crate::app) held: bool,
    /// The session whose restart waits or is under way, which the state names to the new
    /// instance.
    by: Option<String>,
}

/// What `oso-restart-look` found.
#[derive(Debug)]
pub struct Looked {
    /// Why `oso-restart` would refuse the binary, if it would.
    pub(in crate::app) refused: Option<String>,
    /// The file there is not the one this instance came from.
    pub(in crate::app) new_binary: bool,
    /// What a start would apply of the settings that widen what agents may do.
    pub(in crate::app) next: LaunchOnly,
}

impl App {
    /// Why `oso-restart` would refuse to begin now, if it would: as its start does, and while
    /// one already waits (ADR 0133; ADR 0230).
    pub(in crate::app) fn restart_refused(&self) -> Option<String> {
        if self.restart_holds() {
            return Some("a restart is under way".into());
        }
        if self.editor.restart_when_idle() {
            return Some("a restart already waits; C-g in oso cancels it".into());
        }
        if let Err(why) = self.check_handover(true, true) {
            return Some(why);
        }
        self.restart
            .start
            .is_none()
            .then(|| "this instance cannot restart".into())
    }

    /// What the restart would end that `oso-restart` asks about: the native sessions with
    /// background work, which agreeing to it agrees to end, and, named with git's runs and shell
    /// commands, what the question says of them (ADR 0127, Q7; ADR 0165, part 4b; ADR 0261).
    /// A build that carries the sessions running ends only that of a session whose host the new
    /// oso's last look could not attach (ADR 0281; ADR 0312).
    pub(in crate::app) fn restart_would_end(&self) -> (Vec<BufferId>, Option<String>) {
        let runs: Vec<BufferId> = self.editor.git_runs().collect();
        let background = crate::commands::restart::background_ended(&self.editor);
        let names = |ids: &[BufferId]| crate::commands::session::names(&self.editor, ids);
        // A shell command ends too: its pipe has no screen to carry (ADR 0261).
        let shells: Vec<BufferId> = self.editor.shell_runs().collect();
        // A Flutter app too (ADR 0343).
        let apps: Vec<BufferId> = self.editor.flutter_runs().collect();
        // And a program under the debugger (ADR 0371).
        let debugged: Vec<BufferId> = self.editor.debug_sessions().collect();
        let mut said = Vec::new();
        if !runs.is_empty() {
            said.push(format!("git's runs in {}", names(&runs)));
        }
        if !shells.is_empty() {
            said.push(format!("shell commands in {}", names(&shells)));
        }
        if !apps.is_empty() {
            said.push(format!("Flutter apps in {}", names(&apps)));
        }
        if !debugged.is_empty() {
            said.push(format!("programs debugged in {}", names(&debugged)));
        }
        // And a program's wait for a file (ADR 0394).
        if let Some(files) = crate::commands::waited::waited_files(&self.editor) {
            said.push(format!("a program's wait for {files}"));
        }
        if !background.is_empty() {
            said.push(format!("background work in {}", names(&background)));
        }
        (background, (!said.is_empty()).then(|| said.join(", and ")))
    }

    /// What a restart would wait for now, named, if anything: the native sessions in a turn,
    /// git's runs and a file operation.
    pub(in crate::app) fn restart_waits_for(&self) -> Option<String> {
        let mut holding = self.natives_holding_restart();
        holding.extend(self.editor.git_runs());
        holding.extend(self.file_operation_running());
        (!holding.is_empty()).then(|| crate::commands::session::names(&self.editor, &holding))
    }

    /// The settings that widen what agents may do as the launch's look applied them.
    pub(in crate::app) fn launched(&self) -> LaunchOnly {
        self.configuration.launched.clone()
    }

    /// Looks at the installed binary and at what the configuration would apply at a start, on
    /// `oso-restart-look`, which posts what it found under `token`.
    pub(in crate::app) fn look_for_restart(&self, token: u64) -> std::io::Result<()> {
        let binary = self.restart.start.as_ref().and_then(|s| s.binary.clone());
        let own = self.restart.agent.own;
        let file = self.configuration.file.clone();
        let waker = std::sync::Mutex::new(self.waker.clone());
        std::thread::Builder::new()
            .name("oso-restart-look".into())
            .stack_size(crate::config::STACK)
            .spawn(move || {
                let refused = crate::carry::binary::check(binary.as_deref()).err();
                let now = binary.as_deref().and_then(|path| Identity::of(path).ok());
                let looked = Looked {
                    refused,
                    new_binary: now.is_some() && now != own,
                    next: file
                        .as_deref()
                        .map_or_else(LaunchOnly::default, crate::config::next_launch),
                };
                let waker = waker
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                waker.send(UserEvent::RestartLooked(token, Box::new(looked)));
            })
            .map(drop)
    }

    /// The restart session `by` asked for, agreed to or going without asking: it waits as
    /// `oso-restart`'s does, then begins. What has background work now, in `agreed`, is what
    /// it was agreed to end.
    pub(in crate::app) fn restart_for_agent(&mut self, by: String, agreed: Vec<BufferId>) {
        self.restart_asked_afresh();
        self.restart.agreed = agreed;
        self.restart.agent.by = Some(by);
        self.editor.set_restart_when_idle(true);
        self.request_redraw();
    }

    /// Whether an agent's restart waits for the person, as a change an agent makes does: it
    /// never begins while they type, or a prompt or a menu is open.
    pub(super) fn agent_restart_deferred(&self) -> bool {
        self.restart.agent.by.is_some() && self.agent_waits().is_some()
    }

    /// The restart is no agent's any more: its wait was cancelled, it was refused or it
    /// stays, or the person's own replaced it.
    pub(super) fn agent_restart_dropped(&mut self) {
        self.restart.agent.by = None;
    }

    /// `agent-restarts-ask` when `held`, `agent-restarts-allow` when not (ADR 0230).
    pub(in crate::app) fn hold_agent_restarts(&mut self, held: bool) {
        let agent = &mut self.restart.agent;
        agent.held = held;
        let said = match (held, agent.allowed) {
            (true, _) => "Agents' restarts of oso ask you first, until agent-restarts-allow",
            (false, true) => {
                "Agents' restarts of oso go without asking again, as the configuration says"
            }
            (false, false) => {
                "Agents' restarts of oso ask you first: the configuration did not set \
                 [sessions] agents_restart_without_asking when oso started"
            }
        };
        self.editor.message(said);
    }

    /// Adds to the exported `state` whether agents' restarts ask, and the session whose
    /// restart this is, if an agent's.
    pub(in crate::app) fn add_agent_restarts(&self, state: &mut serde_json::Value) {
        let agent = &self.restart.agent;
        crate::carry::add_agent_restarts(state, agent.held, agent.by.as_deref());
    }

    /// In the new instance: what the state said of agents' restarts.
    pub(in crate::app) fn agent_restarts_carried(&mut self, ask: bool, by: Option<&str>) {
        if ask {
            self.restart.agent.held = true;
        }
        if let Some(by) = by {
            let said = crate::sessions::tools::restart::restarted_said(by);
            self.editor.message(said);
        }
    }

    /// The instance before left the output of `count` shell commands behind, as it may hold a secret (ADR
    /// 0374): said here, as not every restart asks the person. With `by`, the session that asked for it, which
    /// is said in the same place.
    pub(in crate::app) fn outputs_left_behind(&mut self, count: usize, by: Option<&str>) {
        let what = match count {
            0 => return,
            1 => "1 output that may hold a secret was not kept".to_owned(),
            n => format!("{n} outputs that may hold a secret were not kept"),
        };
        let said = by.map_or("oso-restart".to_owned(), |by| {
            crate::sessions::tools::restart::restarted_said(by)
        });
        self.editor.message(format!("{said}: {what}"));
    }
}
