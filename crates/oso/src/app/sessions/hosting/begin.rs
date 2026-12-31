//! What a new hosted session starts with (ADR 0121): its name, directory, brief, parent, how
//! it starts, whether to ask about a shared directory, its trust, and for an issue space's
//! orchestrator what it is given (ADR 0136, step 3). And starting it: its directory is found
//! as the person presses the key, and the rest waits for the configuration's first look
//! (ADR 0173); what its caller does with its key follows (`Then`).
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::path::{Path, PathBuf};

use super::Written;
use crate::app::App;
use crate::app::sessions::tools::Pending;
use crate::git::TrustedRoot;
use crate::sessions::driver::Driver;
use crate::sessions::hosted::New;
use crate::sessions::identity::{Origin, SessionId};
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::belongs::Belongs;
use crate::sessions::start::{NativeOrder, Ready, Started};
use crate::sessions::tools::drivers as rules;
use crate::sessions::worker::SessionKey;

/// Why a session on opencode does not start where none runs natively.
pub(super) const ONLY_TRUSTED: &str = "A session on opencode starts only natively, at the root of a trusted project that is open, \
     outside a space's directory; [sessions] driver = \"claude\" starts Claude Code";

/// Why a session does not start on another driver than its worktree's brief was made for.
const OTHER_BRIEF: &str =
    "The session did not start: its brief was made for another agent than it would run on";

/// What a new session starts with. Its default is the person's start, by a key.
#[derive(Debug, Clone)]
pub(in crate::app) struct Begin {
    /// Its name's base, else its directory's name.
    pub name: Option<String>,
    /// Its directory, else the selected buffer's project root, else its file's directory, else
    /// the directory oso started in.
    pub directory: Option<PathBuf>,
    /// Its first prompt (ADR 0121 step 4).
    pub brief: Option<String>,
    /// The session that started it.
    pub parent: Option<SessionId>,
    /// How it starts: by the person, unless an agent's tool starts it (ADR 0135). One an agent's
    /// tool starts, asked or not, starts behind what the person is doing: its terminal is not
    /// shown (ADR 0144).
    pub origin: Origin,
    /// Whether to ask first when another live session runs in its directory.
    pub check_shared: bool,
    /// The trust it starts under, when its directory is no open project's root: a worktree
    /// just made (`worktree`), or the trust of the agent's session that starts it.
    pub trusted: Option<TrustedRoot>,
    /// Its directory is a worktree just made, whose own trust `trusted` is: the one start
    /// that runs natively with no open buffer to say its project is trusted (ADR 0165, Q5).
    pub worktree: bool,
    /// An issue space's orchestrator: what it starts with (ADR 0136, step 3). A worker's
    /// reads ride here too.
    pub space: Option<crate::sessions::start::SpaceStart>,
    /// The space it is the new orchestrator of: only `launch_orchestrator` says so. It runs
    /// natively there under that space's gate (ADR 0176, part O-3).
    pub orchestrator_of: Option<SpaceId>,
    /// Its terminal is not shown though the person started it: an orchestrator `space-new`
    /// started once the person had left its space (ADR 0159).
    pub behind: bool,
    /// The model an agent's tool named, its own `--model` from now on (ADR 0121, "A start's
    /// model, as amended"); `None` for the person's settings' own.
    pub model: Option<String>,
    /// How an agent's tool asked it to run (ADR 0121, "A start's mode, as amended"); `None`
    /// as `[sessions] mode` says.
    pub mode: Option<crate::channel::protocol::sessions::RunMode>,
    /// What the person chose to run it on; `None` as `[sessions] driver` says (ADR 0341). What an
    /// agent's tool starts names it if the call did or it is not Claude Code; `None` is Claude Code.
    pub driver: Option<Driver>,
    /// What its brief was made for, where that is so before it starts: a worktree's, whose words and
    /// escapes are its driver's. It starts on no other.
    pub made_for: Option<Driver>,
    /// Where it belongs, as it was when it was asked for (ADR 0194); `None` until
    /// `begin_session` says.
    pub belongs: Option<Belongs>,
}

