//! What waits for the UI, and what is dropped of it.
//!
//! Must not depend on: threads or processes.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::answer::{OutputKind, Placed};

fn counted() -> (Outbox, Arc<AtomicUsize>) {
    let woken = Arc::new(AtomicUsize::new(0));
    let counts = Arc::clone(&woken);
    let wake = Box::new(move || {
        counts.fetch_add(1, Ordering::SeqCst);
    });
    (Outbox::new(wake), woken)
}

fn output(text: String) -> News {
    News::Output(OutputKind::Program, text)
}

fn moved(id: Option<i64>, row: u32) -> News {
    News::Moved(Placed {
        id,
        row: Some(row),
        ..Placed::default()
    })
}

#[test]
fn the_ui_is_woken_once_until_it_looks() {
    let (outbox, woken) = counted();
    assert_eq!(outbox.take(), None);
    outbox.report(&State::Starting, Vec::new());
    assert_eq!(woken.load(Ordering::SeqCst), 0, "nothing new");
    outbox.report(&State::Running, Vec::new());
    outbox.report(&State::Running, vec![output("a".into())]);
    assert_eq!(woken.load(Ordering::SeqCst), 1);
    let report = outbox.take().unwrap();
    assert_eq!(
        (report.state, report.news, report.lost),
        (State::Running, vec![output("a".into())], 0)
    );
    assert_eq!(outbox.take(), None);
    outbox.report(&State::Starting, Vec::new());
    assert_eq!(woken.load(Ordering::SeqCst), 2);
}

#[test]
fn the_oldest_output_goes_and_all_else_stays() {
    let (outbox, _) = counted();
    let piece = OUTPUT_BYTES_MAX / 8 - PIECE_COST;
    let mut news: Vec<News> = (0..8u8)
        .map(|i| output(char::from(b'a' + i).to_string().repeat(piece)))
        .collect();
    news.insert(0, News::Refused("x".into()));
    outbox.report(&State::Running, news.clone());
    let report = outbox.take().unwrap();
    assert_eq!((report.news.len(), report.lost), (9, 0), "at the bound");
    news.push(output(String::from("last")));
    outbox.report(&State::Running, news);
    let report = outbox.take().unwrap();
    assert_eq!(report.news[0], News::Refused("x".into()));
    assert_eq!(report.news.last(), Some(&output("last".into())));
    assert_eq!(report.lost, 3 * piece);
    assert_eq!(report.news.len(), 7);
    // Short pieces cost what they take.
    outbox.report(
        &State::Running,
        vec![output("x".into()); OUTPUT_BYTES_MAX / PIECE_COST],
    );
    assert!(outbox.take().unwrap().lost > 0);
}

#[test]
fn a_breakpoint_s_last_change_counts_and_they_are_bounded() {
    let (outbox, _) = counted();
    outbox.report(
        &State::Running,
        vec![
            moved(Some(1), 1),
            moved(None, 5),
            moved(Some(2), 2),
            moved(Some(1), 3),
        ],
    );
    let report = outbox.take().unwrap();
    assert_eq!(report.news, [moved(Some(1), 3), moved(Some(2), 2)]);
    let ids = 0..=i64::try_from(MOVED_MAX).unwrap();
    outbox.report(&State::Running, ids.map(|id| moved(Some(id), 0)).collect());
    let refused = vec![News::Refused("x".into()); REFUSED_MAX + 1];
    outbox.report(&State::Running, refused);
    assert_eq!(outbox.take().unwrap().news.len(), MOVED_MAX + REFUSED_MAX);
}
