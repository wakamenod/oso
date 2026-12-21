//! The floating terminals (ADR 0202, ADR 0297), as the author's popterm: terminals such as
//! `*float-terminal*` and `*float-terminal*<2>`, one at a time in the buffer float (ADR 0193),
//! which `` C-` `` shows and hides and `C-M-p` moves, or in a window split below the whole tiled
//! area, which ``C-M-` `` shows and hides; `C-~` shows one and types `cd` to the directory of the
//! buffer it was shown from. With several, the key asks which one (`several`); with `C-u`, it
//! starts a new one. Hidden, their programs keep running; once one ends, its buffer goes and the
//! echo area says how it ended. Where they show is kept here for the instance, carried over a
//! restart and never written.
//!
//! Must not depend on: how a frame is drawn, beyond the size of a cell.

use std::path::{Path, PathBuf};

use oso_core::buffer::BufferId;
use oso_core::editor::FloatAsk;
use oso_core::frame::{Bound, FloatPlace, Percent};
use oso_core::window::WindowId;
use oso_platform::process::pty::Size;
use oso_term::Busy;

use crate::app::App;
use crate::commands::terminal::float as commands_float;
use crate::terminal::hosted::Request;

/// Its share of the tiled area's columns and rows, as the author's popterm takes (ADR 0202).
const SHARE: Percent = Percent::new(62);

/// The fewest columns it takes, room allowing, as popterm's `popterm-posframe-min-width`.
const LEAST_COLUMNS: usize = 100;

/// The share of the tiled area's rows its split window takes, as popterm's `popterm-size`.
const WINDOW_SHARE: Percent = Percent::new(30);

mod rows;
mod several;
mod sides;
mod turns;

pub(super) use several::Asking;

/// Where a command asked it to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shows {
    Float,
    Window,
}

/// Where the floating terminal shows (ADR 0202).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FloatAt {
    Top,
    #[default]
    Centre,
    Bottom,
}

impl FloatAt {
    /// Where `C-M-p` moves it from here: top, then the center, then the bottom, then the top.
    pub(crate) fn next(self) -> FloatAt {
        match self {
            FloatAt::Top => FloatAt::Centre,
            FloatAt::Centre => FloatAt::Bottom,
            FloatAt::Bottom => FloatAt::Top,
        }
    }

    /// Its name, in the carried state, the dev state and the echo area.
    pub(crate) fn name(self) -> &'static str {
        match self {
            FloatAt::Top => "top",
            FloatAt::Centre => "center",
            FloatAt::Bottom => "bottom",
        }
    }

    /// The place [`FloatAt::name`] names.
    pub(crate) fn from_name(name: &str) -> Option<FloatAt> {
        [FloatAt::Top, FloatAt::Centre, FloatAt::Bottom]
            .into_iter()
            .find(|at| at.name() == name)
    }

    /// Its place as the buffer float takes it: 62% of the tiled area's columns, at least 100,
    /// and 62% of its rows.
    pub(crate) fn place(self) -> FloatPlace {
        let columns = Bound {
            max: usize::MAX,
            share: SHARE,
            least: LEAST_COLUMNS,
        };
        let rows = Bound {
            max: usize::MAX,
            share: SHARE,
            least: 0,
        };
        match self {
            FloatAt::Top => FloatPlace::Top { columns, rows },
            FloatAt::Centre => FloatPlace::Centred { columns, rows },
            FloatAt::Bottom => FloatPlace::Bottom { columns, rows },
        }
    }
}

impl App {
    /// What a command asked of the floating terminals.
    pub(super) fn float_asked(&mut self, ask: FloatAsk) {
        let asking = |shows, cd| Asking {
            shows,
            cd,
            prompt: None,
        };
        match ask {
            FloatAsk::Toggle(new) => self.float_toggle(asking(Shows::Float, false), new),
            FloatAsk::ToggleCd(new) => self.float_toggle(asking(Shows::Float, true), new),
            FloatAsk::WindowToggle(new) => self.float_toggle(asking(Shows::Window, false), new),
            FloatAsk::CyclePosition => self.float_cycle_position(),
            FloatAsk::Show(name) => self.float_picked(&name),
            FloatAsk::Next => self.float_turn(true),
            FloatAsk::Previous => self.float_turn(false),
        }
        self.list_floats();
        self.request_redraw();
    }

