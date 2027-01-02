//! The edit socket (ADR 0394) with this process at both ends. Real programs in a real terminal are
//! judged in `asker`'s tests, and asked for by the end-to-end flow.
//!
//! Must not depend on: `app`; the host here stands in for it.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::{Duration, Instant, SystemTime};

use oso_platform::control::{ControlDir, Socket};

use super::wire::{Answer, File, Request};
use super::{
    Asked, End, Host, LINE_WITHIN, MAX_SERVED, Opened, Waited, Waiting, ask_in, ask_one, listen_in,
    read_line, waited,
};
use crate::channel::Channel;

const WAIT: Duration = Duration::from_secs(10);

/// A directory of a test's own, removed at its end.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir() -> (Scratch, ControlDir) {
    // Each test runs on a thread of its own. Short, as a socket's path has a limit.
    let thread = format!("{:?}", std::thread::current().id());
    let n: String = thread.chars().filter(char::is_ascii_digit).collect();
    let path = std::env::temp_dir().join(format!("osoe-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    let dir = ControlDir::at(&path).unwrap();
    (Scratch(path), dir)
}

/// What one host saw.
#[derive(Default)]
struct Log {
    opened: Vec<(Request, bool)>,
    asked_front: usize,
    went: usize,
    /// The waits begun: where each one's end is told, and whether its program is there.
    waits: Vec<(mpsc::Sender<End>, Weak<()>)>,
}

/// A host whose terminal 7 has the process group `front` in the foreground, until it was asked
/// `front_for` times, and that lets the first `not_yet` openings wait.
struct Stand {
    front: Option<u32>,
    front_for: usize,
    not_yet: usize,
    log: Arc<Mutex<Log>>,
}

impl Host<u32> for Stand {
    fn in_front(&self, group: u32) -> Option<u32> {
        let mut log = self.log.lock().unwrap();
        log.asked_front += 1;
        (self.front == Some(group) && log.asked_front <= self.front_for).then_some(7)
    }

    fn went(&self) {
        self.log.lock().unwrap().went += 1;
    }

    fn open(&self, terminal: &u32, asked: &Request, _: SystemTime, anyway: bool) -> Opened {
        assert_eq!(*terminal, 7);
        let mut log = self.log.lock().unwrap();
        log.opened.push((asked.clone(), anyway));
        if log.opened.len() <= self.not_yet {
            Opened::NotYet
        } else if asked.waits {
            let (ends, ended) = mpsc::channel();
            let program = Arc::new(());
            log.waits.push((ends, Arc::downgrade(&program)));
            Opened::Waits(Waiting { ended, program })
        } else {
            Opened::Yes
        }
    }
}

fn listens(dir: &ControlDir, front: Option<u32>) -> (Channel, Arc<Mutex<Log>>) {
    listens_as(dir, front, usize::MAX, 0)
}

fn listens_as(
    dir: &ControlDir,
    front: Option<u32>,
    front_for: usize,
    not_yet: usize,
) -> (Channel, Arc<Mutex<Log>>) {
    let log = Arc::new(Mutex::new(Log::default()));
    let host = Stand {
        front,
        front_for,
        not_yet,
        log: Arc::clone(&log),
    };
    (listen_in(dir.clone(), host).unwrap(), log)
}

/// This process's own group.
fn own_group() -> u32 {
    let own = oso_platform::process::start_and_group(std::process::id());
    own.unwrap().unwrap().1
}

fn files() -> Request {
    let path = "/work/a.rs".into();
    Request {
        files: vec![File { path, place: None }],
        at_terminal: true,
        waits: false,
    }
}

/// How asking ends for this process, which runs the program that listens.
fn asks(dir: &ControlDir) -> Asked {
    ask_in(
        dir,
        &files(),
        |stream| stream.peer().runs_this_program,
        &mut None,
    )
}

#[test]
fn an_oso_of_another_build_is_asked_nothing() {
    let (_temp, dir) = dir();
    let (_channel, log) = listens(&dir, Some(own_group()));
    assert_eq!(ask_in(&dir, &files(), |_| false, &mut None), Asked::NoOso);
    assert!(log.lock().unwrap().opened.is_empty());
}

#[test]
fn a_program_in_front_has_its_files_opened() {
    let (_temp, dir) = dir();
    let (_channel, log) = listens(&dir, Some(own_group()));
    assert_eq!(asks(&dir), Asked::Opened);
    let log = log.lock().unwrap();
    assert_eq!(log.opened, [(files(), false)]);
    assert_eq!(
        log.asked_front, 2,
        "before the request is read, and before it opens"
    );
}

#[test]
fn one_that_is_not_in_front_is_told_so_before_its_request_is_read() {
    let (_temp, dir) = dir();
    let (_channel, log) = listens(&dir, Some(own_group() + 1));
    let (_, mut stream) = dir.connect(Socket::Edit, None).unwrap();
    // It sent nothing, and waits for no limit.
    let started = Instant::now();
    let word = read_line(&mut stream, 64, WAIT).unwrap();
    assert_eq!(Answer::of(&word), Some(Answer::NotYours));
    assert!(started.elapsed() < LINE_WITHIN, "{:?}", started.elapsed());
    assert_eq!(asks(&dir), Asked::NoOso);
    assert!(log.lock().unwrap().opened.is_empty());
}

#[test]
fn one_that_left_the_front_meanwhile_opens_nothing() {
    let (_temp, dir) = dir();
    let (_channel, log) = listens_as(&dir, Some(own_group()), 1, 0);
    assert_eq!(asks(&dir), Asked::NoOso);
    assert!(log.lock().unwrap().opened.is_empty());
}

#[test]
fn files_wait_for_a_person_who_types_and_open_then() {
    let (_temp, dir) = dir();
    let (_channel, log) = listens_as(&dir, Some(own_group()), usize::MAX, 3);
    assert_eq!(asks(&dir), Asked::Opened);
    let log = log.lock().unwrap();
    assert_eq!(log.opened.len(), 4);
    assert_eq!(log.asked_front, 5, "judged anew each time");
}

#[test]
fn what_is_no_request_opens_nothing() {
    let (_temp, dir) = dir();
    let (_channel, log) = listens(&dir, Some(own_group()));
    for bad in ["", "{}", r#"{"open":[{"path":"a","place":null}]}"#] {
        let (_, mut stream) = dir.connect(Socket::Edit, None).unwrap();
        assert_eq!(ask_one(&mut stream, bad), Some(Answer::NoRequest), "{bad}");
    }
    // One that never ends its line is let go in time.
    let (_, mut slow) = dir.connect(Socket::Edit, None).unwrap();
    slow.write_all(b"half").unwrap();
    let word = read_line(&mut slow, 64, WAIT).unwrap();
    assert_eq!(Answer::of(&word), Some(Answer::NoRequest));
    assert!(log.lock().unwrap().opened.is_empty());
}

#[test]
fn connections_that_say_nothing_hold_only_their_places() {
    let (_temp, dir) = dir();
    let (_channel, _log) = listens(&dir, Some(own_group()));
    let silent: Vec<_> = (0..MAX_SERVED)
        .map(|_| dir.connect(Socket::Edit, None).unwrap())
        .collect();
    let (_, mut late) = dir.connect(Socket::Edit, None).unwrap();
    assert_eq!(ask_one(&mut late, &files().line()), Some(Answer::Busy));
    drop(silent);
    // Their places are free once they are gone.
    let until = Instant::now() + WAIT;
    while asks(&dir) != Asked::Opened {
        assert!(Instant::now() < until, "no place came free");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn with_no_oso_that_listens_there_is_nobody_to_ask() {
    let (_temp, dir) = dir();
    assert_eq!(asks(&dir), Asked::NoOso);
    let (channel, _log) = listens(&dir, Some(own_group()));
    drop(channel);
    assert_eq!(asks(&dir), Asked::NoOso);
}

/// Until `held` of what the host saw.
fn until(log: &Mutex<Log>, held: impl Fn(&Log) -> bool) {
    let since = Instant::now();
    while !held(&log.lock().unwrap()) {
        assert!(since.elapsed() < WAIT, "it did not come to it");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// How a command's wait ends after `end` was done to it on oso's side, and not before.
fn ends_by(end: impl FnOnce(mpsc::Sender<End>)) -> Waited {
    let (_scratch, dir) = dir();
    let (_channel, log) = listens(&dir, Some(own_group()));
    let asked = Request {
        waits: true,
        ..files()
    };
    let (tell, told) = mpsc::channel();
    let command = std::thread::spawn(move || {
        let mut taken = None;
        let opened = ask_in(&dir, &asked, |_| true, &mut taken);
        assert_eq!(opened, Asked::Opened);
        let _ = tell.send(waited(taken.expect("the wait's stream")));
    });
    until(&log, |log| log.waits.len() == 1);
    // Longer than oso takes to look whether the program is there still.
    let early = told.recv_timeout(super::GONE_LOOK * 3);
    assert!(early.is_err(), "ended before the person did: {early:?}");
    let (ends, program) = log.lock().unwrap().waits.remove(0);
    assert!(program.upgrade().is_some(), "the program is there");
    end(ends);
    let ended = told.recv_timeout(WAIT).expect("the wait's end");
    command.join().unwrap();
    ended
}

#[test]
fn a_program_waits_until_it_is_told_how_the_person_ended_it() {
    for (end, hears) in [(End::Done, Waited::Done), (End::GaveUp, Waited::GaveUp)] {
        assert_eq!(ends_by(|ends| ends.send(end).unwrap()), hears);
    }
}

#[test]
fn an_oso_that_goes_ends_the_wait_and_not_as_done() {
    assert_eq!(ends_by(drop), Waited::OsoWent);
}

#[test]
fn a_program_that_goes_first_is_told_to_the_host() {
    let (_scratch, dir) = dir();
    let (_channel, log) = listens(&dir, Some(own_group()));
    let asked = Request {
        waits: true,
        ..files()
    };
    let mut taken = None;
    assert_eq!(ask_in(&dir, &asked, |_| true, &mut taken), Asked::Opened);
    assert_eq!(log.lock().unwrap().went, 0);
    drop(taken);
    until(&log, |log| log.went == 1);
    assert!(log.lock().unwrap().waits[0].1.upgrade().is_none());
}