impl Default for Begin {
    fn default() -> Self {
        Self {
            name: None,
            directory: None,
            brief: None,
            parent: None,
            origin: Origin::Person,
            check_shared: false,
            trusted: None,
            worktree: false,
            space: None,
            orchestrator_of: None,
            behind: false,
            model: None,
            mode: None,
            driver: None,
            made_for: None,
            belongs: None,
        }
    }
}

impl Begin {
    /// Its brief as a session on `driver` is given it: for Claude Code an agent's, text oso was
    /// given and not the person's, is escaped once, here, on both routes
    /// (`sessions::send::for_claude`; ADR 0121, "An agent's brief, as amended"). opencode would show
    /// the agent that escape as text; what holds there is that oso's own words come first, which
    /// `sessions::worktree::brief` makes of every brief of an agent's (ADR 0341). The person's own, from
    /// `*Brief*`, goes as typed; one oso composed for the person's start escapes itself (an
    /// orchestrator's successor's).
    pub(in crate::app) fn brief_to_send(&self, driver: Driver) -> Option<String> {
        let brief = self.brief.as_deref()?;
        Some(match (self.origin, driver) {
            (Origin::Person, _) | (_, Driver::Opencode) => brief.to_owned(),
            _ => crate::sessions::send::for_claude(brief, None).into_owned(),
        })
    }

    /// Whether it runs on opencode, `first` being whether `[sessions] driver` says so, which is for the
    /// person's starts alone: an agent's that names no driver is Claude Code's. A space's orchestrator goes by
    /// its own setting, which names its `driver`; any other session in a space's own directory stays on Claude
    /// Code (ADR 0341, step 9.5).
    fn on_opencode(&self, first: bool) -> bool {
        if self.orchestrator_of.is_some() {
            return self.driver == Some(Driver::Opencode);
        }
        let plain = !(self.space.as_ref()).is_some_and(|space| space.in_space_directory);
        let chosen = match self.driver {
            Some(driver) => driver == Driver::Opencode,
            None => first && self.origin == Origin::Person,
        };
        plain && chosen
    }

    /// Whether its brief was made for another driver than `runs`.
    fn made_for_another(&self, runs: Driver) -> bool {
        self.made_for.is_some_and(|made| made != runs)
    }
}

/// Why no new session's start is under way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NotBegun {
    /// It was refused, and nobody has said why yet.
    Refused(&'static str),
    /// The person is asked whether it starts, or it waits its turn to ask.
    Asks,
}

/// What the caller of a new session's start does with the key it starts under, or with none.
pub(in crate::app) enum Then {
    /// Nothing more: the echo area says why a start did not happen.
    Nothing,
    /// An agent's tool's call, whose reply waits for the session to start. `said` goes to the
    /// echo area once the start is under way, and `refused` is the reply if it did not start.
    Tool {
        pending: Pending,
        said: Option<String>,
        refused: &'static str,
    },
    /// The brief the person wrote for it, kept should it not start.
    Brief(Written),
    /// An issue space's orchestrator: the space it starts for (ADR 0136).
    Orchestrator(SpaceId),
    /// The orchestrator of a space an agent's `space_new` made, as `Orchestrator`, and that
    /// call, whose reply waits for its start (ADR 0265).
    MadeOrchestrator { space: SpaceId, pending: Pending },
}

