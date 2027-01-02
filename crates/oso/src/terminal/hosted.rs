//! The terminals the app hosts, by their buffers' ids (ADR 0120): each one's handle to its
//! thread, the screen the UI keeps, and which window's size it takes, and what the floating
//! terminal's `cd` looks at: its prompt's OSC 133 marks and the shell it started (ADR 0202).
//! How each reads keys is the dispatcher's, as key-reading state. A
//! terminal starts on a thread of its own, which finds the shell, since that looks at the disk
//! and may ask the user database, never on the UI thread.
//!
//! Must not depend on: `app`, `config` or `dispatch`. The app gives the settings, and wakes
//! itself through the functions it hands in.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;

use oso_core::buffer::BufferId;
use oso_core::window::WindowId;
use oso_platform::process::pty::Size;
use oso_platform::process::{self, Executable};
use oso_term::{End, Palette, Start, Terminal};

use super::colors::{CopyLooks, LookRun};
use super::editor;
use super::grid::Grid;
use super::program_copy::ProgramCopy;
use super::route::{Input, ToProgram};
use super::shell::{self, Settings};

/// The most sends kept while a terminal starts.
const WAITING_MAX: usize = 256;

/// One hosted terminal.
pub(crate) struct Hosted {
    /// Its thread, once the start thread handed it over; `None` before, and after the end.
    pub terminal: Option<Terminal>,
    /// The process of a terminal carried over a restart, as the state named it, until its thread
    /// has restored it and says the process itself: until its first snapshot.
    pub carried: Option<u32>,
    pub grid: Grid,
    /// The window whose size the PTY takes: the last that selected it (ADR 0120), or the
    /// review layout's window below the slot it was lent to (ADR 0169).
    pub owner: Option<WindowId>,
    /// While the owner was lent rather than selected, the owner before, which gets it back once
    /// the lent window no longer shows the terminal and it does (ADR 0169).
    pub lent_from: Option<Option<WindowId>>,
    /// The size last given to the PTY.
    pub sized: Option<Size>,
    /// The terminal draws at that size, but its program was told another before (ADR 0371).
    pub untold: bool,
    /// Another group than the program's own has the terminal's foreground, by the last snapshot.
    pub other_in_front: bool,
    /// The program's title (OSC 0, 1, 2), already cleaned by the policy.
    pub title: String,
    /// The OSC 9;4 progress the program reported last, for agent sessions (ADR 0121).
    pub progress: Option<oso_term::Progress>,
    /// How the program ended, for the modeline: `exited 0`, `ended`. A hosted session's buffer
    /// says what to do next instead, such as `stopped: session-resume to continue` (ADR 0121).
    pub ended: Option<String>,
    /// A paste of several lines waits for the person's yes to the question asked, without
    /// bracketed paste.
    pub pending_paste: Option<(oso_core::minibuffer::PromptId, String)>,
    /// A snapshot is ready to take.
    pub ready: bool,
    /// When it was last selected, by the app's count, for `terminal`'s "last".
    pub selected: u64,
    /// When the person last had it, the last event while keys went to it or to a prompt over it,
    /// if since oso started: a restart does not carry it.
    pub used: Option<std::time::SystemTime>,
    /// It runs the person's shell, started by `terminal` or carried from one by a restart,
    /// which `terminal` may switch to: never a hosted session's `claude` (ADR 0156). Not
    /// `Buffer::hosts_session`'s opposite: a carried `claude` whose session did not come back
    /// is neither.
    pub person_shell: bool,
    /// It is a floating terminal's (ADR 0202, ADR 0297), which `terminal` never switches to,
    /// and whose buffer goes once its program ends.
    pub float: bool,
    /// What OSC 133's marks say of its prompt, for the floating terminal's `cd` (ADR 0202).
    pub prompt: PromptMarks,
    /// The floating terminal's `cd` was asked of it, or it was carried over a restart, where its
    /// shell may have moved: where it started counts no more.
    pub cd_asked: bool,
    /// The shell it started, once it did; none for one carried over a restart.
    pub shell: Option<PathBuf>,
    /// Whether the program was last told it has the focus (mode 1004).
    pub focused: Option<bool>,
    /// An agent session's state, reason and age, for its modeline (ADR 0121 step 3).
    pub session_note: String,
    /// The note the modeline was last given, so that it is set only on a change.
    pub note: String,
    /// The title or the end changed since the note was made.
    pub note_stale: bool,
    /// The marks the note was made with.
    pub noted: Marks,
    /// What was typed or pasted while the shell is found, sent once it starts.
    pub waiting: Vec<ToProgram>,
    /// Its terminal was asked for the live screen's rows while scrolled back, as a hosted
    /// session's is (ADR 0121, Q6 as amended); a terminal installed again is asked again.
    pub live_asked: bool,
    /// Its copy's looks, while its copy shows (ADR 0268, step 2).
    pub copy_looks: CopyLooks,
    /// When the person's input last came, for its program's clipboard writes (ADR 0120, Q8).
    pub program_copy: ProgramCopy,
    /// The link target the echo area showed last, which a Command-click opens; a key to the
    /// program forgets it (ADR 0120, "OSC 52 writes and links, as amended", Q7d).
    pub link_shown: Option<std::sync::Arc<str>>,
}

