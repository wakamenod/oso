//! What a helper said last is read, whatever oso wrote to it once it was gone (ADR 0357, step 2). Each test
//! has the write come after the end, and holds oso's reader back for that.
//!
//! Must not depend on: the real helper.

use std::sync::{Arc, Mutex};

use super::super::Launch;
use super::*;

/// A helper that said its hello, `first` and why it ends, and is gone, all before oso reads.
fn gone(first: Told, why: Words) -> Arc<Launch> {
    Arc::new(move |_, _, _| {
        let (ours, theirs) = ControlStream::pair()?;
        let helper = Helper {
            channel: Channel::new(theirs)?,
            memory: None,
        };
        helper.hello();
        helper.tell(&first);
        helper.tell(&Told::Failed(why.clone()));
        Ok((None, ours))
    })
}

/// The helper is gone before oso writes to it, so the write fails while the reason is still unread.
#[test]
fn a_reason_is_read_also_when_the_helper_went_before_oso_wrote_to_it() {
    let why = Words::new("a fault in the helper");
    let broken = End::Broken(Why::Said(why.clone()));
    // Before it is given the memory: it said all of it before oso reads.
    let mut early = fakes(TIMES, |_, _| {});
    early.lives.launch = gone(Told::Size(small()), why.clone());
    let live = early.live();
    assert_eq!(early.end(&live), broken);

    // Before its frame's place is given back: oso can write nothing until it went.
    let ((say, said), (go, goes)) = (channel(), channel());
    let goes = Mutex::new(goes);
    let mut late = fakes(TIMES, move |_, mut helper| {
        helper.hello();
        helper.size(small());
        say.send(()).unwrap();
        goes.lock().unwrap().recv().unwrap();
        helper.tell(&Told::Frame { place: 0 });
        helper.tell(&Told::Failed(why.clone()));
        drop(helper);
        say.send(()).unwrap();
    });
    let live = late.live();
    for _ in 0..EARLY_ENDS {
        said.recv_timeout(PATIENCE).unwrap();
        let writes = live.0.0.writes.lock().unwrap();
        go.send(()).unwrap();
        said.recv_timeout(PATIENCE).unwrap();
        drop(writes);
    }
    assert_eq!(late.end(&live), broken);
}

#[test]
fn a_reason_is_read_also_after_a_touch_that_came_too_late() {
    let why = Words::new("a fault in the helper");
    let ((say, said), (go, goes)) = (channel(), channel());
    let goes = Mutex::new(goes);
    let mut fakes = fakes(TIMES, |_, _| {});
    fakes.lives.launch = gone(Told::Hands(true), why.clone());
    // Whoever tells news waits: so what follows is read only after the touch.
    fakes.lives.tell = Arc::new(move |_| {
        say.send(()).unwrap();
        let _ = goes.lock().unwrap().recv();
    });
    let live = fakes.live();
    let mut touches = 0;
    let end = loop {
        said.recv_timeout(PATIENCE).unwrap();
        if let State::Ended(end) = live.state() {
            break end;
        }
        if live.hands() == Some(true) {
            assert!(!live.touch(Finger::Down, Point { x: 1, y: 1 }));
            touches += 1;
        }
        go.send(()).unwrap();
    };
    drop(go);
    assert_eq!((end, touches), (End::Broken(Why::Said(why)), EARLY_ENDS));
}