    /// The floating terminal's buffer while the buffer float shows it, and its window.
    pub(in crate::app) fn float_shown(&self) -> Option<(WindowId, BufferId)> {
        let float = (self.editor.buffer_float()).filter(|id| self.terminals.map.is_float(*id))?;
        self.editor.buffer_float_layout()?;
        let window = self.editor.current().0;
        (window.buffer() == float).then(|| (window.id(), float))
    }

    /// The window ``C-M-` `` split below the tiled area, while it is tiled and shows a floating
    /// terminal, and the window selected before it. One that shows another buffer since is an
    /// ordinary window.
    fn float_window(&self) -> Option<(WindowId, WindowId)> {
        if self.terminals.float_window.is_empty() {
            return None;
        }
        let (split, before) = *self.terminals.float_window.get(&self.float_side())?;
        let shows = (self.editor.window_by_id(split))
            .is_some_and(|window| self.terminals.map.is_float(window.buffer()));
        (shows && self.editor.frame().regions(split).is_some()).then_some((split, before))
    }

    /// Forgets the side in front's split window once it shows another buffer or is gone: it
    /// is an ordinary window from then on, which no key of the floating terminal's deletes.
    /// Another side's is out of the frame with its tree, and kept (ADR 0297).
    pub(super) fn forget_float_window(&mut self) {
        if !self.terminals.float_window.is_empty() && self.float_window().is_none() {
            let side = self.float_side();
            self.terminals.float_window.remove(&side);
        }
    }

    /// `` C-` ``, `C-~` and ``C-M-` ``: hides the floating terminal that shows, wherever it
    /// shows, as each of popterm's keys does; else shows one where `asking` says, starting the
    /// first, and with `cd` types its `cd`. With several, it asks which one first (ADR 0297).
    /// With `new`, from `C-u`, it starts a new one by that name, whatever shows. Hiding the
    /// float while it shows a terminal's copy leaves copy mode (ADR 0268).
    fn float_toggle(&mut self, asking: Asking, new: Option<String>) {
        let hid = self.hide_floats();
        let base = self.float_base();
        if let Some(name) = new {
            let name = commands_float::buffer_name(&base, &name);
            // Another side's, or a buffer that is none, may have the name (ADR 0297, Q10).
            if self
                .editor
                .buffers()
                .any(|(_, buffer)| buffer.name() == name)
            {
                return self
                    .editor
                    .message(format!("A buffer is named {name} already"));
            }
            return self.float_start(asking, &name);
        }
        if hid {
            return;
        }
        match self.live_floats()[..] {
            [] => {
                let name = self.free_float_name(&base);
                self.float_start(asking, &name);
            }
            [id] => self.float_show(asking, id),
            _ => self.ask_which_float(asking),
        }
    }

    /// Hides the floating terminal that shows, in the float or its split window, or its copy:
    /// whether one showed.
    fn hide_floats(&mut self) -> bool {
        let float = (self.editor.buffer_float()).is_some_and(|id| self.terminals.map.is_float(id));
        if float || self.float_copy_shown().is_some() {
            self.editor.close_buffer_float();
            return true;
        }
        if let Some((split, before)) = self.float_window() {
            self.close_float_window(split, before);
            return true;
        }
        false
    }

    /// Starts a new floating terminal named `name`, or the first free name after it, and shows
    /// it where `asking` says. `C-~`'s starts where it would `cd` to, and types nothing.
    fn float_start(&mut self, asking: Asking, name: &str) {
        let target = asking.cd.then(|| self.cd_target()).flatten();
        let (id, (cwd, project)) = self.new_float(name, target.clone());
        let window = self.show_float_where(asking.shows, id);
        if window.is_some() {
            self.choose_ascii_for_terminal();
        }
        self.start_float_shell(id, window, cwd, project);
        self.float_cd_after(asking.cd, window, id, target);
    }

    /// Shows the floating terminal `id` where `asking` says, and with `cd` types its `cd`.
    fn float_show(&mut self, asking: Asking, id: BufferId) {
        // Where `C-~` goes, from the buffer it is shown from.
        let target = asking.cd.then(|| self.cd_target()).flatten();
        let window = self.show_float_where(asking.shows, id);
        if window.is_some() {
            self.choose_ascii_for_terminal();
        }
        self.float_cd_after(asking.cd, window, id, target);
    }

    fn show_float_where(&mut self, shows: Shows, id: BufferId) -> Option<WindowId> {
        match shows {
            Shows::Float => self.show_float(id),
            Shows::Window => self.show_float_window(id),
        }
    }