impl Hosted {
    fn new() -> Hosted {
        Hosted {
            terminal: None,
            carried: None,
            grid: Grid::default(),
            owner: None,
            lent_from: None,
            sized: None,
            untold: false,
            other_in_front: false,
            title: String::new(),
            progress: None,
            ended: None,
            pending_paste: None,
            ready: false,
            selected: 0,
            used: None,
            person_shell: false,
            float: false,
            prompt: PromptMarks::default(),
            cd_asked: false,
            shell: None,
            focused: None,
            session_note: String::new(),
            note: String::new(),
            note_stale: false,
            noted: Marks::default(),
            waiting: Vec::new(),
            copy_looks: CopyLooks::default(),
            live_asked: false,
            program_copy: ProgramCopy::default(),
            link_shown: None,
        }
    }

    /// Keeps `send` until the terminal starts. Returns false, keeping nothing, past
    /// [`WAITING_MAX`] sends.
    pub(crate) fn wait(&mut self, send: ToProgram) -> bool {
        if self.waiting.len() >= WAITING_MAX {
            return false;
        }
        self.waiting.push(send);
        true
    }

    /// Takes `terminal`, which its start thread handed over. Its thread may have sent its first
    /// snapshot already, and a take that came before this found no terminal and cleared
    /// `ready`: the next take looks anyway. A snapshot never taken holds back every later one,
    /// and the screen would never come.
    pub(crate) fn install(&mut self, terminal: Terminal) {
        self.terminal = Some(terminal);
        self.ready = true;
        self.live_asked = false;
    }

    /// The snapshot its thread has ready, if `ready` says one may be. `ready` is cleared once
    /// none is, or while no terminal was handed over yet; it stays after one is taken, as
    /// another may wait already.
    pub(crate) fn take_ready(&mut self) -> Option<oso_term::Snapshot> {
        if !self.ready {
            return None;
        }
        let snapshot = self.terminal.as_ref().and_then(Terminal::take_snapshot);
        match snapshot {
            Some(_) => self.carried = None,
            None => self.ready = false,
        }
        snapshot
    }

    /// The program's process while it runs and is not reaped, as its thread has it; of a carried
    /// terminal that is not back yet, as the state named it.
    pub(crate) fn child(&self) -> Option<u32> {
        let said = self.terminal.as_ref().and_then(Terminal::pid);
        said.or_else(|| self.carried.filter(|_| self.ended.is_none()))
    }

    /// Gives the PTY `size` once it runs, if it differs from the size it has. Before it
    /// starts, nothing is sent and nothing noted, so that the size it started with is compared
    /// again once it runs.
    pub(crate) fn resize(&mut self, size: Size) {
        if let Some(terminal) = &self.terminal
            && (self.sized != Some(size) || self.untold)
        {
            terminal.resize(size);
            (self.sized, self.untold) = (Some(size), false);
        }
    }

    /// As [`Hosted::resize`], but the program is not told of it before the next [`Hosted::resize`].
    pub(crate) fn resize_untold(&mut self, size: Size) {
        if let Some(terminal) = &self.terminal
            && self.sized != Some(size)
        {
            terminal.resize_untold(size);
            (self.sized, self.untold) = (Some(size), true);
        }
    }

    /// Whether a program runs: started, and not ended.
    pub(crate) fn running(&self) -> bool {
        self.ended.is_none()
    }

