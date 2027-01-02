//! Who may ask oso to open a file (ADR 0394): only a process that has the keyboard of a terminal
//! this oso holds, which is one in the terminal's foreground process group.
//!
//! Must not depend on: the terminals themselves, which the caller asks, or what is asked for.
//!
//! - **The system says both,** who is at the other end and who has the foreground. Nothing the
//!   process says of itself counts, and neither does its environment, which every child inherits.
//! - **The process is looked at before and after the terminals are asked.** Between two looks that
//!   agree it was in that group all the time, and a group's number is not given out again while a
//!   process is in it. So the group the terminal named is that one.
//! - **One that started after the connection did not make it:** its number was another's then.

use std::time::{Duration, SystemTime};

use oso_platform::control::ControlStream;

/// How often a process that changes between two looks is looked at again.
const TRIES: usize = 3;

/// How much later than the connection a process may seem to have started: on Linux the system
/// counts from a boot time in whole seconds.
const SLACK: Duration = if cfg!(target_os = "linux") {
    Duration::from_secs(1)
} else {
    Duration::ZERO
};

/// A process at one look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asker {
    pub pid: u32,
    pub started: SystemTime,
    /// Its process group.
    pub group: u32,
}

impl Asker {
    /// The process at the other end of `stream`, as the system has it now. `None` if it is gone,
    /// or the system does not say.
    pub fn at(stream: &ControlStream) -> Option<Self> {
        Self::of(stream.peer().process?.pid())
    }

    fn of(pid: u32) -> Option<Self> {
        let (started, group) = oso_platform::process::start_and_group(pid).ok()??;
        Some(Self {
            pid,
            started,
            group,
        })
    }
}

/// Why a process may not ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// It is gone, or the system does not say what it is.
    Unknown,
    /// It started after the connection was made.
    Later,
    /// No terminal of this oso has its group in the foreground: it runs in the background, in
    /// another terminal, or in none.
    NotInFront,
    /// It changed at each look.
    Restless,
}

/// The process that `look` finds, and the terminal that has its group in the foreground, as
/// `in_front` finds it when asked just then. The connection was made at `connected`.
///
/// # Errors
///
/// Why it may not ask.
pub fn judge<T>(
    connected: SystemTime,
    look: impl Fn() -> Option<Asker>,
    mut in_front: impl FnMut(u32) -> Option<T>,
) -> Result<(Asker, T), Refusal> {
    for _ in 0..TRIES {
        let before = look().ok_or(Refusal::Unknown)?;
        if before.started > connected + SLACK {
            return Err(Refusal::Later);
        }
        let terminal = in_front(before.group);
        if look() == Some(before) {
            return terminal
                .map(|found| (before, found))
                .ok_or(Refusal::NotInFront);
        }
    }
    Err(Refusal::Restless)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::time::{Duration, SystemTime};

    use super::{Asker, Refusal, SLACK, judge};

    const CONNECTED: SystemTime = SystemTime::UNIX_EPOCH;

    fn asker(pid: u32, group: u32) -> Asker {
        Asker {
            pid,
            started: CONNECTED - Duration::from_millis(5),
            group,
        }
    }

    /// Judges a process that each look finds as `looks` says in turn, the last one from then on,
    /// where terminal 7 has group 70 in front.
    fn judged(looks: &[Option<Asker>]) -> Result<u32, Refusal> {
        let left = RefCell::new(looks.iter().copied().collect::<VecDeque<_>>());
        let look = || {
            let mut left = left.borrow_mut();
            if left.len() > 1 {
                left.pop_front()
            } else {
                left.front().copied()
            }
            .flatten()
        };
        judge(CONNECTED, look, |group| (group == 70).then_some(7)).map(|(_, terminal)| terminal)
    }

    #[test]
    fn one_in_a_terminals_foreground_group_may_ask() {
        assert_eq!(judged(&[Some(asker(1, 70))]), Ok(7));
    }

    #[test]
    fn a_background_job_and_one_of_no_terminal_may_not() {
        assert_eq!(judged(&[Some(asker(1, 71))]), Err(Refusal::NotInFront));
    }

    #[test]
    fn one_that_is_gone_at_either_look_may_not() {
        assert_eq!(judged(&[None]), Err(Refusal::Unknown));
        assert_eq!(judged(&[Some(asker(1, 70)), None]), Err(Refusal::Unknown));
    }

    #[test]
    fn a_number_given_to_a_later_process_is_not_the_one_that_connected() {
        let late = |by| Asker {
            started: CONNECTED + by,
            ..asker(1, 70)
        };
        let over = SLACK + Duration::from_millis(1);
        assert_eq!(judged(&[Some(late(over))]), Err(Refusal::Later));
        assert_eq!(judged(&[Some(late(SLACK))]), Ok(7));
        // Also where it takes the number between the two looks.
        let looks = [Some(asker(1, 70)), Some(late(over))];
        assert_eq!(judged(&looks), Err(Refusal::Later));
    }

    #[test]
    fn a_change_between_the_looks_is_judged_anew_and_never_by_the_group_before() {
        // It left the foreground group after the terminal was asked.
        let left = [Some(asker(1, 70)), Some(asker(1, 71))];
        assert_eq!(judged(&left), Err(Refusal::NotInFront));
        // It came into it: the second round finds it there.
        let came = [Some(asker(1, 71)), Some(asker(1, 70))];
        assert_eq!(judged(&came), Ok(7));
        // The connection went to another process.
        let handed = [Some(asker(1, 70)), Some(asker(2, 71))];
        assert_eq!(judged(&handed), Err(Refusal::NotInFront));
    }

    #[test]
    fn one_that_changes_at_each_look_is_given_up() {
        let asked = Cell::new(0);
        let turn = Cell::new(0);
        let look = || {
            turn.set(turn.get() + 1);
            Some(asker(turn.get(), 70))
        };
        let end = judge(CONNECTED, look, |_| {
            asked.set(asked.get() + 1);
            Some(7)
        });
        assert_eq!(end, Err(Refusal::Restless));
        assert_eq!(asked.get(), super::TRIES);
    }
}