impl App {
    /// Starts a new session as `begin` says, then does what `then` says with its key. Its
    /// directory is found now, where the person is; the rest waits for the configuration's
    /// first look, so that `[sessions]` and `[terminal]` are the person's (ADR 0173).
    pub(in crate::app) fn begin_session(&mut self, mut begin: Begin, then: Then) {
        let directory = match begin.directory.clone() {
            Some(directory) if !directory.is_absolute() => {
                let why = "Name the session's directory whole";
                return self.began(Err(NotBegun::Refused(why)), then);
            }
            Some(directory) => directory,
            None => match self.session_directory_here() {
                Ok(directory) => directory,
                Err(why) => return self.began(Err(NotBegun::Refused(why)), then),
            },
        };
        if begin.belongs.is_none() {
            let belongs = self.start_belongs(begin.origin, begin.parent.as_ref(), &directory);
            begin.belongs = Some(belongs);
        }
        if self.starts_wait() {
            begin.directory = Some(directory);
            // One the person started shows where they are when it goes, unless they moved
            // meanwhile: then it starts behind, so that what they type stays where they are.
            let here = self.selected_place();
            return self.hold_start(move |app| {
                begin.behind |= app.selected_place() != here;
                app.begin_session(begin, then);
            });
        }
        let begun = self.begin_in(begin, directory);
        self.began(begun, then);
    }

    /// What native session `key`, `name`, starts with in `directory` as `begin` says, on opencode where
    /// that is asked for; its `brief` stays with its composer where it cannot go as it is.
    pub(super) fn native_begun(
        &mut self,
        (key, name, directory): (SessionKey, &str, &Path),
        begin: &Begin,
        shown: bool,
        brief: &mut Option<String>,
    ) -> NativeOrder {
        let from = (self.hosting.table).brief_from(begin.origin, begin.parent.as_ref());
        let at = directory.to_path_buf();
        let order = self.native_start_buffer(key, name, at, shown, brief, from.as_deref());
        match self.wants_opencode(begin) {
            true => {
                let orchestrates = begin.orchestrator_of.is_some();
                let started = (begin.origin, begin.parent.is_some(), orchestrates);
                let order = self.on_opencode(key, order, started, None);
                self.first_on_opencode(key, brief.clone());
                let called = self.session_buffer_name(key, Driver::Opencode, name);
                self.editor.rename_terminal_buffer(order.buffer, &called);
                order
            }
            false => order,
        }
    }

    /// `+ New session` in the float `claude` opened, in `directory`, whose row said whether
    /// another session runs there: nothing more is asked (ADR 0333).
    pub(in crate::app) fn start_session_picked(&mut self, directory: PathBuf) {
        let begin = Begin {
            directory: Some(directory),
            ..Begin::default()
        };
        self.begin_session(begin, Then::Nothing);
    }

    /// The selected window and the buffer it shows.
    fn selected_place(&self) -> (oso_core::window::WindowId, oso_core::buffer::BufferId) {
        let window = self.editor.current().0;
        (window.id(), window.buffer())
    }

    /// Does what `then` says with the key a new session starts under, or with none, and says why
    /// a start was refused.
    fn began(&mut self, begun: Result<SessionKey, NotBegun>, then: Then) {
        if let Err(NotBegun::Refused(why)) = begun {
            let kept = matches!(&then, Then::Brief(written) if self.keep_brief(written));
            self.say_not_started(why, kept);
        }
        let key = begun.ok();
        match then {
            Then::Nothing => {}
            Then::Tool {
                pending,
                said,
                refused,
            } => self.tool_began(key, pending, said, refused),
            // One the person is asked about has its brief still, and starts with it on a yes.
            Then::Brief(written) => {
                if let Some(key) = key {
                    self.hosting.worktrees.starting.insert(key, written);
                }
            }
            Then::Orchestrator(id) => {
                if let Some(key) = key {
                    self.hosting.spaces.starting.insert(key, id);
                }
            }
            Then::MadeOrchestrator { space, pending } => {
                if let Some(key) = key {
                    self.hosting.spaces.starting.insert(key, space);
                }
                let refused = "the space was made; its orchestrator did not start";
                self.tool_began(key, pending, None, refused);
            }
        }
    }
}

impl App {
    /// Whether `begin` is to run on opencode, as [`Begin::on_opencode`] says.
    pub(super) fn wants_opencode(&self, begin: &Begin) -> bool {
        begin.on_opencode(self.configuration.opencode_first())
    }

