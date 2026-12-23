//! A native session's permission mode (ADR 0165, Q4; part 3b): the mode the CLI says it is in,
//! which the footer and the modeline show, the mode each new process of the session starts in, and the
//! person's switch to the next, from its request to its fallback. These are the rules, at the
//! instants the caller gives; the caller writes the request, and stops and resumes the process.
//!
//! Must not depend on: threads, the stream or the UI; the clock is the caller's.
//!
//! - The mode shown is the one the process that runs now said last ([`ModeState::in_force`]):
//!   `system/init`, `system/status`, or the first `initialize` answer. A switch changes nothing
//!   shown until it says so.
//! - The next mode follows the CLI's terminal: `default`, `acceptEdits`, `plan`, `auto`, and
//!   round, from the mode oso last put the process in while it has not said one, else from
//!   the one shown. From a mode the CLI says that oso never sends (`bypassPermissions`,
//!   `dontAsk`) the next is `default`. Before the CLI said one, there is no next.
//! - On tier 2 a switch is the `set_permission_mode` request. With no answer within
//!   [`ANSWER_WAIT`], or an error, it falls back to tier 1, saying why in a log line.
//! - On tier 1 the process, idle, is stopped and resumed (`--resume --permission-mode`), on
//!   Windows too, as no signal is needed. During a turn a switch is refused: the mode can
//!   change once the session is idle. A session never given a message has no conversation to
//!   resume, and one whose resume is held (a stop asked, oso waiting to quit) none now: no
//!   tier 1 for either. A switch whose process ends without resuming is over.
//! - Each new process of the session, a resume, an interrupt's resume or a fork, starts in the
//!   mode held, as `--resume` does not keep one (measured, CLI 2.1.330): the one a tier-1
//!   switch asked for; else the one oso gave the process before, until that process said a
//!   mode; else the one the CLI said last, if it is `default` or `plan`, or if it is one the
//!   person switched to here; else `default`, once the person switched here. The stream is
//!   not authenticated: a line a tool wrote to it can say any mode, so a mode that asks less is
//!   carried only from the person's switch. A session nobody switched is given no mode, and
//!   starts as the person's Claude Code settings say. A fork starts as its source would.
//! - In a process that Remote Control may connect (ADR 0181, `Remote::watched`), a mode the
//!   CLI says that no switch made here gave is shown, and never carried: it may be the phone's.
//!   The next start is in `plan` if the mode held before was `plan`, else in `default`, and the
//!   person's earlier choice of a mode that asks less is over, though the CLI says it again,
//!   until the person makes it again here. Claude's own plan mode cannot be told from the
//!   phone's, and is not carried then either. From such a mode the person's switch goes to
//!   `default` first, so that none set just before the key makes it choose one that asks less.
//! - One switch at a time.

use std::time::{Duration, Instant};

use super::control::Control;
use crate::channel::protocol::mode::PermissionMode;
use crate::sessions::driver::claude::wire::Event;
use crate::sessions::driver::claude::wire::control::Request;
use crate::sessions::driver::claude::wire::status_line::{Kind, readable};

/// How long a `set_permission_mode` request has to be answered.
pub const ANSWER_WAIT: Duration = Duration::from_secs(2);

/// A mode the CLI said.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Said {
    /// One oso sends.
    Mode(PermissionMode),
    /// One it never sends, shown as the CLI says it.
    Other(String),
}

/// What the caller does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Then {
    /// Log why the request fell back.
    Log(String),
    /// Write `set_permission_mode` with this id and mode.
    Request(u64, PermissionMode),
    /// Stop the idle process, and resume it in this mode once it ended.
    Respawn(PermissionMode),
    /// Tell the person why the mode does not change.
    Refused(Refusal),
}

/// Why a switch was not begun, or came to nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The CLI said no mode yet.
    Unknown,
    /// No process runs.
    NotRunning,
    /// The process is starting: whether it takes the request is not known yet.
    Starting,
    /// One is under way.
    Already,
    /// The request does not go, and a turn runs: the mode can change once the session is idle.
    Busy,
    /// The request does not go, and the session was given no message: nothing resumes.
    Unspoken,
    /// The request does not go, and no resume may start now: a stop is asked, oso waits to
    /// quit or restart, or the conversation moved.
    Held,
}