    /// `C-~`'s `cd` into the floating terminal `id` once it shows in `window`, to `target`.
    fn float_cd_after(
        &mut self,
        cd: bool,
        window: Option<WindowId>,
        id: BufferId,
        target: Option<PathBuf>,
    ) {
        if cd && window.is_some() {
            match target {
                Some(target) => self.float_cd(id, &target),
                None => self.editor.message(format!("{NO_DIRECTORY}: no cd")),
            }
        }
    }

    /// Where `C-~` sends the floating terminal: the directory the buffer selected stands in
    /// (ADR 0141), or, from a terminal, where that one started, as what a program says of its
    /// directory (OSC 7) never chooses where a process starts or runs. None from a terminal
    /// that says none.
    fn cd_target(&self) -> Option<PathBuf> {
        let (window, buffer) = self.editor.tiled();
        if buffer.is_terminal() {
            return buffer.directory().map(Path::to_path_buf);
        }
        Some(self.editor.default_directory(window.buffer()))
    }

    /// Takes away the floating terminal `id`'s buffer, its float or split window, and its
    /// terminal at once.
    fn let_float_go(&mut self, id: BufferId) {
        if self.editor.buffer_float() == Some(id) {
            self.editor.close_buffer_float();
        }
        if let Some((split, before)) = self.float_window() {
            let shows = (self.editor.window_by_id(split)).map(|window| window.buffer());
            if shows == Some(id) {
                self.close_float_window(split, before);
            }
        }
        self.terminals.float_last.retain(|_, last| *last != id);
        self.terminals.float_sides.remove(&id);
        self.terminals.float_carried.remove(&id);
        self.editor.kill_buffer(id);
        // Dropping it hangs it up; its thread finishes on its own.
        drop(self.terminals.map.retain(|kept| kept != id));
    }

    /// `C-M-p`: the next place, where the float moves at once if it holds a floating
    /// terminal, or its copy (ADR 0268). The PTY keeps its size, as each place's is the same.
    fn float_cycle_position(&mut self) {
        let at = self.terminals.float_at.next();
        self.terminals.float_at = at;
        if let Some((copy, _)) = self.float_copy_shown() {
            if let Err(refused) = self.editor.show_in_terminal_float(copy, at.place()) {
                self.editor.message(refused.to_string());
            }
            return;
        }
        match (self.editor.buffer_float()).filter(|id| self.terminals.map.is_float(*id)) {
            Some(id) => {
                self.show_float(id);
            }
            None => self.editor.message(format!(
                "The floating terminal will show at the {}",
                at.name()
            )),
        }
    }

    /// Shows the floating terminal `id` in the float, where it shows now, which owns its PTY's
    /// size from now on. Returns the float's window.
    pub(super) fn show_float(&mut self, id: BufferId) -> Option<WindowId> {
        if let Err(refused) = self
            .editor
            .open_terminal_float(id, self.terminals.float_at.place())
        {
            self.editor.message(refused.to_string());
            return None;
        }
        let (window, _) = self.float_shown()?;
        self.terminals.map.selected(id, window);
        let side = self.float_side();
        self.terminals.float_last.insert(side, id);
        Some(window)
    }

    /// Shows the floating terminal `id` in a window split below the whole tiled area, 30% of
    /// its rows, and selects it. Returns that window.
    fn show_float_window(&mut self, id: BufferId) -> Option<WindowId> {
        let before = self.editor.tiled().0.id();
        match self.editor.split_frame_below(WINDOW_SHARE) {
            Ok(split) => {
                self.editor.show(id);
                self.terminals.map.selected(id, split);
                let side = self.float_side();
                self.terminals
                    .float_window
                    .insert(side.clone(), (split, before));
                self.terminals.float_last.insert(side, id);
                Some(split)
            }
            Err(too_small) => {
                self.editor.message(too_small.to_string());
                None
            }
        }
    }

    /// Deletes the split window, and selects the window selected before it again.
    fn close_float_window(&mut self, split: WindowId, before: WindowId) {
        let side = self.float_side();
        self.terminals.float_window.remove(&side);
        self.editor.select_window(split);
        if let Err(sole) = self.editor.delete_window() {
            self.editor.message(sole.to_string());
            return;
        }
        self.editor.select_window(before);
    }

