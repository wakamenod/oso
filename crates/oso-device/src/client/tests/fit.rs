//! Tests of the size that a picture shows in, and of an emulator beside a simulator.
//!
//! Must not depend on: the helper itself.

use std::ffi::OsStr;
use std::sync::Arc;
use std::sync::mpsc::channel;

use super::{PATIENCE, TIMES, UDID, fakes, small, version};
use crate::client::arguments;
use crate::limits::MAX_SIDE;
use crate::message::Asked;

#[test]
fn each_helper_is_told_the_newest_size_after_its_hello() {
    let (say, asked) = channel();
    let mut fakes = fakes(TIMES, move |start, mut helper| {
        helper.hello();
        // The first gets a size asked for while it runs, and ends. The next has it before all else.
        if start == 0 {
            helper.size(small());
            helper.frame(0, 1);
        }
        while let Ok((asked, _)) = helper.channel.asked() {
            if let Asked::Fit { width, height } = asked {
                let _ = say.send((start, width, height));
                if start == 0 && width == MAX_SIDE {
                    return;
                }
            }
        }
    });
    let live = fakes.live();
    fakes.until(&live, |live| version(live) == 1);
    for size in [(300, 600), (300, 600), (MAX_SIDE + 1, 0)] {
        live.fit(size.0, size.1);
    }
    let told = || asked.recv_timeout(PATIENCE).unwrap();
    assert_eq!(told(), (0, 300, 600));
    assert_eq!(told(), (0, 300, 600), "the same again is asked for afresh");
    assert_eq!(told(), (0, MAX_SIDE, 1));
    assert_eq!(told(), (1, MAX_SIDE, 1));
    fakes.over(live);
}

#[test]
fn an_emulator_whose_id_reads_as_a_udid_is_no_simulator() {
    let xcode = OsStr::new("/Xcode");
    assert_eq!(arguments(UDID, Some(xcode), false), [UDID, "/Xcode"]);
    for (watches, how) in [(false, "show"), (true, "watch")] {
        let args = arguments("Pixel_9", None, watches);
        assert_eq!(args, ["emulator", how, "Pixel_9"]);
    }
    let mut fakes = fakes(TIMES, |_, helper| {
        // No hello: the emulator's may be over before a slow helper says it.
        assert_eq!(helper.ended(), []);
    });
    let simulator = fakes.live();
    let emulator = fakes.lives.emulator(UDID);
    assert!(!Arc::ptr_eq(&simulator.0, &emulator.0));
    let same = fakes.lives.emulator(UDID);
    assert!(Arc::ptr_eq(&same.0, &emulator.0));
    drop((emulator, same));
    fakes.over(simulator);
}

#[test]
fn one_that_only_watches_is_beside_the_picture_there_is_and_shared_by_nobody() {
    let (say, started) = channel();
    let mut fakes = fakes(TIMES, |_, helper| {
        helper.ended();
    });
    let launch = Arc::clone(&fakes.lives.launch);
    fakes.lives.launch = Arc::new(move |id, xcode, watches| {
        let _ = say.send(watches);
        launch(id, xcode, watches)
    });
    let shown = fakes.lives.emulator("Pixel_9");
    let looks = [
        fakes.lives.watch_emulator("Pixel_9"),
        fakes.lives.watch_emulator("Pixel_9"),
    ];
    assert!(!Arc::ptr_eq(&looks[0].0, &looks[1].0));
    assert!(looks.iter().all(|look| !Arc::ptr_eq(&look.0, &shown.0)));
    // Nor does a window get one of them.
    assert!(Arc::ptr_eq(&fakes.lives.emulator("Pixel_9").0, &shown.0));
    let mut all: Vec<bool> = (0..3)
        .map(|_| started.recv_timeout(PATIENCE).unwrap())
        .collect();
    all.sort_unstable();
    assert_eq!(all, [false, true, true]);
    drop(looks);
    fakes.over(shown);
}