impl Refusal {
    /// What the person is told.
    pub fn message(self) -> &'static str {
        match self {
            Self::Unknown => "The session's mode is not known yet",
            Self::NotRunning => "The session runs no claude: resume it to change its mode",
            Self::Starting => "The session is starting: its mode can change once it runs",
            Self::Already => "The session's mode is being changed",
            Self::Busy => {
                "This claude changes its mode only between turns: it can change once idle"
            }
            Self::Unspoken => {
                "This claude changes its mode only on a resume: it can change once it was given a message"
            }
            Self::Held => "This claude changes its mode only on a resume, which cannot start now",
        }
    }
}

/// Where the session's process is, as the caller knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Process {
    /// No turn runs.
    pub idle: bool,
    /// It was given a message, so its conversation can be resumed.
    pub spoke: bool,
    /// Nothing holds a resume now: no stop is asked, oso waits neither to quit nor to
    /// restart, and the conversation did not move.
    pub resumable: bool,
}

impl Process {
    /// Why its process may not be stopped to resume at once, if it may not: while a turn
    /// runs, before it was given a message, or while a resume is held. A mode change's tier-1
    /// switch and a repository added to an orchestrator (ADR 0176, part O-2) respawn so.
    pub fn respawn_refusal(self) -> Option<Refusal> {
        if !self.idle {
            return Some(Refusal::Busy);
        }
        if !self.spoke {
            return Some(Refusal::Unspoken);
        }
        (!self.resumable).then_some(Refusal::Held)
    }
}

/// A native session's permission mode, across its processes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModeState {
    said: Option<Said>,
    /// The process that runs now said a mode: `said` is its, and no earlier process's.
    heard: bool,
    switch: Option<Switch>,
    /// The mode oso last put the process in, by its command line or a request answered, until
    /// the process says one.
    pending: Option<PermissionMode>,
    /// The mode the person last switched to here, which a mode that asks less must be to be
    /// carried.
    chosen: Option<PermissionMode>,
    /// What the next process is given, once the CLI said a mode that no switch here gave while
    /// Remote Control may connect (ADR 0181).
    strayed: Option<PermissionMode>,
    /// A mode that no switch here gave was said since a row said so, and how many rows did.
    stray_untold: bool,
    stray_rows: usize,
}

/// The most rows a session's strayed modes give, so that no line floods them: the footer and the
/// modeline say the mode.
const MAX_STRAY_ROWS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Switch {
    /// The request `id` for `mode` was written, to be answered by then.
    Asked {
        id: u64,
        mode: PermissionMode,
        by: Instant,
    },
    /// The process was stopped, to resume in `mode`.
    Respawn(PermissionMode),
}

impl ModeState {
    /// The CLI said the session is in mode `text`, and may be from elsewhere if `remote`
    /// (`Remote::watched`, ADR 0181). Returns whether the mode shown changed.
    /// Empty, it says nothing; not readable as itself, the mode is no more shown, rather than
    /// left saying what the CLI no more says.
    pub fn said(&mut self, text: &str, remote: bool) -> bool {
        self.said_as(text, remote, true)
    }

    /// [`ModeState::said`]; `first` where its first word is the process's own, as `initialize`'s
    /// and `system/init`'s are.
    fn said_as(&mut self, text: &str, remote: bool, first: bool) -> bool {
        if text.is_empty() {
            return false;
        }
        if remote {
            self.strays(text, first);
        }
        // The process said a mode: what oso put it in is settled.
        self.pending = None;
        let first_heard = !std::mem::replace(&mut self.heard, true);
        let same = match &self.said {
            Some(Said::Mode(mode)) => mode.name() == text,
            Some(Said::Other(other)) => other == text,
            None => false,
        };
        if same {
            return first_heard;
        }
        let readable = readable(text, Kind::Word);
        if !readable && self.said.is_none() {
            return first_heard;
        }
        self.said = readable.then(|| match PermissionMode::named(text) {
            Some(mode) => Said::Mode(mode),
            None => Said::Other(text.to_owned()),
        });
        true
    }

