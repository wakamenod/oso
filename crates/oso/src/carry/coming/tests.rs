//! Tests of the new instance's side of `oso-restart`, with a fake UI thread.
//!
//! Must not depend on: processes or windows.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use serde_json::{Map, json};

use super::{Coming, Held, Waits, piece};
use crate::carry::exit_record::Record;
use crate::carry::host_looks::{self, HostAsked, Look};
use crate::carry::pair::{LOOK_HOSTS, Message, STAGE_PIECE, TAKE_MASTERS, TAKE_PIPES};
use crate::carry::{Asked, Op};

/// What the fake UI thread was asked, and the generation its imports report.
#[derive(Default)]
struct Ui {
    asked: RefCell<Vec<String>>,
}

impl Ui {
    fn post(&self) -> impl Fn(Asked) -> bool + '_ {
        move |asked| {
            match asked {
                Asked::Op { op, passed, reply } => {
                    let name = match &op {
                        Op::ImportText(_) => "import-text".to_owned(),
                        Op::ImportState(_) => "import-state".to_owned(),
                        Op::ImportTerminals { count } => {
                            format!("terminals {count:?} with {}", passed.brought.len())
                        }
                        Op::ImportPipes { first, count } => {
                            format!("pipes {first}+{count} with {}", passed.brought.len())
                        }
                        other => format!("{other:?}"),
                    };
                    self.asked.borrow_mut().push(name);
                    let _ = reply.send(Ok(json!({ "generation": 4 })));
                }
                Asked::PreviousStays { generation } => {
                    self.asked.borrow_mut().push(format!("left {generation:?}"));
                }
                Asked::BeforeLingers { pid, long } => {
                    let long = if long { " long" } else { "" };
                    self.asked.borrow_mut().push(format!("lingers {pid}{long}"));
                }
                Asked::BeforeGone { record, .. } => {
                    let of = record.map(|record| record.pid);
                    self.asked
                        .borrow_mut()
                        .push(format!("gone, record of {of:?}"));
                }
                other => self.asked.borrow_mut().push(format!("{other:?}")),
            }
            true
        }
    }
}

fn message(say: &str, fields: serde_json::Value) -> Message {
    let serde_json::Value::Object(fields) = fields else {
        unreachable!()
    };
    Message {
        say: say.into(),
        fields,
        fds: Vec::new(),
    }
}

#[test]
fn a_piece_names_its_place_and_text() {
    let fields = json!({ "export": 1, "item": 0, "offset": 3, "text": "ab" });
    let serde_json::Value::Object(fields) = fields else {
        unreachable!()
    };
    let carried = piece(&fields).unwrap();
    assert_eq!((carried.export, carried.item, carried.offset), (1, 0, 3));
    assert_eq!(carried.text, "ab");
    assert!(piece(&Map::new()).is_err());
}

#[test]
fn pieces_go_to_the_ui_and_masters_before_a_state_are_refused() {
    let ui = Ui::default();
    let mut coming = Coming {
        post: ui.post(),
        generation: None,
        terminals: 0,
        natives: false,
        hosts: None,
        masters: Vec::new(),
        pipes: Held::default(),
    };
    let fields = json!({ "export": 1, "item": 0, "offset": 0, "text": "ab" });
    assert!(coming.answer(message(STAGE_PIECE, fields)).is_ok());
    assert!(
        coming
            .answer(message(TAKE_MASTERS, json!({ "count": 0 })))
            .is_err()
    );
    assert!(coming.answer(message("export-state", json!({}))).is_err());
    assert_eq!(*ui.asked.borrow(), ["import-text"]);
}

#[test]
fn held_masters_are_taken_only_once_the_parent_has_gone() {
    let ui = Ui::default();
    let (_reader, writer) = std::io::pipe().unwrap();
    let coming = Coming {
        post: ui.post(),
        generation: Some(4),
        terminals: 1,
        natives: false,
        hosts: None,
        masters: vec![writer.into()],
        pipes: Held::default(),
    };
    let looks = Cell::new(0);
    coming.ended(10, || {
        looks.set(looks.get() + 1);
        if looks.get() < 3 { 10 } else { 1 }
    });
    assert_eq!(looks.get(), 3);
    assert_eq!(
        *ui.asked.borrow(),
        ["lingers 10", "terminals Some(1) with 1"]
    );
}

#[test]
fn masters_are_given_up_if_none_came_or_when_told_to_stay() {
    let ui = Ui::default();
    let coming = Coming {
        post: ui.post(),
        generation: Some(4),
        terminals: 2,
        natives: false,
        hosts: None,
        masters: Vec::new(),
        pipes: Held::default(),
    };
    coming.ended(10, || 1);
    let mut coming = Coming {
        post: ui.post(),
        generation: Some(4),
        terminals: 2,
        natives: false,
        hosts: None,
        masters: Vec::new(),
        pipes: Held::default(),
    };
    coming.left();
    assert_eq!(
        *ui.asked.borrow(),
        ["terminals None with 0", "left Some(4)"]
    );
}

