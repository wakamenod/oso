//! A record that hooks feed, in whatever order they come (ADR 0352, section 5).
//!
//! Must not depend on: `app`, sockets or the clock.

use super::super::super::reply::{From, Mark};
use super::super::super::{Claim, Outcome};
use super::{MAX_COMMANDS, Record, Told, What};
use crate::sessions::driver::event::command::{Command, End};

fn record() -> Record {
    Record::new(From::Hooks, "/work".to_owned(), true)
}

fn hook(record: &mut Record, at: u64, call: &str, end: Option<End>) {
    record.told(Told {
        at,
        what: What::Command {
            call: call.to_owned(),
            command: Command::new(&format!("run {call}"), None),
            by_subagent: false,
            end,
        },
    });
}

fn edit(record: &mut Record, at: u64) {
    record.told(Told {
        at,
        what: What::Edited,
    });
}

/// The calls' numbers and texts, the oldest first.
fn order(record: &Record) -> Vec<(u64, String)> {
    (record.commands.iter())
        .map(|entry| (entry.number, entry.call.clone()))
        .collect()
}

fn check(record: &Record, call: &str) -> (Mark, bool) {
    let claim = Claim {
        command: format!("run {call}"),
        outcome: Outcome::Passed,
        note: None,
    };
    let checked = record.check(&[claim]).remove(0);
    (checked.mark, checked.edited_after)
}

/// Each order in which the hooks of three calls and an edit can come gives one record.
#[test]
fn the_order_in_which_hooks_come_does_not_matter() {
    let tell = |record: &mut Record, which: usize| match which {
        0 => hook(record, 10, "a", None),
        1 => hook(record, 20, "a", Some(End::NoError)),
        2 => hook(record, 30, "b", None),
        3 => edit(record, 35),
        4 => hook(record, 40, "c", None),
        _ => hook(record, 50, "b", Some(End::Status(7))),
    };
    let mut left = vec![(Vec::new(), (0..6).collect::<Vec<usize>>())];
    let mut orders = 0;
    while let Some((done, rest)) = left.pop() {
        if rest.is_empty() {
            orders += 1;
            let mut record = record();
            for which in &done {
                tell(&mut record, *which);
            }
            let expected = [(1, "a".into()), (2, "b".into()), (3, "c".into())];
            assert_eq!(order(&record), expected, "{done:?}");
            assert_eq!(check(&record, "a"), (Mark::Ran(End::NoError), true));
            assert_eq!(check(&record, "b"), (Mark::Ran(End::Status(7)), true));
            assert_eq!(
                check(&record, "c"),
                (Mark::Ran(End::BeganNotKnown), false),
                "{done:?}"
            );
        }
        for (at, which) in rest.iter().enumerate() {
            let mut rest = rest.clone();
            rest.remove(at);
            left.push(([done.clone(), vec![*which]].concat(), rest));
        }
    }
    assert_eq!(orders, 720);
}

#[test]
fn either_hook_of_a_call_is_enough_for_its_text() {
    let mut record = record();
    hook(&mut record, 2, "a", Some(End::NoError));
    hook(&mut record, 3, "b", None);
    assert_eq!(check(&record, "a").0, Mark::Ran(End::NoError));
    assert_eq!(check(&record, "b").0, Mark::Ran(End::BeganNotKnown));
}

#[test]
fn nothing_is_said_of_a_worker_none_of_whose_hooks_came() {
    let mut record = record();
    assert_eq!(check(&record, "a").0, Mark::NotCheckable);
    hook(&mut record, 1, "b", None);
    assert_eq!(check(&record, "a").0, Mark::NotSeen);
    record.told(Told {
        at: 2,
        what: What::Unread,
    });
    assert_eq!(check(&record, "a").0, Mark::NotCheckable);
}

#[test]
fn a_late_one_before_a_full_record_keeps_the_numbers_right() {
    let mut record = record();
    let most = MAX_COMMANDS as u64;
    for n in 1..=most {
        hook(&mut record, n * 10, &n.to_string(), None);
    }
    hook(&mut record, 15, "late", None);
    assert_eq!(record.commands.len(), MAX_COMMANDS);
    let numbers: Vec<u64> = order(&record)
        .into_iter()
        .map(|(number, _)| number)
        .collect();
    assert_eq!(numbers, (2..=most + 1).collect::<Vec<_>>());
    assert_eq!(order(&record)[0].1, "late");
}