    /// The CLI says mode `text` while Remote Control may connect: one that no switch here gave
    /// and that is not the one it said last is never carried (ADR 0181).
    fn strays(&mut self, text: &str, first: bool) {
        // A switch that is not answered yet gave none: its answer, if it succeeds, makes it the
        // person's again.
        let same = match (self.pending, &self.said) {
            (Some(mode), _) | (None, &Some(Said::Mode(mode))) => mode.name() == text,
            (None, Some(Said::Other(other))) => other == text,
            // Its first word: no switch was made here, and nothing is carried for it.
            (None, None) => first,
        };
        if same {
            return;
        }
        let held = match self.carried() {
            Some(PermissionMode::Plan) => PermissionMode::Plan,
            _ => PermissionMode::Default,
        };
        self.strayed = Some(held);
        self.chosen = Some(held);
        self.stray_untold = true;
    }

    /// The row that says the mode changed elsewhere, if it did since the last and rows are left.
    pub fn take_stray_row(&mut self) -> Option<String> {
        if !std::mem::take(&mut self.stray_untold) || self.stray_rows == MAX_STRAY_ROWS {
            return None;
        }
        self.stray_rows += 1;
        let mode = match &self.said {
            Some(Said::Mode(mode)) => mode.name(),
            Some(Said::Other(text)) => text,
            None => "one that cannot be shown",
        };
        Some(format!(
            "The permission mode changed, by no key here: {mode}. It holds until claude ends, and \
             is not carried on."
        ))
    }

    /// Notes the mode `event` says, if it says one: `system/init`'s or `system/status`'s, as
    /// [`ModeState::said`] does with `remote`. Returns whether the mode shown changed. `initialize`'s first answer says one too, which
    /// the caller gives [`ModeState::said`].
    pub fn event(&mut self, event: &Event, remote: bool) -> bool {
        match event {
            Event::Ready { init, .. } => self.said(&init.permission_mode, remote),
            Event::Status {
                mode: Some(mode), ..
            } => self.said_as(mode, remote, false),
            _ => false,
        }
    }

    /// The mode in force, if no key here gave it and it is shown (ADR 0181).
    pub fn strayed(&self) -> Option<&str> {
        self.strayed.and_then(|_| self.in_force())
    }

    /// The mode the process that runs now said it is in, as it said it: the one the footer and the
    /// modeline say. None before it said one, and once it ended.
    pub fn in_force(&self) -> Option<&str> {
        self.shown().filter(|_| self.heard)
    }

    /// The mode the process that runs now said it is in, if it is one: what a process carried
    /// over `oso-restart` has (ADR 0281), never the next start's.
    pub fn in_force_mode(&self) -> Option<PermissionMode> {
        match self.said {
            Some(Said::Mode(mode)) if self.heard => Some(mode),
            _ => None,
        }
    }

    /// Whether the process that runs now said a mode that cannot be shown.
    pub fn unshown(&self) -> bool {
        self.heard && self.said.is_none()
    }

    /// Whether no key here gave the mode in force, one that cannot be shown too (ADR 0181).
    pub fn strays_now(&self) -> bool {
        self.heard && self.strayed.is_some()
    }

    /// Whether a change of the mode in force is under way: asked for, or made and not said yet.
    pub fn changing(&self) -> bool {
        let made = self.pending.map(PermissionMode::name);
        self.switch.is_some() || (self.heard && made.is_some() && made != self.in_force())
    }

    /// The mode the CLI said last, as it said it, of an earlier process too.
    fn shown(&self) -> Option<&str> {
        match self.said.as_ref()? {
            Said::Mode(mode) => Some(mode.name()),
            Said::Other(text) => Some(text),
        }
    }