#[test]
fn named_native_sessions_resume_with_no_terminal_once_the_parent_has_gone() {
    let ui = Ui::default();
    let coming = |natives| Coming {
        post: ui.post(),
        generation: Some(4),
        terminals: 0,
        natives,
        hosts: None,
        masters: Vec::new(),
        pipes: Held::default(),
    };
    // None named: nothing waits, nothing is asked.
    coming(false).ended(10, || 10);
    assert!(ui.asked.borrow().is_empty());
    let looks = Cell::new(0);
    coming(true).ended(10, || {
        looks.set(looks.get() + 1);
        if looks.get() < 2 { 10 } else { 1 }
    });
    assert_eq!(
        *ui.asked.borrow(),
        ["lingers 10", "terminals Some(0) with 0"]
    );
}

/// `n` pipes' write ends, to bring with a line, and their read ends, which read their end once
/// every write end is closed.
fn pipes(n: usize) -> (Vec<crate::carry::fds::Fd>, Vec<std::io::PipeReader>) {
    (0..n)
        .map(|_| {
            let (reader, writer) = std::io::pipe().unwrap();
            (writer.into(), reader)
        })
        .unzip()
}

/// Whether every write end of `readers`' pipes is closed.
fn closed(readers: Vec<std::io::PipeReader>) -> bool {
    readers.into_iter().all(|mut reader| {
        let mut byte = [0];
        std::io::Read::read(&mut reader, &mut byte).unwrap() == 0
    })
}

/// A line of pipes for sessions `first` to `first + count`, bringing `fds`.
fn take_pipes(first: usize, count: usize, fds: Vec<crate::carry::fds::Fd>) -> Message {
    let mut line = message(TAKE_PIPES, json!({ "first": first, "count": count }));
    line.fds = fds;
    line
}

/// A new instance that took a state carrying `carried` native sessions running, if `taken`.
fn carrying<P>(post: P, taken: bool, carried: usize) -> Coming<P> {
    Coming {
        post,
        generation: taken.then_some(4),
        terminals: 0,
        natives: carried > 0,
        hosts: None,
        masters: Vec::new(),
        pipes: Held {
            carried,
            ..Held::default()
        },
    }
}

/// Pipes before a state, out of order, past the sessions carried, too few or too many for
/// their sessions, or for no session, are refused, and close (ADR 0281).
#[test]
fn pipes_that_do_not_match_the_sessions_carried_are_refused_and_closed() {
    let ui = Ui::default();
    for (taken, first, count, fds) in [
        (false, 0, 1, 3),
        (true, 1, 1, 3),
        (true, 0, 3, 9),
        (true, 0, 1, 2),
        (true, 0, 1, 4),
        (true, 0, 0, 0),
        (true, 0, 22, 66),
    ] {
        let mut coming = carrying(ui.post(), taken, 2);
        let (fds, readers) = pipes(fds);
        let answer = coming.answer(take_pipes(first, count, fds));
        assert!(answer.is_err(), "{first}+{count}");
        assert!(closed(readers), "{first}+{count}: the pipes refused close");
        assert!(coming.pipes.fds.is_empty());
    }
    assert!(ui.asked.borrow().is_empty());
}

/// The pipes are held as they come, at most 21 sessions' a line, and go to the UI thread only
/// once the instance going has gone, before the word that it has.
#[test]
fn held_pipes_go_to_the_ui_only_once_the_parent_has_gone() {
    let ui = Ui::default();
    let mut coming = carrying(ui.post(), true, 22);
    let (fds, _readers) = pipes(63);
    let held = coming.answer(take_pipes(0, 21, fds)).unwrap();
    assert_eq!(held["holding"], 21);
    let (fds, _more) = pipes(3);
    assert_eq!(
        coming.answer(take_pipes(21, 1, fds)).unwrap()["holding"],
        22
    );
    assert!(
        ui.asked.borrow().is_empty(),
        "nothing is read before the parent goes"
    );
    let looks = Cell::new(0);
    coming.ended(10, || {
        looks.set(looks.get() + 1);
        if looks.get() < 2 { 10 } else { 1 }
    });
    assert_eq!(
        *ui.asked.borrow(),
        [
            "lingers 10",
            "pipes 0+21 with 63",
            "pipes 21+1 with 3",
            "terminals Some(0) with 0"
        ]
    );
}

/// Pipes held are closed, never given, when the instance going stays, when it does not go, or
/// when not every session's came.
#[test]
fn held_pipes_close_when_it_stays_does_not_go_or_not_all_came() {
    let ui = Ui::default();
    let mut coming = carrying(ui.post(), true, 1);
    let (fds, readers) = pipes(3);
    coming.answer(take_pipes(0, 1, fds)).unwrap();
    coming.left();
    assert!(closed(readers));
    let mut coming = carrying(ui.post(), true, 2);
    let (fds, readers) = pipes(3);
    coming.answer(take_pipes(0, 1, fds)).unwrap();
    coming.ended(10, || 1);
    assert!(closed(readers));
    assert_eq!(
        *ui.asked.borrow(),
        ["left Some(4)", "terminals Some(0) with 0"]
    );
}

