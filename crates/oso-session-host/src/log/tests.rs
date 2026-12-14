//! The log's rules: what an ack, a pin and the floor keep, what the bound drops and marks, when
//! reading waits, and standard error's share.
//!
//! Must not depend on: anything but the log and the wire's line kinds.

use super::Log;
use crate::limits::{KEPT_STDERR, MAX_PINS};
use crate::wire::{End, Kind};

fn out(log: &mut Log, text: &str) -> u64 {
    log.push(Kind::Out, text.as_bytes().to_vec()).seq
}

fn kept(log: &Log) -> Vec<u64> {
    log.replay().map(|line| line.seq).collect()
}

#[test]
fn lines_are_numbered_in_one_count_and_kept_until_acked() {
    let mut log = Log::new();
    assert_eq!(out(&mut log, "a"), 1);
    assert_eq!(log.push(Kind::In, b"b".to_vec()).seq, 2);
    assert_eq!(log.push(Kind::Err, b"c".to_vec()).seq, 3);
    // No floor yet: everything is kept, acked or not.
    log.ack(2);
    assert_eq!(kept(&log), [1, 2, 3]);
    assert!(!log.all_acked());
    log.ack(3);
    assert!(log.all_acked());
}

#[test]
fn an_acked_unpinned_line_below_the_floor_goes() {
    let mut log = Log::new();
    for text in ["init", "a", "b", "turn", "c"] {
        out(&mut log, text);
    }
    assert!(log.pin(1));
    log.set_floor(4);
    // Nothing acked: all kept.
    assert_eq!(kept(&log), [1, 2, 3, 4, 5]);
    log.ack(5);
    // The pin and the turn from its floor stay.
    assert_eq!(kept(&log), [1, 4, 5]);
    log.unpin(1);
    assert_eq!(kept(&log), [4, 5]);
    assert_eq!(log.pins(), Vec::<u64>::new());
    assert_eq!(log.floor(), 4);
}

#[test]
fn an_unacked_line_stays_below_the_floor() {
    let mut log = Log::new();
    out(&mut log, "a");
    out(&mut log, "b");
    log.set_floor(3);
    log.ack(1);
    assert_eq!(kept(&log), [2]);
}

#[test]
fn an_ack_past_the_last_line_counts_as_the_last() {
    let mut log = Log::new();
    out(&mut log, "a");
    log.ack(99);
    assert!(log.all_acked());
    let next = out(&mut log, "b");
    assert_eq!(next, 2);
    assert!(
        !log.all_acked(),
        "a later line is not acked by an earlier ack"
    );
}

#[test]
fn pins_are_bounded_and_never_take_stderr_or_a_line_gone() {
    let mut log = Log::new();
    let err = log.push(Kind::Err, b"warn".to_vec()).seq;
    assert!(!log.pin(err));
    assert!(!log.pin(99));
    let seqs: Vec<u64> = (0..=MAX_PINS).map(|_| out(&mut log, "x")).collect();
    for seq in &seqs[..MAX_PINS] {
        assert!(log.pin(*seq));
    }
    assert!(!log.pin(seqs[MAX_PINS]), "past the limit");
    assert!(log.pin(seqs[0]), "a line pinned already stays so");
}

#[test]
fn the_end_is_pinned_and_kept_past_its_ack() {
    let mut log = Log::new();
    out(&mut log, "a");
    let end = log.push(Kind::End(End::Code(0)), Vec::new()).seq;
    log.set_floor(end + 1);
    log.ack(end);
    assert_eq!(kept(&log), [end]);
    assert!(log.all_acked());
}

#[test]
fn past_the_bound_acked_lines_go_oldest_first_as_one_gap() {
    let mut log = Log::bounded(10);
    for _ in 0..4 {
        out(&mut log, "xxxx");
    }
    // 16 bytes, none acked: all stay, and the log is full.
    assert_eq!(kept(&log), [1, 2, 3, 4]);
    assert!(log.full());
    log.ack(3);
    // 1 and 2 go as one gap; 3 is acked, but the bound is met without it.
    let lines: Vec<_> = log.replay().cloned().collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].seq, 1);
    assert_eq!(lines[0].kind, Kind::Gap { lines: 2, bytes: 8 });
    assert!(lines[0].bytes.is_empty());
    assert_eq!((lines[1].seq, lines[2].seq), (3, 4));
    assert!(!log.full());
}

#[test]
fn a_pinned_line_is_never_dropped_for_the_bound() {
    let mut log = Log::bounded(4);
    out(&mut log, "pinned");
    out(&mut log, "yyyyyy");
    assert!(log.pin(1));
    log.ack(2);
    let kinds: Vec<_> = log.replay().map(|line| (line.seq, line.kind)).collect();
    assert_eq!(
        kinds,
        [(1, Kind::Out), (2, Kind::Gap { lines: 1, bytes: 6 })]
    );
    assert!(log.full(), "the pin alone fills the bound");
}

#[test]
fn stderr_keeps_its_last_share_acked_or_not() {
    let mut log = Log::new();
    let piece = vec![b'e'; KEPT_STDERR / 2];
    let first = log.push(Kind::Err, piece.clone()).seq;
    log.push(Kind::Err, piece.clone());
    log.push(Kind::Err, piece);
    let seqs = kept(&log);
    assert_eq!(seqs.len(), 2);
    assert!(!seqs.contains(&first));
}