    /// A new floating terminal's buffer, named `name` or the first free name after it, its
    /// program not started yet, and where it starts: in `cwd` where given, else where
    /// `terminal` would start it, from the buffer selected before it shows.
    fn new_float(
        &mut self,
        name: &str,
        cwd: Option<PathBuf>,
    ) -> (BufferId, (Option<PathBuf>, Option<PathBuf>)) {
        let cwd = cwd.or_else(|| self.terminal_directory());
        let project = self.terminal_project();
        let id = self.editor.add_terminal_buffer(name);
        self.terminals.map.add_float(id);
        // The side in front's from now on, as long as it runs (ADR 0297).
        let side = self.float_side();
        self.terminals.float_sides.insert(id, side);
        // It stands where it starts until its program says otherwise (ADR 0141).
        if let Some(cwd) = &cwd {
            self.editor.set_buffer_directory(id, cwd.clone());
        }
        // From now on, until it ends or fails: a restart or an exit started before the shell
        // is found would end the child about to start.
        self.editor.set_running(id, true);
        (id, (cwd, project))
    }

    /// Starts the floating terminal `id`'s shell, at the size of `window`, where it shows.
    fn start_float_shell(
        &mut self,
        id: BufferId,
        window: Option<WindowId>,
        cwd: Option<PathBuf>,
        project: Option<PathBuf>,
    ) {
        let size = (window.and_then(|window| self.window_size(window))).unwrap_or(Size {
            rows: 24,
            columns: 80,
            width: 0,
            height: 0,
        });
        if let Some(hosted) = self.terminals.map.get_mut(id) {
            hosted.sized = Some(size);
        }
        let request = Request {
            buffer: id,
            settings: self.terminal_settings(),
            cwd,
            project,
            size,
            palette: self.terminal_palette(),
        };
        self.start_shell(request);
    }

    /// `C-~`'s `cd` into the floating terminal `id`, to `target`, typed as the person would,
    /// with its `RET` in one send, or why not in the echo area.
    fn float_cd(&mut self, id: BufferId, target: &Path) {
        // The shell that reads it: the one it started, else, carried over a restart, the one
        // it would start.
        let configured = self.terminal_settings().shell;
        let (Some(buffer), Some(hosted)) = (self.editor.buffer(id), self.terminals.map.get_mut(id))
        else {
            return;
        };
        let shell = (hosted.shell.clone())
            .or(configured)
            .or_else(|| std::env::var_os("SHELL").map(PathBuf::from));
        // Where it started (ADR 0141) counts for its first `cd` only, as its program may have
        // moved since without saying so.
        let first = !std::mem::replace(&mut hosted.cd_asked, true);
        let facts = CdFacts {
            starting: hosted.terminal.is_none(),
            password: super::reads_a_password(buffer),
            busy: buffer.is_busy(),
            typed: hosted.prompt.typed(),
            running: hosted.prompt.running(),
            shell: shell.as_deref(),
            started_in: buffer.directory().filter(|_| first),
        };
        match cd_line(target, &facts) {
            Ok(Some(line)) => self.send_cd(id, format!("{line}\r")),
            Ok(None) => {}
            Err(why) => self.editor.message(format!("{why}: no cd")),
        }
    }

    /// Sends `line` to the floating terminal `id` as typed text, which its thread writes only
    /// if, just before, it sees no password prompt and no job in the foreground: what
    /// `float_cd` read of them came from a snapshot that may be a while old, 250 ms or more
    /// while the float was hidden. A refusal comes back as `Event::NotSent` ([`not_sent`]).
    fn send_cd(&mut self, id: BufferId, line: String) {
        self.clear_terminal_selection(id);
        let Some(hosted) = self.terminals.map.get_mut(id) else {
            return;
        };
        hosted.prompt.sent();
        let Some(terminal) = &hosted.terminal else {
            return self.no_program(id);
        };
        if terminal.send_unless_busy(line.into_bytes()).is_err() {
            self.editor
                .message("The terminal's input is full; text dropped");
        }
    }

    /// Once the floating terminal `id`'s program ended: the float or the window that showed it
    /// no longer does, its buffer goes, and the echo area says how it ended (ADR 0202). The
    /// others stay (ADR 0297). Whether `id` was a floating terminal's.
    pub(super) fn float_ended(&mut self, id: BufferId, how: &str) -> bool {
        if !self.terminals.map.is_float(id) {
            return false;
        }
        let name = (self.editor.buffer(id))
            .map_or_else(|| commands_float::NAME.to_owned(), |b| b.name().to_owned());
        self.let_float_go(id);
        self.list_floats();
        self.editor.message(format!("{name} {how}"));
        self.request_redraw();
        true
    }
}