    /// The mode the person's switch goes to.
    fn next(&self) -> Option<PermissionMode> {
        // What is shown may be what the phone chose, just before the key.
        if self.strayed.is_some() {
            return Some(PermissionMode::Default);
        }
        let modes = PermissionMode::ALL;
        let from = match (self.pending, self.said.as_ref()?) {
            (Some(mode), _) | (None, &Said::Mode(mode)) => mode,
            (None, Said::Other(_)) => return Some(PermissionMode::Default),
        };
        let at = modes.iter().position(|known| *known == from)?;
        Some(modes[(at + 1) % modes.len()])
    }

    /// The mode a new process of the session, or a fork of it, is given, if any.
    pub fn carried(&self) -> Option<PermissionMode> {
        if let Some(Switch::Respawn(mode)) = self.switch {
            return Some(mode);
        }
        if self.pending.is_some() {
            return self.pending;
        }
        if self.strayed.is_some() {
            return self.strayed;
        }
        match self.said {
            Some(Said::Mode(mode @ (PermissionMode::Default | PermissionMode::Plan))) => Some(mode),
            Some(Said::Mode(mode)) if self.chosen == Some(mode) => Some(mode),
            // Once the person switched here, the settings' mode, which may ask less, is not
            // gone back to.
            _ if self.chosen.is_some() => Some(PermissionMode::Default),
            _ => None,
        }
    }

    /// The state a fork of this session starts with: the mode it is given pending, as its
    /// source's would be, and the person's choice here carried over.
    pub fn forked(&self) -> Self {
        Self {
            said: None,
            switch: None,
            pending: self.carried(),
            chosen: self.chosen,
            ..Self::default()
        }
    }

    /// The state of a session an oso restart resumes (part 4c, Q4-2): the mode the instance
    /// before would have given its next process, by these rules, pending, and taken as the
    /// person's choice, so that a mode that asks less than the one given is not carried
    /// from what the stream says later.
    pub fn restarted(mode: Option<PermissionMode>) -> Self {
        Self {
            pending: mode,
            chosen: mode,
            ..Self::default()
        }
    }

    /// The state of a session whose running process came over `oso-restart` (ADR 0281): `mode`,
    /// as that process last said it, is the one it has now, and taken as the person's choice,
    /// as [`ModeState::restarted`] takes it, so that a mode that asks less is not carried from
    /// what the stream says later.
    pub fn adopted(mode: Option<PermissionMode>) -> Self {
        Self {
            said: mode.map(Said::Mode),
            heard: mode.is_some(),
            chosen: mode,
            ..Self::default()
        }
    }

    /// A new process starts: the mode it is given, [`ModeState::carried`], which is pending
    /// until it says one. A switch under way ends here: a tier-1 one's mode is the one given,
    /// the person's choice, and a request's was the old process's.
    pub fn for_start(&mut self) -> Option<PermissionMode> {
        let mode = self.carried();
        self.heard = false;
        if let Some(Switch::Respawn(chosen)) = self.switch.take() {
            self.chosen = Some(chosen);
        }
        self.strayed = None;
        self.stray_untold = false;
        self.stray_rows = 0;
        self.pending = mode;
        mode
    }

    /// Whether a switch is under way: asked of the CLI, or a respawn for it.
    pub fn switching(&self) -> bool {
        self.switch.is_some()
    }

    /// The process was stopped to resume in another mode: once it ends, it is resumed.
    pub fn respawns(&self) -> bool {
        matches!(self.switch, Some(Switch::Respawn(_)))
    }

    /// The process ended, and is resumed now if `resumes`. A request that waited is over, and
    /// so is a tier-1 switch that does not resume. Returns whether such a switch came to
    /// nothing.
    pub fn ended(&mut self, resumes: bool) -> bool {
        self.heard = false;
        match self.switch {
            Some(Switch::Respawn(_)) if resumes => false,
            Some(Switch::Respawn(_)) => {
                self.switch = None;
                true
            }
            Some(Switch::Asked { .. }) => {
                self.switch = None;
                false
            }
            None => false,
        }
    }

