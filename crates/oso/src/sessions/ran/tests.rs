//! Whose word is taken, and what is said once some of it may be lost (ADR 0352, section 5).
//!
//! Must not depend on: `app`, sockets or processes; the callers and the clock are made up.

use std::time::{Duration, Instant, SystemTime};

use oso_platform::control::{Peer, PeerProcess};

use super::{
    LINES_WINDOW, MAX_LINES, MAX_SERVED, MAX_SERVED_OF_ONE, MAX_STRANGERS, Place, STRANGERS_WINDOW,
    Worker, Workers, line,
};
use crate::sessions::driver::event::command::{Command, End};
use crate::sessions::hosted::TuiProcess;
use crate::sessions::identity::SessionId;
use crate::sessions::report::record::{Record, Told, What};
use crate::sessions::worker::SessionKey;

fn start() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

fn id(key: SessionKey) -> SessionId {
    SessionId::from_random([u8::try_from(key).unwrap(); 16])
}

/// Session `key`, whose `claude` is the process `100 + key`.
fn worker(key: SessionKey) -> Worker {
    Worker {
        key,
        id: id(key),
        process: TuiProcess {
            pid: 100 + u32::try_from(key).unwrap(),
            started: Some(start()),
        },
        home: "/work".to_owned(),
        whole: true,
        archived: false,
    }
}

fn workers(keys: impl IntoIterator<Item = SessionKey>) -> Workers {
    let workers = Workers::default();
    let running: Vec<Worker> = keys.into_iter().map(worker).collect();
    workers.run(&running, |_| true);
    workers
}

fn hook(parent: u32) -> Peer {
    Peer {
        process: Some(PeerProcess::new(900, Some("oso"))),
        parent: Some(PeerProcess::new(parent, Some("claude"))),
        runs_this_program: true,
    }
}

fn place(workers: &Workers, key: u32, now: Instant) -> Option<Place> {
    workers.judge(&hook(100 + key), Some(start()), now)
}

fn told(call: &str) -> String {
    line::write(&Told {
        at: 1,
        what: What::Command {
            call: call.to_owned(),
            command: Command::new("just test", None),
            by_subagent: false,
            end: Some(End::NoError),
        },
    })
}

fn gap(workers: &Workers, key: SessionKey) -> bool {
    workers
        .with(key, |record| record.ran(None, &[]).gap)
        .unwrap()
}

fn count(workers: &Workers, key: SessionKey) -> usize {
    workers
        .with(key, |record| record.ran(None, &[]).commands.len())
        .unwrap()
}

#[test]
fn only_a_hook_of_a_worker_that_runs_is_heard_and_for_that_worker_alone() {
    let workers = workers([1, 2]);
    let now = Instant::now();
    place(&workers, 1, now).unwrap().take(Some(&told("c")));
    assert_eq!((count(&workers, 1), count(&workers, 2)), (1, 0));
    let orphan = Peer {
        parent: None,
        ..hook(101)
    };
    let later = start() + Duration::from_secs(60);
    for (peer, parent_started, why) in [
        (&orphan, None, "no parent"),
        (&hook(1), Some(start()), "its claude is gone"),
        (&hook(101), Some(later), "its claude's id, used again"),
        (&hook(101), None, "no start known"),
    ] {
        assert!(workers.judge(peer, parent_started, now).is_none(), "{why}");
    }
    assert!(!gap(&workers, 1) && !gap(&workers, 2));
}

#[test]
fn another_program_under_a_workers_claude_is_refused_and_leaves_that_worker_a_gap() {
    let workers = workers([1, 2]);
    let now = Instant::now();
    let other = Peer {
        runs_this_program: false,
        ..hook(101)
    };
    // More than the strangers that would give every worker a gap.
    for _ in 0..=MAX_STRANGERS {
        assert!(workers.judge(&other, Some(start()), now).is_none());
    }
    assert!(gap(&workers, 1) && !gap(&workers, 2));
    assert!(place(&workers, 1, now).is_some(), "it took no place");
}

#[test]
fn a_worker_with_no_start_known_is_never_heard() {
    let mut unknown = worker(1);
    unknown.process.started = None;
    let workers = Workers::default();
    workers.run(&[unknown], |_| true);
    assert!(place(&workers, 1, Instant::now()).is_none());
}

#[test]
fn a_flood_costs_the_worker_that_makes_it_and_no_other() {
    let workers = workers([1, 2]);
    let now = Instant::now();
    let held: Vec<Place> = (0..MAX_SERVED_OF_ONE)
        .map(|_| place(&workers, 1, now).unwrap())
        .collect();
    assert!(place(&workers, 1, now).is_none());
    assert!(gap(&workers, 1));
    place(&workers, 2, now).unwrap().take(Some(&told("c")));
    assert!(!gap(&workers, 2));
    for place in held {
        place.take(Some(&told("c")));
    }
    assert!(place(&workers, 1, now).is_some(), "its places came back");
}

