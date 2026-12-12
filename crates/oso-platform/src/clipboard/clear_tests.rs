//! Tests of clearing a write that asked for it (ADR 0283): when its time comes, at once for an
//! exit, never another app's copy, and across a read that is out or a worker left behind.
//!
//! Must not depend on: the system's clipboard, which a test must never touch.

use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use super::tests::{Empty, MAX, memory, next, over, read, write};
use super::threads::{Factory, Timing};
use super::{Backend, Clipboard, Contents, Event, Found, ImageContents, MemoryClipboard, TIMING};

/// A secret write that asks to be cleared `after`, and its report.
fn write_secret(clipboard: &Clipboard, events: &Receiver<Event>, id: u64, after: Duration) {
    clipboard.write(id, true, Some(after), Box::new(|| "hunter2".to_owned()));
    assert!(matches!(next(events), Event::Written { id: written, .. } if written == id));
}

fn cleared(events: &Receiver<Event>) -> (u64, bool) {
    match next(events) {
        Event::Cleared { id, cleared } => (id, cleared),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_write_that_asks_is_cleared_when_its_time_comes_if_the_clipboard_still_holds_it() {
    let (clipboard, events) = memory();
    let started = Instant::now();
    write_secret(&clipboard, &events, 1, Duration::from_millis(100));
    assert!(clipboard.memory().unwrap().get().is_some());
    assert_eq!(cleared(&events), (1, true));
    assert!(started.elapsed() >= Duration::from_millis(100));
    assert_eq!(clipboard.memory().unwrap().get(), None);
    // What it holds now, nothing, is its own: a read reads no text.
    assert_eq!(read(&clipboard, &events), Contents::Own);
}

#[test]
fn another_apps_copy_since_is_never_cleared() {
    let (clipboard, events) = memory();
    write_secret(&clipboard, &events, 1, Duration::from_millis(50));
    clipboard.memory().unwrap().set("theirs".into(), false);
    assert_eq!(cleared(&events), (1, false));
    assert_eq!(
        clipboard.memory().unwrap().get(),
        Some(("theirs".into(), false))
    );
}

#[test]
fn a_newer_write_drops_the_clear_with_no_report() {
    let (clipboard, events) = memory();
    write_secret(&clipboard, &events, 1, Duration::from_millis(50));
    let _ = write(&clipboard, &events, 2, "plain");
    thread::sleep(Duration::from_millis(200));
    assert!(events.try_recv().is_err(), "no clear, no report");
    assert_eq!(
        clipboard.memory().unwrap().get(),
        Some(("plain".into(), false))
    );
}

#[test]
fn a_clear_now_comes_after_the_writes_before_it() {
    let (clipboard, events) = memory();
    // Not waiting for the write's report: the clear finds it on the clipboard all the same.
    clipboard.write(
        1,
        true,
        Some(Duration::from_secs(60)),
        Box::new(|| "hunter2".to_owned()),
    );
    clipboard.clear_now(1);
    assert!(matches!(next(&events), Event::Written { id: 1, .. }));
    assert_eq!(cleared(&events), (1, true));
    assert_eq!(clipboard.memory().unwrap().get(), None);
    // The clear that was due went with it.
    thread::sleep(Duration::from_millis(50));
    assert!(events.try_recv().is_err());
}

#[test]
fn a_clear_now_leaves_another_apps_copy_and_a_write_that_did_not_ask() {
    let (clipboard, events) = memory();
    write_secret(&clipboard, &events, 1, Duration::from_secs(60));
    clipboard.memory().unwrap().set("theirs".into(), true);
    clipboard.clear_now(1);
    assert_eq!(cleared(&events), (1, false));
    assert_eq!(
        clipboard.memory().unwrap().get(),
        Some(("theirs".into(), true))
    );
    let _ = write(&clipboard, &events, 2, "plain");
    clipboard.clear_now(2);
    assert_eq!(cleared(&events), (2, false));
    assert!(clipboard.memory().unwrap().get().is_some());
}

#[test]
fn with_no_clipboard_a_clear_is_answered_at_once() {
    let (tx, events) = mpsc::channel();
    let clipboard = over(Empty, TIMING, move |event| {
        let _ = tx.send(event);
    });
    clipboard.write(
        1,
        true,
        Some(Duration::from_secs(60)),
        Box::new(String::new),
    );
    assert!(matches!(next(&events), Event::Written { id: 1, .. }));
    assert_eq!(cleared(&events), (1, false));
}

/// The clipboard in memory, whose image reads wait until a test lets them through. An image
/// read is the one that does not first ask whether the clipboard holds its own write.
struct SlowRead {
    memory: MemoryClipboard,
    wait: Receiver<()>,
}

impl Backend for SlowRead {
    fn change_count(&mut self) -> Option<i64> {
        self.memory.change_count()
    }

    fn write(&mut self, text: &str, concealed: bool) -> Option<i64> {
        Backend::write(&mut self.memory, text, concealed)
    }

    fn read(&mut self, max: usize) -> Found {
        self.memory.read(max)
    }

    fn read_image(&mut self, max: usize) -> ImageContents {
        let _ = self.wait.recv();
        self.memory.read_image(max)
    }

    fn has_type(&mut self, name: &str) -> Option<bool> {
        self.memory.has_type(name)
    }

    fn clear(&mut self) -> Option<i64> {
        self.memory.clear()
    }
}

/// A clipboard over `memory` whose first worker's image reads wait on `wait`, and whose later
/// workers read it at once.
fn slow_read(
    memory: &MemoryClipboard,
    wait: Receiver<()>,
    timing: Timing,
    report: impl Fn(Event) + Send + 'static,
) -> Clipboard {
    let mut first: Option<Box<dyn Backend + Send>> = Some(Box::new(SlowRead {
        memory: memory.clone(),
        wait,
    }));
    let later = memory.clone();
    let make: Factory = Box::new(move || first.take().unwrap_or_else(|| Box::new(later.clone())));
    Clipboard::spawn(make, MAX, timing, report).unwrap()
}

#[test]
fn a_clear_due_during_a_read_waits_for_its_answer() {
    let memory = MemoryClipboard::default();
    let (release, wait) = mpsc::channel();
    let (tx, events) = mpsc::channel();
    let clipboard = slow_read(&memory, wait, TIMING, move |event| {
        let _ = tx.send(event);
    });
    write_secret(&clipboard, &events, 1, Duration::from_millis(20));
    clipboard.read_image();
    thread::sleep(Duration::from_millis(100));
    assert!(memory.get().is_some(), "held while the read is out");
    release.send(()).unwrap();
    assert!(matches!(
        next(&events),
        Event::Image(ImageContents::Nothing)
    ));
    assert_eq!(cleared(&events), (1, true));
    assert_eq!(memory.get(), None);
}

#[test]
fn a_worker_that_takes_over_from_one_left_behind_does_the_clear() {
    let memory = MemoryClipboard::default();
    let (_never, wait) = mpsc::channel();
    let (tx, events) = mpsc::channel();
    let timing = Timing {
        answer: Duration::from_millis(50),
        types: Duration::from_millis(50),
        give_up: Duration::from_millis(200),
    };
    let clipboard = slow_read(&memory, wait, timing, move |event| {
        let _ = tx.send(event);
    });
    write_secret(&clipboard, &events, 1, Duration::from_millis(100));
    clipboard.read_image();
    assert!(matches!(
        next(&events),
        Event::Image(ImageContents::NoAnswer)
    ));
    assert_eq!(cleared(&events), (1, true));
    assert_eq!(memory.get(), None);
}

#[test]
fn clearing_the_clipboard_in_memory_empties_it_and_counts_as_a_change() {
    let mut memory = MemoryClipboard::default();
    memory.set("text".into(), true);
    let before = memory.change_count();
    let after = memory.clear();
    assert_ne!(after, before);
    assert_eq!(after, memory.change_count());
    assert_eq!(memory.get(), None);
}