/// What the echo area says once the floating terminal's thread did not type `C-~`'s `cd`,
/// as it saw `busy` just before: the only bytes the app sends unless the program is busy.
pub(super) fn not_sent(busy: Busy) -> String {
    let why = match busy {
        Busy::Password => PASSWORD,
        Busy::Job => JOB,
    };
    format!("{why}: no cd")
}

/// Why `C-~` types nothing while the floating terminal reads a password, or runs a job.
const PASSWORD: &str = "The floating terminal reads a password";
const JOB: &str = "A job runs in the floating terminal";

/// Why `C-~` types nothing where the buffer it was shown from says no directory.
const NO_DIRECTORY: &str = "The terminal beneath started in no directory oso knows";

/// The shells whose reading of `'…'` and `'\''` `cd_line` relies on: POSIX shells and fish.
const QUOTING_SHELLS: &[&str] = &["sh", "bash", "zsh", "fish", "dash", "ksh", "mksh"];

/// What `C-~`'s `cd` looks at in the floating terminal.
struct CdFacts<'a> {
    /// Its shell has not started yet, so nothing below is known.
    starting: bool,
    /// Its program reads a password.
    password: bool,
    /// A job runs in its foreground.
    busy: bool,
    /// OSC 133's marks say the line may hold typed text, or that a command runs.
    typed: bool,
    running: bool,
    /// The shell that reads the line, if oso knows it.
    shell: Option<&'a Path>,
    /// Where it started, for its first `cd` only, whenever that comes.
    started_in: Option<&'a Path>,
}

