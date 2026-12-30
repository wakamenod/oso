//! Keys on their way to a helper (ADR 0357, step 4): how many it is not done with.
//!
//! Must not depend on: the real helper.

use std::sync::mpsc::channel;

use super::{TIMES, fakes, small, version};
use crate::message::{Asked, Told, Typed};

fn key(code: u8) -> Typed {
    Typed::new(code, 0).unwrap()
}

#[test]
fn keys_wait_until_their_helper_is_done_and_one_done_too_many_counts_for_none() {
    let (go, wait) = channel::<usize>();
    let wait = std::sync::Mutex::new(wait);
    let mut fakes = fakes(TIMES, move |_, mut helper| {
        helper.hello();
        helper.size(small());
        helper.tell(&Told::Hands(true));
        helper.frame(0, 1);
        while let Ok(done) = wait.lock().unwrap().recv() {
            for _ in 0..done {
                helper.tell(&Told::Typed);
            }
            helper.frame(0, 1);
        }
        assert_eq!(helper.ended(), [Asked::Key(key(6)), Asked::Forget]);
    });
    let live = fakes.live();
    fakes.until(&live, |live| version(live) == 1);
    live.forget_keys();
    assert_eq!(live.keys_wait(), 0);
    // Nobody waits for these.
    go.send(3).unwrap();
    fakes.until(&live, |live| version(live) == 2);
    assert_eq!(live.keys_wait(), 0);
    drop(go);
    assert!(live.key(key(6)));
    assert_eq!(live.keys_wait(), 1, "until it is done, however long");
    live.forget_keys();
    assert_eq!(live.keys_wait(), 1, "it says so also of one it drops");
    fakes.over(live);
}

#[test]
fn the_keys_of_a_helper_that_ended_wait_no_more() {
    let (go, wait) = channel::<()>();
    let wait = std::sync::Mutex::new(wait);
    let mut fakes = fakes(TIMES, move |start, mut helper| {
        helper.hello();
        helper.size(small());
        helper.tell(&Told::Hands(true));
        helper.frame(0, 1);
        if start == 0 {
            wait.lock().unwrap().recv().unwrap();
            return;
        }
        assert_eq!(helper.channel.asked().unwrap().0, Asked::Key(key(7)));
        helper.tell(&Told::Typed);
        helper.ended();
    });
    let live = fakes.live();
    fakes.until(&live, |live| version(live) == 1);
    assert!(live.key(key(5)) && live.key(key(6)));
    assert_eq!(live.keys_wait(), 2);
    go.send(()).unwrap();
    fakes.until(&live, |live| {
        version(live) == 2 && live.hands() == Some(true)
    });
    assert_eq!(live.keys_wait(), 0);
    assert!(live.key(key(7)));
    fakes.until(&live, |live| live.keys_wait() == 0);
}
