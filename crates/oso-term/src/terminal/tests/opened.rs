//! A terminal that another program opens by its name, which a script plays here as a debugger's launcher does (ADR 0371).
//!
//! Must not depend on: a debugger.

use std::path::{Path, PathBuf};

use super::super::Screen;
use super::*;
use crate::event::End;

/// Runs what follows its name in a session of its own, with that terminal as its controlling one.
const OPENS: &str = r#"
use POSIX (); use Fcntl;
my ($name, @command) = @ARGV;
# The terminal of this one closes as it ends, which would take the fork along before it has its own session.
$SIG{HUP} = 'IGNORE';
exit 0 if fork;
POSIX::setsid();
$SIG{HUP} = 'DEFAULT';
sysopen(my $terminal, $name, O_RDWR) or die;
ioctl($terminal, $^O eq 'darwin' ? 0x20007461 : 0x540E, 0) or die;
POSIX::dup2(fileno($terminal), $_) for 0..2;
close($terminal) if fileno($terminal) > 2;
exec @command;
"#;

fn opened() -> (Seen, PathBuf) {
    let (tx, woken) = mpsc::channel();
    let wake = Box::new(move || {
        let _ = tx.send(());
    });
    let screen = Screen {
        size: size(40, 6),
        scrollback: 100,
        palette: palette(),
    };
    let (terminal, name) = Terminal::open(screen, wake).expect("a terminal");
    (Seen::of(terminal, woken), name)
}

/// Has another program run `script` in the terminal `name`.
fn runs(name: &Path, script: &str) {
    let args = ["-e", OPENS, name.to_str().unwrap(), "/bin/sh", "-c", script];
    let mut by = Seen::start(Start {
        executable: Executable::absolute("/usr/bin/perl").expect("perl"),
        args: args.map(OsString::from).into(),
        ..sh("")
    });
    by.until(|seen| seen.end().is_some());
    assert!(!by.shows("Died"), "{:?}", by.screen);
}

#[test]
fn another_program_has_it_and_it_ends_with_that_one() {
    let (mut seen, name) = opened();
    runs(
        &name,
        "tty; stty size; read line; echo got $line; read line",
    );
    seen.until(|seen| seen.shows("6 40"));
    assert!(seen.shows(name.to_str().unwrap()), "{:?}", seen.screen);
    seen.terminal.send(b"early\r".to_vec()).unwrap();
    seen.until(|seen| seen.shows("got early"));
    assert_eq!(seen.terminal.pid(), None);
    assert!(seen.end().is_none());
    seen.terminal.send(b"\r".to_vec()).unwrap();
    seen.until(|seen| seen.end().is_some());
    assert!(matches!(seen.end(), Some(End::Closed)), "{:?}", seen.events);
}

#[test]
fn one_that_only_looked_does_not_end_it() {
    let (mut seen, name) = opened();
    std::thread::sleep(Duration::from_millis(100));
    drop(std::fs::File::open(&name).expect("open"));
    std::thread::sleep(Duration::from_millis(300));
    seen.take();
    assert!(seen.end().is_none(), "{:?}", seen.events);
    runs(&name, "echo here; read line");
    seen.until(|seen| seen.shows("here"));
}

#[test]
fn a_hang_up_ends_it_before_anybody_came() {
    let (mut seen, _name) = opened();
    seen.terminal.hang_up();
    seen.until(|seen| seen.end().is_some());
}

#[test]
fn closing_it_ends_who_has_it() {
    let (mut seen, name) = opened();
    runs(&name, "echo number $$.; read line; sleep 600");
    seen.until(|seen| seen.shows("number") && seen.shows("."));
    let row = (seen.screen.iter())
        .find(|row| row.contains("number"))
        .unwrap();
    let number: u32 = row["number ".len()..]
        .trim_end_matches('.')
        .parse()
        .unwrap();
    let began = oso_platform::process::start_time(number).unwrap();
    assert!(began.is_some());
    drop(seen);
    let deadline = Instant::now() + Duration::from_secs(10);
    while oso_platform::process::start_time(number).ok().flatten() == began {
        assert!(Instant::now() < deadline, "{number} is there");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_last_words_of_one_that_ends_at_once_are_seen() {
    for _ in 0..20 {
        let (mut seen, name) = opened();
        runs(&name, "echo its last words");
        seen.until(|seen| seen.end().is_some());
        assert!(seen.shows("its last words"), "{:?}", seen.screen);
    }
}

/// As the words of one that could not make it its own.
#[test]
fn what_is_written_without_having_it_is_seen() {
    let (mut seen, name) = opened();
    let mut by = Seen::start(sh(&format!("echo some words > {}", name.display())));
    by.until(|seen| seen.end().is_some());
    seen.until(|seen| seen.shows("some words"));
    assert!(seen.end().is_none(), "{:?}", seen.events);
    // And somebody can have it after that.
    runs(&name, "echo here; read line");
    seen.until(|seen| seen.shows("here"));
}