/// The line `C-~` types into the floating terminal to go to `target`, or none where it started
/// there and this is its first, or why it types nothing (ADR 0202). The path goes in single
/// quotes, each `'` in it as `'\''`, which POSIX shells and fish read alike; nothing in it is
/// expanded. A name with a backslash is refused, which fish reads differently, and so is any
/// other shell, which may read quotes otherwise.
fn cd_line(target: &Path, facts: &CdFacts<'_>) -> Result<Option<String>, &'static str> {
    if facts.started_in == Some(target) {
        return Ok(None);
    }
    if facts.starting {
        return Err("The floating terminal's shell is starting");
    }
    if facts.password {
        return Err(PASSWORD);
    }
    if facts.busy {
        return Err(JOB);
    }
    if facts.running {
        return Err("A command runs in the floating terminal");
    }
    if facts.typed {
        return Err("The floating terminal's prompt may hold typed text");
    }
    let quotes = (facts.shell.and_then(Path::file_name))
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|name| QUOTING_SHELLS.contains(&name));
    if !quotes {
        return Err("The floating terminal's shell may read the quotes otherwise");
    }
    let Some(path) = target.to_str() else {
        return Err("The directory's name is not UTF-8");
    };
    if path.chars().any(char::is_control) {
        return Err("The directory's name holds a control character");
    }
    // fish reads `\\` and `\'` inside single quotes, and POSIX shells do not: no quoting reads
    // the same in both.
    if path.contains('\\') {
        return Err("The directory's name holds a backslash");
    }
    if !target.is_absolute() {
        return Err("The directory is not absolute");
    }
    Ok(Some(format!("cd '{}'", path.replace('\'', "'\\''"))))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use oso_term::Busy;

    use super::{CdFacts, FloatAt, cd_line, not_sent};

    /// What makes `/work` absolute: nothing on Unix, and a drive on Windows, which takes `/` as a
    /// separator too but no path without a drive as absolute.
    #[cfg(windows)]
    const ROOT: &str = "C:";
    #[cfg(not(windows))]
    const ROOT: &str = "";

    /// `path`, which starts with `/`, as an absolute path here.
    fn at(path: &str) -> PathBuf {
        PathBuf::from(format!("{ROOT}{path}"))
    }

    fn idle() -> CdFacts<'static> {
        CdFacts {
            starting: false,
            password: false,
            busy: false,
            typed: false,
            running: false,
            shell: Some(Path::new("/bin/bash")),
            started_in: None,
        }
    }

    #[test]
    fn the_cd_quotes_the_whole_path_and_writes_a_quote_in_it_apart() {
        let typed = |path: &str| cd_line(&at(path), &idle()).unwrap().unwrap();
        assert_eq!(typed("/work/oso"), format!("cd '{ROOT}/work/oso'"));
        assert_eq!(
            typed("/work/my dir; rm -rf $HOME `x` ~"),
            format!("cd '{ROOT}/work/my dir; rm -rf $HOME `x` ~'")
        );
        assert_eq!(typed("/work/it's"), format!("cd '{ROOT}/work/it'\\''s'"));
        assert_eq!(typed("/work/日本語"), format!("cd '{ROOT}/work/日本語'"));
    }

    #[test]
    fn the_cd_is_refused_for_a_busy_terminal_typed_text_or_an_odd_name() {
        let why = |path: &str, facts: &CdFacts<'_>| cd_line(Path::new(path), facts).unwrap_err();
        let password = CdFacts {
            password: true,
            ..idle()
        };
        assert!(why("/w", &password).contains("password"));
        let busy = CdFacts {
            busy: true,
            ..idle()
        };
        assert!(why("/w", &busy).contains("job"));
        let typed = CdFacts {
            typed: true,
            ..idle()
        };
        assert!(why("/w", &typed).contains("typed text"));
        let running = CdFacts {
            running: true,
            ..idle()
        };
        assert!(why("/w", &running).contains("command"));
        let starting = CdFacts {
            starting: true,
            ..idle()
        };
        assert!(why("/w", &starting).contains("starting"));
        // A shell oso does not know to read the quotes as POSIX shells do, or none known.
        for shell in [Some("/usr/local/bin/pwsh"), Some("/usr/bin/nu"), None] {
            let other = CdFacts {
                shell: shell.map(Path::new),
                ..idle()
            };
            assert!(why("/w", &other).contains("quotes"), "{shell:?}");
        }
        for shell in [
            "/bin/sh",
            "/opt/homebrew/bin/bash",
            "/bin/zsh",
            "/usr/bin/fish",
        ] {
            let known = CdFacts {
                shell: Some(Path::new(shell)),
                ..idle()
            };
            assert!(cd_line(&at("/w"), &known).unwrap().is_some(), "{shell}");
        }
        for (path, said) in [
            ("/w/a\nb", "control"),
            ("/w/a\u{1b}[31m", "control"),
            ("/w/a\u{7f}", "control"),
            ("/w/a\u{9b}", "control"),
            ("relative", "absolute"),
        ] {
            assert!(why(path, &idle()).contains(said), "{path:?}");
        }
        assert!(why("/w/a\\b", &idle()).contains("backslash"));
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_utf_8_is_refused() {
        use std::os::unix::ffi::OsStrExt;
        let path = Path::new(std::ffi::OsStr::from_bytes(b"/w/\xff"));
        assert!(cd_line(path, &idle()).unwrap_err().contains("UTF-8"));
    }

    #[test]
    fn no_cd_on_the_first_where_it_started_there_however_busy_or_starting() {
        let (target, there, tmp) = (at("/work/oso"), at("/work/oso/"), at("/tmp"));
        let started = CdFacts {
            starting: true,
            started_in: Some(&there),
            ..idle()
        };
        assert_eq!(cd_line(&target, &started), Ok(None));
        let elsewhere = CdFacts {
            started_in: Some(&tmp),
            ..idle()
        };
        assert!(cd_line(&target, &elsewhere).unwrap().is_some());
    }

    #[test]
    fn a_cd_the_thread_did_not_type_is_said_as_the_check_here_says_it() {
        // The thread looks again at the write (ADR 0202): its refusal reads as this one's.
        for (busy, facts) in [
            (
                Busy::Password,
                CdFacts {
                    password: true,
                    ..idle()
                },
            ),
            (
                Busy::Job,
                CdFacts {
                    busy: true,
                    ..idle()
                },
            ),
        ] {
            let here = cd_line(&at("/w"), &facts).unwrap_err();
            assert_eq!(not_sent(busy), format!("{here}: no cd"));
        }
    }

    #[test]
    fn c_m_p_goes_top_center_bottom_and_round() {
        let mut at = FloatAt::default();
        assert_eq!(at, FloatAt::Centre);
        let mut seen = Vec::new();
        for _ in 0..4 {
            at = at.next();
            seen.push(at.name());
        }
        assert_eq!(seen, ["bottom", "top", "center", "bottom"]);
        for at in [FloatAt::Top, FloatAt::Centre, FloatAt::Bottom] {
            assert_eq!(FloatAt::from_name(at.name()), Some(at));
        }
        assert_eq!(FloatAt::from_name("middle"), None);
    }
}