    /// The person switches to the next mode, at `now`: `control` is the running process's
    /// control layer, which says whether the request goes, and `process` where it is.
    ///
    /// # Errors
    ///
    /// [`Refusal`]: why the mode does not change.
    pub fn begin(
        &mut self,
        control: Option<&mut Control>,
        process: Process,
        now: Instant,
    ) -> Result<Then, Refusal> {
        let control = control.ok_or(Refusal::NotRunning)?;
        if self.switch.is_some() {
            return Err(Refusal::Already);
        }
        let mode = self.next().ok_or(Refusal::Unknown)?;
        let request = Request::SetPermissionMode(mode);
        if control.has(request) {
            let id = control.ask(request);
            self.switch = Some(Switch::Asked {
                id,
                mode,
                by: now + ANSWER_WAIT,
            });
            return Ok(Then::Request(id, mode));
        }
        // Whether the request goes is not known until `initialize` is answered.
        if control.deadline().is_some() {
            return Err(Refusal::Starting);
        }
        self.respawn(mode, process)
    }

    /// The request was not written: it falls back.
    pub fn not_written(&mut self, control: &mut Control, process: Process) -> Vec<Then> {
        self.fall_back(
            control,
            process,
            "the set_permission_mode request was not written",
        )
    }

    /// The CLI answered request `id`, refused with `error` if `Some`. A success changes nothing
    /// shown: the CLI says the mode it is in next (measured), or nothing when it was in it.
    pub fn answered(
        &mut self,
        control: &mut Control,
        id: u64,
        error: Option<&str>,
        process: Process,
    ) -> Vec<Then> {
        let mode = match self.switch {
            Some(Switch::Asked {
                id: asked, mode, ..
            }) if asked == id => mode,
            _ => return Vec::new(),
        };
        match error {
            None => {
                self.switch = None;
                self.chose(mode);
                Vec::new()
            }
            Some(why) => {
                let why = format!("set_permission_mode was refused: {why}");
                self.fall_back(control, process, &why)
            }
        }
    }

    /// The person chose `mode` another way than a switch: a plan approved with it (part 3d),
    /// which the CLI puts the session in. It is carried as a switch's would be.
    pub fn chose(&mut self, mode: PermissionMode) {
        self.chosen = Some(mode);
        self.pending = Some(mode);
        self.strayed = None;
    }

    /// The process was stopped for nothing: a switch it was stopped for is over.
    pub fn gave_up(&mut self) {
        self.switch = None;
    }

    /// When a request's wait ends, while one waits.
    pub fn deadline(&self) -> Option<Instant> {
        match self.switch? {
            Switch::Asked { by, .. } => Some(by),
            Switch::Respawn(_) => None,
        }
    }

    /// What is due at `now`: a request not answered in time falls back.
    pub fn due(&mut self, control: &mut Control, process: Process, now: Instant) -> Vec<Then> {
        match self.switch {
            Some(Switch::Asked { by, .. }) if now >= by => {
                self.fall_back(control, process, "set_permission_mode was not answered")
            }
            _ => Vec::new(),
        }
    }

    /// The request did not carry the switch, for reason `why`: a resume does, while idle.
    fn fall_back(&mut self, control: &mut Control, process: Process, why: &str) -> Vec<Then> {
        let Some(Switch::Asked { id, mode, .. }) = self.switch.take() else {
            return Vec::new();
        };
        control.forget(id);
        let then = self.respawn(mode, process).unwrap_or_else(Then::Refused);
        vec![Then::Log(why.to_owned()), then]
    }

    /// Tier 1: the process resumed in `mode`, while idle, given a message, and free to resume.
    fn respawn(&mut self, mode: PermissionMode, process: Process) -> Result<Then, Refusal> {
        if let Some(refusal) = process.respawn_refusal() {
            return Err(refusal);
        }
        self.switch = Some(Switch::Respawn(mode));
        Ok(Then::Respawn(mode))
    }
}

#[cfg(test)]
mod in_force_tests;
#[cfg(test)]
mod stray_tests;
#[cfg(test)]
mod tests;