    /// What `begin` is to run on, as [`Begin::on_opencode`] says.
    pub(super) fn driver_wanted(&self, begin: &Begin) -> Driver {
        match self.wants_opencode(begin) {
            true => Driver::Opencode,
            false => Driver::Claude,
        }
    }

    /// What a worktree the person makes now by a key runs on, or why its session would not start: said before
    /// the worktree is made.
    pub(in crate::app) fn worktree_driver(&self) -> Result<Driver, &'static str> {
        if !self.configuration.opencode_first() {
            return Ok(Driver::Claude);
        }
        match crate::sessions::start::opencode::refused_on(std::env::consts::OS) {
            Some(why) => Err(why),
            None if !self.natively(None) => Err(ONLY_TRUSTED),
            None => Ok(Driver::Opencode),
        }
    }

    /// Why `begin`, an agent's start in a directory that exists, would not run on opencode as it is to:
    /// said to the agent before the person is asked. `None` for one that would, or is not to.
    pub(in crate::app) fn opencode_refuses(&self, begin: &Begin) -> Option<&'static str> {
        let directory = begin
            .directory
            .as_deref()
            .filter(|_| self.wants_opencode(begin))?;
        if !super::native::has_brief(begin.brief.as_deref()) {
            return Some(rules::NO_BRIEF);
        }
        if self.space_at_directory(directory).is_some() {
            return Some(rules::NOT_TRUSTED);
        }
        let project = self.project_at_root(directory);
        (!self.native_start(begin, directory, project, false)).then_some(rules::NOT_TRUSTED)
    }

    /// Refuses `begin` where it is to run on opencode, which this system has none of, or on another driver
    /// than its brief was made for.
    pub(super) fn runs_here(&self, begin: &Begin) -> Result<(), NotBegun> {
        match crate::sessions::start::opencode::refused_on(std::env::consts::OS) {
            Some(why) if self.wants_opencode(begin) => Err(NotBegun::Refused(why)),
            _ if begin.made_for_another(self.driver_wanted(begin)) => {
                Err(NotBegun::Refused(OTHER_BRIEF))
            }
            _ => Ok(()),
        }
    }

    /// `claude`: a new session in `directory`, else the selected buffer's project root, else
    /// its file's directory, as a new terminal, else the directory oso started in, named
    /// `name`, else after its directory, on `driver`, if one was chosen. It turns the agent channel on if it is off (Q20).
    pub(in crate::app) fn start_session(
        &mut self,
        driver: Option<&str>,
        name: Option<String>,
        directory: Option<PathBuf>,
    ) {
        let begin = Begin {
            driver: driver.and_then(Driver::named),
            name,
            directory,
            check_shared: true,
            ..Begin::default()
        };
        self.begin_session(begin, super::Then::Nothing);
    }

    /// Puts the session that `ready` got ready in the table, under the name it held; whether it did.
    pub(super) fn add_started(&mut self, ready: &Ready) -> bool {
        let key = ready.token;
        // Only an agent's tool puts an origin here; a start of the person's has none.
        let (origin, unasked_brief) =
            (self.hosting.origins.remove(&key)).unwrap_or((Origin::Person, None));
        let new = New {
            id: ready.id.clone(),
            root: ready.project.clone(),
            parent: self.hosting.parents.remove(&key),
            origin,
            unasked_brief,
            changed: super::now_ms(),
            native: matches!(ready.started, Started::Native(_)),
            driver: ready.started.driver(),
            model: self.hosting.models.remove(&key),
        };
        let added = self.hosting.table.add(key, new).is_some();
        if added {
            self.watch.try_failed_listings_again();
        }
        added
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The escape is Claude Code's, and only for a brief that is not the person's own.
    #[test]
    fn a_brief_is_escaped_for_claude_code_alone() {
        let send = |origin, driver| {
            let brief = Some("/init @a".to_owned());
            let begin = Begin {
                brief,
                origin,
                ..Begin::default()
            };
            begin.brief_to_send(driver).unwrap()
        };
        assert_eq!(send(Origin::Person, Driver::Claude), "/init @a");
        assert_eq!(send(Origin::Person, Driver::Opencode), "/init @a");
        for origin in [Origin::Answered, Origin::Unasked, Origin::Unknown] {
            assert_eq!(send(origin, Driver::Claude), " /init \\@a");
            assert_eq!(send(origin, Driver::Opencode), "/init @a");
        }
    }

    /// `[sessions] driver` is for the person's starts, a worktree made from a session too; an agent's
    /// start names its own.
    #[test]
    fn the_setting_is_for_the_persons_starts_and_an_agents_names_its_driver() {
        let begin = |origin, driver, parent: Option<SessionId>| Begin {
            origin,
            driver,
            parent,
            ..Begin::default()
        };
        let from = || Some(SessionId::from_random([1; 16]));
        for parent in [None, from()] {
            let begin = begin(Origin::Person, None, parent);
            assert!(begin.on_opencode(true));
            assert!(!begin.on_opencode(false));
        }
        for origin in [Origin::Answered, Origin::Unasked, Origin::Unknown] {
            assert!(!begin(origin, None, from()).on_opencode(true), "{origin:?}");
            assert!(begin(origin, Some(Driver::Opencode), from()).on_opencode(false));
            assert!(!begin(origin, Some(Driver::Claude), from()).on_opencode(true));
        }
    }

    #[test]
    fn an_orchestrator_goes_by_its_own_setting_and_no_other_runs_in_a_spaces_directory() {
        let orchestrator = |driver| Begin {
            driver,
            orchestrator_of: Some(SpaceId::from_random([2; 16])),
            ..Begin::default()
        };
        for first in [true, false] {
            assert!(orchestrator(Some(Driver::Opencode)).on_opencode(first));
            assert!(!orchestrator(Some(Driver::Claude)).on_opencode(first));
            assert!(!orchestrator(None).on_opencode(first));
        }
        let begin = |space| Begin {
            driver: Some(Driver::Opencode),
            space,
            ..Begin::default()
        };
        let space = |in_space_directory| crate::sessions::start::SpaceStart {
            in_space_directory,
            made: None,
            members: Vec::new(),
            trusted: Vec::new(),
            reads: Vec::new(),
            told: crate::sessions::start::Told::default(),
            instructions: None,
        };
        assert!(!begin(Some(space(true))).on_opencode(true));
        assert!(begin(Some(space(false))).on_opencode(false));
    }

    /// A worktree's brief is made before its session starts: were that one to run on the other driver
    /// after all, its words and escapes would be the wrong ones.
    #[test]
    fn a_brief_made_for_one_driver_starts_on_no_other() {
        let begin = |made_for, orchestrator_of| Begin {
            driver: made_for,
            made_for,
            orchestrator_of,
            ..Begin::default()
        };
        let runs = |begin: &Begin| match begin.on_opencode(true) {
            true => Driver::Opencode,
            false => Driver::Claude,
        };
        for driver in [Driver::Claude, Driver::Opencode] {
            let begin = begin(Some(driver), None);
            assert!(!begin.made_for_another(runs(&begin)), "{driver:?}");
        }
        // A space's orchestrator goes by its own setting, not by the brief's.
        let space = || Some(SpaceId::from_random([2; 16]));
        for (set, made_for) in [
            (Driver::Claude, Driver::Opencode),
            (Driver::Opencode, Driver::Claude),
        ] {
            let of_space = Begin {
                driver: Some(set),
                ..begin(Some(made_for), space())
            };
            assert!(of_space.made_for_another(runs(&of_space)), "{set:?}");
        }
        // One with no brief made before says nothing.
        let none = begin(None, space());
        assert!(!none.made_for_another(runs(&none)));
    }
}