#[test]
fn a_worker_tells_only_so_much_in_a_time() {
    let workers = workers([1]);
    let now = Instant::now();
    let line = told("c");
    for _ in 0..MAX_LINES {
        place(&workers, 1, now).unwrap().take(Some(&line));
    }
    assert!(!gap(&workers, 1));
    assert!(place(&workers, 1, now).is_none());
    assert!(gap(&workers, 1));
    assert!(place(&workers, 1, now + LINES_WINDOW).is_some());
}

#[test]
fn all_places_taken_is_a_gap_of_the_one_turned_away() {
    let full = MAX_SERVED / MAX_SERVED_OF_ONE;
    let last = u32::try_from(full).unwrap() + 1;
    let workers = workers(1..=u64::from(last));
    let now = Instant::now();
    let held: Vec<Place> = (1..last)
        .flat_map(|key| std::iter::repeat_n(key, MAX_SERVED_OF_ONE))
        .map(|key| place(&workers, key, now).unwrap())
        .collect();
    assert!(place(&workers, last, now).is_none());
    assert!(gap(&workers, u64::from(last)) && !gap(&workers, 1));
    drop(held);
}

#[test]
fn many_strangers_give_every_worker_a_gap() {
    let workers = workers([1, 2]);
    let now = Instant::now();
    let strange = |now| assert!(workers.judge(&hook(1), Some(start()), now).is_none());
    for _ in 0..MAX_STRANGERS {
        strange(now);
    }
    strange(now + STRANGERS_WINDOW);
    assert!(!gap(&workers, 1));
    for _ in 0..MAX_STRANGERS {
        strange(now + STRANGERS_WINDOW);
    }
    assert!(gap(&workers, 1) && gap(&workers, 2));
}

#[test]
fn a_line_that_did_not_come_or_cannot_be_read_is_a_gap() {
    for line in [None, Some("no line")] {
        let workers = workers([1]);
        place(&workers, 1, Instant::now()).unwrap().take(line);
        assert!(gap(&workers, 1), "{line:?}");
    }
    let workers = workers([1]);
    // As when no thread could be started for it.
    drop(place(&workers, 1, Instant::now()));
    assert!(gap(&workers, 1));
}

#[test]
fn a_worker_that_runs_again_goes_on_with_a_gap() {
    let workers = workers([1]);
    let now = Instant::now();
    place(&workers, 1, now).unwrap().take(Some(&told("c")));
    workers.run(&[], |_| true);
    assert!(place(&workers, 1, now).is_none(), "it does not run");
    assert_eq!((count(&workers, 1), gap(&workers, 1)), (1, false));
    let mut again = worker(1);
    again.process.pid = 150;
    workers.run(&[again], |_| true);
    assert_eq!((count(&workers, 1), gap(&workers, 1)), (1, true));
    assert!(workers.judge(&hook(150), Some(start()), now).is_some());
    workers.run(&[], |_| false);
    assert!(workers.with(1, |_| ()).is_none(), "its session is gone");
}

/// What a file kept goes before what was heard, whichever of the two is there first.
#[test]
fn what_was_kept_goes_before_what_is_heard() {
    let kept = || {
        let before = workers([1]);
        place(&before, 1, Instant::now())
            .unwrap()
            .take(Some(&told("before")));
        Record::again(&before.to_keep(1).unwrap(), "/work".to_owned()).unwrap()
    };
    let count = |workers: &Workers| workers.with(1, |record| record.ran(None, &[]).commands.len());
    let heard = workers([1]);
    let whose = place(&heard, 1, Instant::now())
        .unwrap()
        .take(Some(&told("c")));
    assert_eq!(whose, Some((1, id(1))));
    heard.earlier(1, &id(1), kept());
    assert_eq!(count(&heard), Some(2));

    let stopped = Workers::default();
    stopped.earlier(1, &id(1), kept());
    assert_eq!(count(&stopped), Some(1));
    assert!(
        place(&stopped, 101, Instant::now()).is_none(),
        "it does not run"
    );
    stopped.run(&[worker(1)], |_| true);
    place(&stopped, 1, Instant::now())
        .unwrap()
        .take(Some(&told("c")));
    assert_eq!(count(&stopped), Some(2));
    assert_eq!(
        stopped.with(1, |record| record.ran(None, &[]).gap),
        Some(true)
    );
}

#[test]
fn nothing_of_an_archived_worker_is_written() {
    let workers = workers([1, 2]);
    assert!(workers.to_keep(1).is_some());
    workers.archived(&id(1), true);
    assert!(workers.to_keep(1).is_none());
    assert!(workers.to_keep(2).is_some());
    assert!(workers.to_keep(3).is_none(), "it is gone");
    workers.archived(&id(1), false);
    assert!(workers.to_keep(1).is_some());
}