    /// What the modeline says after `Terminal`: oso's own marks (an agent session's state,
    /// the input mode, a password prompt, the agent's leave to read and how the program
    /// ended), then the program's title last and in quotes, so that a title can never pass for
    /// one of them.
    pub(crate) fn note_text(&self, marks: Marks) -> String {
        let mut note = String::new();
        let mut push = |part: &str| {
            if !note.is_empty() {
                note.push_str("  ");
            }
            note.push_str(part);
        };
        if !self.session_note.is_empty() {
            push(&self.session_note);
        }
        if marks.input == Input::Char {
            push("char");
        }
        if marks.secret {
            push("secret");
        }
        if marks.agent_reads {
            push("agent reads");
        }
        if let Some(ended) = &self.ended {
            push(ended);
        }
        if !self.title.is_empty() {
            push(&in_quotes(&self.title));
        }
        note
    }
}

/// What oso's own marks in a terminal's modeline say, from the dispatcher and the buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Marks {
    pub input: Input,
    /// Its program reads a password (ADR 0120, Q17).
    pub secret: bool,
    /// The person let agents read it (Q16).
    pub agent_reads: bool,
}

/// `title`, a program's word, in curly quotes: its own become plain ones, so that it never
/// closes those oso put around it.
pub(crate) fn in_quotes(title: &str) -> String {
    let title = title.replace(['\u{201c}', '\u{201d}'], "\"");
    format!("\u{201c}{title}\u{201d}")
}

/// Every hosted terminal.
#[derive(Default)]
pub(crate) struct Terminals {
    map: HashMap<BufferId, Hosted>,
    /// Counts selections, for "the last selected".
    clock: u64,
}

impl Terminals {
    /// Adds a terminal for `buffer`, which starts on its own thread.
    pub(crate) fn add(&mut self, buffer: BufferId) -> &mut Hosted {
        self.clock += 1;
        let hosted = self.map.entry(buffer).or_insert_with(Hosted::new);
        hosted.selected = self.clock;
        hosted
    }

    /// Adds a terminal for `buffer` that runs the person's shell, which `terminal` may switch
    /// to (ADR 0156).
    pub(crate) fn add_shell(&mut self, buffer: BufferId) -> &mut Hosted {
        let hosted = self.add(buffer);
        hosted.person_shell = true;
        hosted
    }

    /// Adds a floating terminal's, which runs the person's shell but which `terminal` never
    /// switches to (ADR 0202).
    pub(crate) fn add_float(&mut self, buffer: BufferId) -> &mut Hosted {
        let hosted = self.add_shell(buffer);
        hosted.float = true;
        hosted
    }

    /// The looks of the copy `copy` of a terminal, while it shows (ADR 0268, step 2).
    pub(crate) fn copy_looks(&self, copy: BufferId) -> Option<&[LookRun]> {
        (self.map.values())
            .find(|hosted| hosted.copy_looks.buffer == Some(copy))
            .map(|hosted| &hosted.copy_looks.runs[..])
    }

    /// The floating terminals' buffers, in the order they were made (ADR 0297): a buffer's id
    /// grows with each one made, and a restart makes them again in the same order.
    pub(crate) fn floats(&self) -> Vec<BufferId> {
        let mut floats: Vec<BufferId> = (self.map.iter())
            .filter(|(_, hosted)| hosted.float)
            .map(|(id, _)| *id)
            .collect();
        floats.sort_unstable();
        floats
    }

    /// Whether `buffer` is a floating terminal's (ADR 0202).
    pub(crate) fn is_float(&self, buffer: BufferId) -> bool {
        self.map.get(&buffer).is_some_and(|hosted| hosted.float)
    }

    /// Starts `buffer`'s terminal over, with an empty screen and no program yet, keeping the
    /// window whose size it takes: a stopped session resumed in its buffer (ADR 0121), so no
    /// shell of the person's.
    pub(crate) fn restart(&mut self, buffer: BufferId) -> &mut Hosted {
        let (owner, lent_from) =
            (self.map.get(&buffer)).map_or((None, None), |hosted| (hosted.owner, hosted.lent_from));
        self.map.insert(buffer, Hosted::new());
        let hosted = self.add(buffer);
        hosted.owner = owner;
        hosted.lent_from = lent_from;
        hosted
    }

    pub(crate) fn get(&self, buffer: BufferId) -> Option<&Hosted> {
        self.map.get(&buffer)
    }