/// Waits short enough for a test: the notice after 20 ms.
const QUICK: Waits = Waits {
    look: Duration::from_millis(1),
    later: Duration::from_millis(2),
    notice: Duration::from_millis(20),
};

/// An instance going that lingers past the notice keeps everything carried: there is no time
/// limit, and once it has gone the UI thread hears how long it took, with its exit's record,
/// before the masters (ADR 0296).
#[test]
fn a_parent_that_lingers_past_the_notice_still_hands_everything_over() {
    let ui = Ui::default();
    let (reader, writer) = std::io::pipe().unwrap();
    let coming = Coming {
        post: ui.post(),
        generation: Some(4),
        terminals: 1,
        natives: true,
        hosts: None,
        masters: vec![writer.into()],
        pipes: Held::default(),
    };
    let started = Instant::now();
    let parent_now = || {
        if started.elapsed() < Duration::from_millis(60) {
            10
        } else {
            1
        }
    };
    let read = Cell::new(None);
    coming.ended_with(10, parent_now, QUICK, |pid| {
        read.set(Some(pid));
        Some(Record {
            pid,
            steps: Vec::new(),
        })
    });
    assert_eq!(read.get(), Some(10), "the record of the instance going");
    assert_eq!(
        *ui.asked.borrow(),
        [
            "lingers 10",
            "lingers 10 long",
            "gone, record of Some(10)",
            "terminals Some(1) with 1"
        ]
    );
    drop(reader);
}

/// A wait the person was not told of reads no record and says nothing of it.
#[test]
fn a_short_wait_reads_no_record() {
    let ui = Ui::default();
    let (_reader, writer) = std::io::pipe().unwrap();
    let coming = Coming {
        post: ui.post(),
        generation: Some(4),
        terminals: 1,
        natives: false,
        hosts: None,
        masters: vec![writer.into()],
        pipes: Held::default(),
    };
    let looks = Cell::new(0);
    let parent_now = || {
        looks.set(looks.get() + 1);
        if looks.get() < 3 { 10 } else { 1 }
    };
    coming.ended_with(10, parent_now, QUICK, |_| unreachable!("no record is read"));
    assert_eq!(
        *ui.asked.borrow(),
        ["lingers 10", "terminals Some(1) with 1"]
    );
}

/// Once the UI thread has gone, the wait ends and what was held closes.
#[test]
fn the_wait_ends_with_the_ui_thread() {
    let posts = Cell::new(0);
    let post = |_: Asked| {
        posts.set(posts.get() + 1);
        false
    };
    let (reader, writer) = std::io::pipe().unwrap();
    let coming = Coming {
        post,
        generation: Some(4),
        terminals: 1,
        natives: false,
        hosts: None,
        masters: vec![writer.into()],
        pipes: Held::default(),
    };
    coming.ended_with(10, || 10, QUICK, |_| None);
    assert_eq!(
        posts.get(),
        2,
        "the word that it lingers, then the given-up masters"
    );
    assert!(closed(vec![reader]));
}

/// Asked to look at hosts, it answers what its looker found, its UI thread asked nothing; not
/// once it took a state, not without a looker, and not if the ask does not read.
#[test]
fn it_looks_at_the_hosts_named_before_any_state_comes() {
    let ui = Ui::default();
    let mut coming = Coming {
        post: ui.post(),
        generation: None,
        terminals: 0,
        natives: false,
        hosts: Some(Box::new(|hosts: Vec<HostAsked>| {
            (hosts.iter())
                .map(|host| match host.session.as_str() {
                    "a" => (host.pid, Look::Attaches),
                    _ => (host.pid, Look::Cannot),
                })
                .collect()
        })),
        masters: Vec::new(),
        pipes: Held::default(),
    };
    let hosts = [(1, "a"), (2, "b")].map(|(pid, session)| HostAsked {
        pid,
        session: session.into(),
    });
    let ask = || message(LOOK_HOSTS, host_looks::ask(&hosts));
    let answer = coming.answer(ask()).unwrap();
    assert_eq!(
        host_looks::answered(&answer, &hosts).unwrap(),
        [(1, Look::Attaches), (2, Look::Cannot)]
    );
    assert!(coming.answer(message(LOOK_HOSTS, json!({}))).is_err());
    coming.generation = Some(1);
    assert!(coming.answer(ask()).is_err());
    coming.generation = None;
    coming.hosts = None;
    assert!(coming.answer(ask()).is_err());
    assert!(ui.asked.borrow().is_empty());
}