/// Real programs in real terminals, each judged as one that connected now.
#[cfg(all(test, unix))]
mod in_terminals {
    use std::sync::mpsc;
    use std::time::{Duration, Instant, SystemTime};

    use oso_platform::process::pty::Size;
    use oso_platform::process::{Executable, start_and_group};
    use oso_term::{Palette, Rgb, Start, Terminal};

    use super::{Asker, Refusal, judge};

    const WAIT: Duration = Duration::from_secs(20);

    /// A terminal that runs `script`, and the directory in which the script's programs write
    /// their numbers.
    struct Shell {
        terminal: Terminal,
        home: std::path::PathBuf,
    }

    impl Drop for Shell {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.home);
        }
    }

    impl Shell {
        fn runs(name: &str, script: &str) -> Self {
            let home = std::env::temp_dir().join(format!("osoa-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&home);
            std::fs::create_dir(&home).unwrap();
            let black = Rgb { r: 0, g: 0, b: 0 };
            let start = Start {
                executable: Executable::absolute("/bin/sh").unwrap(),
                args: vec!["-c".into(), format!("set -m; {script}").into()],
                cwd: Some(home.clone()),
                project: None,
                inherit: Vec::new(),
                set: Vec::new(),
                size: Size {
                    columns: 40,
                    rows: 6,
                    width: 0,
                    height: 0,
                },
                scrollback: 10,
                palette: Palette {
                    foreground: black,
                    background: black,
                    cursor: None,
                    ansi: [black; 16],
                },
                args_logged: true,
            };
            let terminal = Terminal::start(start, Box::new(|| {})).unwrap();
            Self { terminal, home }
        }

        /// The number that a program wrote into the file `name`, once it has.
        fn number(&self, name: &str) -> u32 {
            let until = Instant::now() + WAIT;
            loop {
                let text = std::fs::read_to_string(self.home.join(name)).unwrap_or_default();
                if let Some(number) = text.strip_suffix('\n') {
                    return number.parse().unwrap();
                }
                assert!(Instant::now() < until, "no {name}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn front(&self) -> Option<u32> {
            let (tell, told) = mpsc::channel();
            self.terminal.ask_foreground(Box::new(move |group| {
                let _ = tell.send(group);
            }));
            told.recv_timeout(WAIT).ok()?
        }
    }

    /// Whether the process `pid` may ask an oso that holds `terminals`: the one it is in front of.
    fn asks(pid: u32, terminals: &[&Shell]) -> Result<usize, Refusal> {
        let look = || Asker::of(pid);
        let front = |group| {
            terminals
                .iter()
                .position(|shell| shell.front() == Some(group))
        };
        judge(SystemTime::now(), look, front).map(|(_, terminal)| terminal)
    }

    #[test]
    fn the_job_in_front_may_ask_and_one_behind_it_may_not() {
        // The job in front starts its editor through a shell of its own, as git does.
        let shell = Shell::runs(
            "jobs",
            "sh -c 'echo $$ > behind; sleep 600' & sh -c 'sh -c \"echo \\$\\$ > front; sleep 600\"; :'",
        );
        let (front, behind) = (shell.number("front"), shell.number("behind"));
        assert_eq!(asks(front, &[&shell]), Ok(0));
        assert_eq!(asks(behind, &[&shell]), Err(Refusal::NotInFront));
        shell.terminal.hang_up();
    }

    #[test]
    fn a_program_in_a_session_of_its_own_may_not_ask() {
        // As an agent's shell: below the terminal's program, and with no terminal.
        let detached = "perl -MPOSIX -e 'exit if fork; POSIX::setsid(); \
                        open(F, \">away\"); print F \"$$\\n\"; close F; sleep 600' ; sleep 600";
        let shell = Shell::runs("away", detached);
        let away = shell.number("away");
        assert_ne!(
            start_and_group(away).unwrap().unwrap().1,
            shell.front().unwrap()
        );
        assert_eq!(asks(away, &[&shell]), Err(Refusal::NotInFront));
        let ends = Shell::runs("ends", &format!("kill {away}; echo 1 > done; sleep 600"));
        ends.number("done");
    }

    #[test]
    fn of_two_osos_only_the_one_that_holds_the_terminal_takes_it() {
        let held = "sh -c 'echo $$ > front; sleep 600'; :";
        let (one, two) = (Shell::runs("one", held), Shell::runs("two", held));
        let asker = two.number("front");
        one.number("front");
        assert_eq!(asks(asker, &[&one]), Err(Refusal::NotInFront));
        assert_eq!(asks(asker, &[&two]), Ok(0));
        assert_eq!(asks(asker, &[&one, &two]), Ok(1));
    }

    #[test]
    fn a_program_that_ended_may_not_ask() {
        let shell = Shell::runs(
            "ended",
            "sh -c 'echo $$ > front; read line'; echo 1 > over; sleep 600",
        );
        let front = shell.number("front");
        assert_eq!(asks(front, &[&shell]), Ok(0));
        shell.terminal.send(b"\r".to_vec()).unwrap();
        shell.number("over");
        assert_eq!(asks(front, &[&shell]), Err(Refusal::Unknown));
    }
}