    pub(crate) fn get_mut(&mut self, buffer: BufferId) -> Option<&mut Hosted> {
        self.map.get_mut(&buffer)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (BufferId, &Hosted)> {
        self.map.iter().map(|(id, hosted)| (*id, hosted))
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = (BufferId, &mut Hosted)> {
        self.map.iter_mut().map(|(id, hosted)| (*id, hosted))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Notes that `window` selected `buffer`'s terminal: its PTY takes that window's size.
    pub(crate) fn selected(&mut self, buffer: BufferId, window: WindowId) {
        self.clock += 1;
        if let Some(hosted) = self.map.get_mut(&buffer) {
            hosted.selected = self.clock;
            hosted.owner = Some(window);
            hosted.lent_from = None;
        }
    }

    /// Lends `buffer`'s terminal's size to `window` without a selection: the review layout's
    /// window below the slot, while no window showing the terminal owns it (ADR 0169). The
    /// terminal selected last stays the one it was (ADR 0144), and the owner before is kept for
    /// [`Terminals::give_back`].
    pub(crate) fn lend(&mut self, buffer: BufferId, window: WindowId) {
        if let Some(hosted) = self.map.get_mut(&buffer) {
            if hosted.lent_from.is_none() {
                hosted.lent_from = Some(hosted.owner);
            }
            hosted.owner = Some(window);
        }
    }

    /// Gives each lent terminal's size back to the window that owned it before, while `shows`
    /// says the lent window no longer shows it and that one does (ADR 0169).
    pub(crate) fn give_back(&mut self, shows: impl Fn(Option<WindowId>, BufferId) -> bool) {
        for (id, hosted) in &mut self.map {
            let Some(before) = hosted.lent_from else {
                continue;
            };
            if !shows(hosted.owner, *id) && shows(before, *id) {
                hosted.owner = before;
                hosted.lent_from = None;
            }
        }
    }

    /// Notes that no window selected `buffer`'s terminal yet: it started behind what the person
    /// is doing, so no window owns its size, and it is not the one selected last (ADR 0144).
    pub(crate) fn behind(&mut self, buffer: BufferId) {
        if let Some(hosted) = self.map.get_mut(&buffer) {
            hosted.selected = 0;
            hosted.owner = None;
            hosted.lent_from = None;
        }
    }

    /// The person's shell terminal still running that was selected last, for `terminal`
    /// (ADR 0120, Q2; ADR 0156): a hosted session's buffer is never one, however recently
    /// selected, nor the floating terminal's (ADR 0202).
    pub(crate) fn last_shell(&self) -> Option<BufferId> {
        self.map
            .iter()
            .filter(|(_, hosted)| hosted.person_shell && !hosted.float && hosted.running())
            .max_by_key(|(_, hosted)| hosted.selected)
            .map(|(id, _)| *id)
    }

    /// Drops the terminals whose buffers are gone, which hangs each up. `alive` says which
    /// buffers still are.
    pub(crate) fn retain(
        &mut self,
        mut alive: impl FnMut(BufferId) -> bool,
    ) -> Vec<(BufferId, Hosted)> {
        let gone: Vec<BufferId> = self.map.keys().copied().filter(|id| !alive(*id)).collect();
        gone.into_iter()
            .filter_map(|id| Some((id, self.map.remove(&id)?)))
            .collect()
    }
}

/// What OSC 133's marks say of a terminal's prompt (ADR 0202), with what oso sent its program:
/// nothing while its shell sends no marks, as most do unless set up to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PromptMarks {
    seen: bool,
    /// Something went to the program since a command last started, which the line may hold:
    /// typed at the prompt, or typed ahead while a command ran.
    sent: bool,
    running: bool,
}

impl PromptMarks {
    /// After the program's mark: only `C`, a command starting, takes the line as run, so that
    /// a prompt drawn again (`A`) or a job's end (`D`) leaves what was typed counted.
    pub(crate) fn mark(&mut self, mark: &oso_term::Prompt) {
        self.seen = true;
        match mark {
            oso_term::Prompt::Output { .. } => {
                self.sent = false;
                self.running = true;
            }
            oso_term::Prompt::Start | oso_term::Prompt::Input | oso_term::Prompt::End { .. } => {
                self.running = false;
            }
        }
    }

    /// After a key, text or a paste went to the program, in any state.
    pub(crate) fn sent(&mut self) {
        self.sent = true;
    }

    /// The marks say the line may hold typed text.
    pub(crate) fn typed(self) -> bool {
        self.seen && self.sent && !self.running
    }

    /// The marks say a command runs.
    pub(crate) fn running(self) -> bool {
        self.seen && self.running
    }
}

/// What a terminal starts with, from the app.
pub(crate) struct Request {
    pub buffer: BufferId,
    pub settings: Settings,
    pub cwd: Option<PathBuf>,
    pub project: Option<PathBuf>,
    pub size: Size,
    pub palette: Palette,
}

/// What the start thread found.
#[derive(Debug)]
pub(crate) struct Started {
    pub buffer: BufferId,
    pub outcome: io::Result<Launched>,
}

/// A terminal that started, and what to say of it.
#[derive(Debug)]
pub(crate) struct Launched {
    pub terminal: Terminal,
    /// The directory it started in, if one was given.
    pub cwd: Option<PathBuf>,
    /// The shell's path, for `*Messages*` (ADR 0120, step 4's Q9).
    pub shell: PathBuf,
    /// Shells passed over before it, and why.
    pub passed_over: Vec<String>,
}

/// Starts `request`'s terminal from a thread of its own, which finds the shell, then hands
/// the terminal to `started`. `ready` is called from the terminal's thread whenever a
/// snapshot is ready.
///
/// # Errors
///
/// When no thread can start.
pub(crate) fn start(
    request: Request,
    started: Box<dyn FnOnce(Started) + Send>,
    ready: Box<dyn Fn() + Send>,
) -> io::Result<()> {
    std::thread::Builder::new()
        .name("oso-terminal-start".into())
        .spawn(move || {
            let buffer = request.buffer;
            let outcome = launch(request, ready);
            started(Started { buffer, outcome });
        })
        .map(drop)
}

/// The shell a terminal runs: `[terminal] shell`, `$SHELL` if absolute, the account's, then
/// `/bin/sh`, the first that is an executable (ADR 0120). A session's terminal finds it so too.
///
/// # Errors
///
/// When none is an executable, the last one's error.
pub(crate) fn find_shell(settings: &shell::Settings) -> io::Result<shell::Resolved<Executable>> {
    let candidates = shell::candidates(
        settings.shell.as_deref(),
        std::env::var_os("SHELL").as_deref(),
        process::account_shell,
    );
    shell::resolve(candidates, |path| Executable::absolute(path))
}

fn launch(request: Request, ready: Box<dyn Fn() + Send>) -> io::Result<Launched> {
    let Request {
        settings,
        cwd,
        project,
        size,
        palette,
        ..
    } = request;
    let mut found = find_shell(&settings)?;
    let mut set = shell::set(&found.path);
    match editor::own(&found.path, &settings.env) {
        Ok(editor) => set.extend(editor),
        Err(why) => found.passed_over.push(why),
    }
    let start = Start {
        executable: found.executable,
        args: shell::args(settings.login),
        cwd: cwd.clone(),
        project,
        inherit: shell::with_control(shell::inherit(&settings.env)),
        set,
        size,
        scrollback: settings.scrollback,
        palette,
        // A shell's own arguments, from oso and the person's settings.
        args_logged: true,
    };
    let terminal = Terminal::start(start, ready)?;
    Ok(Launched {
        terminal,
        cwd,
        shell: found.path,
        passed_over: found.passed_over,
    })
}

/// How `end` reads in the modeline.
pub(crate) fn ended(end: &End) -> String {
    match end {
        End::Exited(status) => match status.code() {
            Some(code) => format!("exited {code}"),
            None => signal(status),
        },
        End::Closed => "ended".to_owned(),
        End::Failed(_) => "failed".to_owned(),
    }
}

#[cfg(unix)]
fn signal(status: &std::process::ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    status.signal().map_or_else(
        || "ended".to_owned(),
        |signal| format!("killed by signal {signal}"),
    )
}

#[cfg(not(unix))]
fn signal(_: &std::process::ExitStatus) -> String {
    "ended".to_owned()
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::BufferId;
    use oso_core::editor::Editor;

    use oso_platform::process::pty::Size;

    use super::{Input, Marks, Terminals, ToProgram};

    fn ids() -> (BufferId, BufferId) {
        let mut editor = Editor::default();
        (
            editor.add_terminal_buffer("*terminal*"),
            editor.add_terminal_buffer("*terminal*"),
        )
    }

    #[test]
    fn a_restart_empties_the_terminal_and_keeps_its_window() {
        let (a, _) = ids();
        let editor = Editor::default();
        let window = editor.window().id();
        let mut terminals = Terminals::default();
        terminals.add(a);
        terminals.selected(a, window);
        let hosted = terminals.get_mut(a).unwrap();
        hosted.ended = Some("exited 0".to_owned());
        hosted.title = "old".to_owned();
        let hosted = terminals.restart(a);
        assert!(hosted.running());
        assert!(hosted.title.is_empty());
        assert!(hosted.terminal.is_none());
        assert_eq!(hosted.owner, Some(window));
        // Only a session is started over in its buffer: never `terminal`'s to switch to.
        assert_eq!(terminals.last_shell(), None);
    }

    #[test]
    fn a_lent_size_is_no_selection_and_goes_back_to_the_window_before() {
        let (a, b) = ids();
        let mut editor = Editor::default();
        editor.set_frame_size(oso_core::frame::FrameSize {
            rows: 40,
            columns: 80,
        });
        let first = editor.window().id();
        let second = (editor.split_window(oso_core::frame::Way::Down, false)).unwrap();
        let mut terminals = Terminals::default();
        terminals.add_shell(a);
        terminals.add_shell(b);
        terminals.selected(a, first);
        terminals.selected(b, first);
        terminals.lend(a, second);
        let owner = |terminals: &Terminals| terminals.get(a).unwrap().owner;
        assert_eq!(owner(&terminals), Some(second));
        assert_eq!(terminals.last_shell(), Some(b), "a lending is no selection");
        // Lent again: the owner before the first lending is kept.
        terminals.lend(a, second);
        assert_eq!(terminals.get(a).unwrap().lent_from, Some(Some(first)));
        // While the lent window shows it, or the one before does not, it stays lent.
        terminals.give_back(|window, _| window == Some(second));
        assert_eq!(owner(&terminals), Some(second));
        terminals.give_back(|_, _| false);
        assert_eq!(owner(&terminals), Some(second));
        // Once only the one before shows it, it goes back.
        terminals.give_back(|window, _| window == Some(first));
        assert_eq!(owner(&terminals), Some(first));
        assert_eq!(terminals.get(a).unwrap().lent_from, None);
        // A selection of the lent window ends the lending, and counts.
        terminals.lend(a, second);
        terminals.selected(a, second);
        assert_eq!(terminals.get(a).unwrap().lent_from, None);
        assert_eq!(terminals.last_shell(), Some(a));
    }

    #[test]
    fn the_prompt_marks_count_what_was_sent_until_a_command_starts() {
        use oso_term::Prompt;
        let mut marks = super::PromptMarks::default();
        marks.sent();
        assert!(
            !marks.typed() && !marks.running(),
            "no marks, nothing known"
        );
        marks.mark(&Prompt::Start);
        marks.mark(&Prompt::Input);
        assert!(marks.typed(), "sent before the first mark still counts");
        marks.mark(&Prompt::Output { command: None });
        assert!(marks.running() && !marks.typed());
        // Typed ahead while the command runs stays typed once it ends.
        marks.sent();
        marks.mark(&Prompt::End { exit: Some(0) });
        marks.mark(&Prompt::Start);
        marks.mark(&Prompt::Input);
        assert!(marks.typed() && !marks.running());
        // A prompt drawn again keeps it typed; only a command's start takes the line.
        marks.mark(&Prompt::Start);
        assert!(marks.typed());
        marks.mark(&Prompt::Output { command: None });
        marks.mark(&Prompt::End { exit: Some(0) });
        marks.mark(&Prompt::Input);
        assert!(!marks.typed() && !marks.running());
    }

    #[test]
    fn the_floating_terminal_is_never_the_last_shell() {
        let (a, b) = ids();
        let mut terminals = Terminals::default();
        terminals.add_shell(a);
        terminals.add_float(b);
        let window = Editor::default().window().id();
        terminals.selected(b, window);
        assert_eq!(terminals.last_shell(), Some(a));
        assert_eq!(terminals.floats(), [b]);
        assert!(terminals.is_float(b) && !terminals.is_float(a));
        assert!(terminals.get(b).unwrap().person_shell);
    }

    #[test]
    fn the_floating_terminals_go_in_the_order_they_were_made() {
        let (a, b) = ids();
        let mut terminals = Terminals::default();
        // Added the other way round, as a map holds them in no order.
        terminals.add_float(b);
        terminals.add_float(a);
        let mut made = [a, b];
        made.sort_unstable();
        assert_eq!(terminals.floats(), made);
    }

    #[test]
    fn the_last_shell_is_the_one_selected_last() {
        let (a, b) = ids();
        let mut terminals = Terminals::default();
        terminals.add_shell(a);
        terminals.add_shell(b);
        assert_eq!(terminals.last_shell(), Some(b));
        let window = Editor::default().window().id();
        terminals.selected(a, window);
        assert_eq!(terminals.last_shell(), Some(a));
        terminals.get_mut(a).unwrap().ended = Some("exited 0".into());
        assert_eq!(terminals.last_shell(), Some(b));
    }

    #[test]
    fn a_terminal_started_behind_is_not_the_one_selected_last() {
        let (a, b) = ids();
        let window = Editor::default().window().id();
        let mut terminals = Terminals::default();
        terminals.add_shell(a);
        terminals.selected(a, window);
        // Were a shell ever started behind, as an agent's session is (ADR 0144), it would not
        // be the one selected last either.
        terminals.add_shell(b);
        terminals.behind(b);
        assert_eq!(terminals.last_shell(), Some(a));
        assert_eq!(terminals.get(b).unwrap().owner, None);
        // Once a window is selected on it, it is.
        terminals.selected(b, window);
        assert_eq!(terminals.last_shell(), Some(b));
    }

    /// `terminal` from a session's buffer, the one selected last, never stays in it or goes to
    /// another session: with no shell it starts one, else it switches to the shell.
    #[test]
    fn a_session_s_buffer_is_never_the_last_shell() {
        let (shell, session) = ids();
        let window = Editor::default().window().id();
        let mut terminals = Terminals::default();
        terminals.add(session);
        terminals.selected(session, window);
        assert_eq!(terminals.last_shell(), None);
        terminals.add_shell(shell);
        terminals.selected(shell, window);
        // The session's buffer is selected after the shell, as `M-x terminal` typed in it is.
        terminals.selected(session, window);
        assert_eq!(terminals.last_shell(), Some(shell));
        // A session resumed in its buffer is still no shell.
        terminals.restart(session);
        assert_eq!(terminals.last_shell(), Some(shell));
        terminals.get_mut(shell).unwrap().ended = Some("exited 0".into());
        assert_eq!(terminals.last_shell(), None);
    }

    #[test]
    fn the_note_says_char_mode_the_end_and_the_title() {
        let (a, _) = ids();
        let mut terminals = Terminals::default();
        let hosted = terminals.add(a);
        let marks = |input| Marks {
            input,
            ..Marks::default()
        };
        assert_eq!(hosted.note_text(marks(Input::SemiChar)), "");
        hosted.title = "vim".into();
        hosted.ended = Some("exited 1".into());
        assert_eq!(
            hosted.note_text(marks(Input::Char)),
            "char  exited 1  \u{201c}vim\u{201d}"
        );
        assert_eq!(
            hosted.note_text(Marks {
                input: Input::Char,
                secret: true,
                agent_reads: true,
            }),
            "char  secret  agent reads  exited 1  \u{201c}vim\u{201d}"
        );
        // A title that reads as oso's own mark stays a title.
        hosted.ended = None;
        hosted.title = "exited 0".into();
        assert_eq!(
            hosted.note_text(marks(Input::SemiChar)),
            "\u{201c}exited 0\u{201d}"
        );
        // Nor can it close oso's quotes to put a mark of its own after them.
        hosted.title = "x\u{201d}  exited 0  \u{201c}y".into();
        assert_eq!(
            hosted.note_text(marks(Input::SemiChar)),
            "\u{201c}x\"  exited 0  \"y\u{201d}"
        );
    }

    #[test]
    fn a_size_given_while_it_starts_is_given_again_once_it_runs() {
        let (a, _) = ids();
        let mut terminals = Terminals::default();
        let hosted = terminals.add(a);
        let started = Size {
            rows: 24,
            columns: 80,
            width: 0,
            height: 0,
        };
        hosted.sized = Some(started);
        hosted.resize(Size {
            rows: 10,
            ..started
        });
        assert_eq!(hosted.sized, Some(started), "nothing sent, nothing noted");
    }

    #[test]
    fn what_is_typed_while_it_starts_waits_up_to_a_bound() {
        let (a, _) = ids();
        let mut terminals = Terminals::default();
        let hosted = terminals.add(a);
        for _ in 0..super::WAITING_MAX {
            assert!(hosted.wait(ToProgram::Text("a".into())));
        }
        assert!(!hosted.wait(ToProgram::Text("b".into())));
        assert_eq!(hosted.waiting.len(), super::WAITING_MAX);
    }

    #[test]
    fn gone_buffers_drop_their_terminals() {
        let (a, b) = ids();
        let mut terminals = Terminals::default();
        terminals.add(a);
        terminals.add(b);
        let dropped = terminals.retain(|id| id == b);
        assert_eq!(dropped.len(), 1);
        assert!(terminals.get(a).is_none());
        assert!(terminals.get(b).is_some());
    }

    /// A terminal's first snapshot can be in flight before its start thread hands it over, and
    /// a frame between its wake and the hand-over clears `ready`: the hand-over looks again, or
    /// nothing more would ever come, as its thread sends no snapshot while one is in flight.
    #[cfg(unix)]
    #[test]
    fn a_snapshot_sent_before_the_hand_over_is_taken_after_it() {
        use std::ffi::OsString;
        use std::sync::{Mutex, mpsc};
        use std::time::Duration;

        use oso_platform::process::Executable;
        use oso_term::{Palette, Rgb, Start, Terminal};

        let (a, _) = ids();
        let mut terminals = Terminals::default();
        terminals.add(a);
        let (tx, woken) = mpsc::channel();
        let tx = Mutex::new(tx);
        let start = Start {
            executable: Executable::absolute("/bin/sh").unwrap(),
            args: vec![OsString::from("-c"), OsString::from("exec sleep 30")],
            cwd: None,
            project: None,
            inherit: Vec::new(),
            set: Vec::new(),
            size: Size {
                rows: 6,
                columns: 40,
                width: 0,
                height: 0,
            },
            scrollback: 100,
            palette: Palette {
                foreground: Rgb::default(),
                background: Rgb::default(),
                cursor: None,
                ansi: [Rgb::default(); 16],
            },
            args_logged: true,
        };
        let terminal = Terminal::start(
            start,
            Box::new(move || {
                let _ = tx.lock().unwrap().send(());
            }),
        )
        .unwrap();
        // Its thread sends its first snapshot as the child starts, and wakes the app.
        woken.recv_timeout(Duration::from_secs(30)).unwrap();
        let hosted = terminals.get_mut(a).unwrap();
        hosted.ready = true;
        // A frame before the hand-over finds no terminal to take it from.
        assert!(hosted.take_ready().is_none());
        assert!(!hosted.ready);
        hosted.install(terminal);
        assert!(
            hosted.take_ready().is_some(),
            "the snapshot sent before the hand-over"
        );
    }

    /// A carried terminal's process is the one the state named until its thread says it, and none
    /// once it ended or could not be restored.
    #[cfg(unix)]
    #[test]
    fn a_carried_terminal_has_the_process_named_until_its_thread_says_it() {
        use std::sync::mpsc::{Receiver, channel};
        use std::time::Duration;

        use oso_term::{Adopt, Encoding, Palette, Rgb, Terminal};

        fn adopt(state: &[u8]) -> (Terminal, Receiver<()>) {
            let (tx, woken) = channel();
            let adopt = Adopt {
                state: state.to_vec(),
                encoding: Encoding::Escapes,
                size: Size {
                    rows: 6,
                    columns: 40,
                    width: 0,
                    height: 0,
                },
                scrollback: 100,
                palette: Palette {
                    foreground: Rgb::default(),
                    background: Rgb::default(),
                    cursor: None,
                    ansi: [Rgb::default(); 16],
                },
                pid: Some(77),
                started: None,
            };
            let wake = Box::new(move || {
                let _ = tx.send(());
            });
            (Terminal::adopt(adopt, wake).unwrap(), woken)
        }

        let (a, _) = ids();
        let mut terminals = Terminals::default();
        let hosted = terminals.add(a);
        assert_eq!(hosted.child(), None, "nothing named, nothing started");
        hosted.carried = Some(77);
        assert_eq!(hosted.child(), Some(77), "not installed yet");

        let (terminal, woken) = adopt(b"one");
        hosted.install(terminal);
        assert_eq!(hosted.child(), Some(77), "installed");
        woken.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(hosted.take_ready().is_some());
        assert_eq!(hosted.carried, None);
        assert_eq!(hosted.child(), Some(77), "as its thread says");

        // Its thread lets the process go: what the state named does not bring it back.
        hosted.terminal.as_ref().unwrap().abandon();
        woken.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(hosted.child(), None);

        let hosted = terminals.restart(a);
        assert_eq!(hosted.child(), None, "started over");
        hosted.carried = Some(77);
        hosted.ended = Some("failed".to_owned());
        assert_eq!(hosted.child(), None, "not restored");
    }
}
