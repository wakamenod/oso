//! When a place is looked for, and what an exit hears of those that wait.
//!
//! Must not depend on: the app or the window.

use super::*;

/// A place that is there, and one that is not.
fn places() -> (PathBuf, PathBuf) {
    let there = std::env::temp_dir();
    let gone = there.join(format!("oso-input-place-{}-gone", std::process::id()));
    (there, gone)
}

fn place(id: u64, path: &Path) -> Look {
    Look::Place(id, path.to_owned(), Instant::now())
}

/// What is reported for `looks`, each looked for at once.
#[test]
fn each_place_is_looked_for_in_the_order_given() {
    let (there, gone) = places();
    let (looks, asked) = mpsc::channel();
    let (said, heard) = mpsc::channel();
    let thread = thread::spawn(move || {
        run(&asked, Duration::ZERO, |id, found| {
            said.send((id, found)).unwrap()
        });
    });
    looks.send(place(1, &there)).unwrap();
    looks.send(place(2, &gone)).unwrap();
    assert_eq!(heard.recv(), Ok((1, true)));
    assert_eq!(heard.recv(), Ok((2, false)));
    drop(looks);
    thread.join().unwrap();
}

/// Long before they are due, those that wait are looked for as the app goes; what was said
/// before is said again, as the app may not have taken it.
#[test]
fn an_exit_hears_of_all_that_wait_and_of_the_last_looks() {
    let (there, gone) = places();
    let (looks, asked) = mpsc::channel();
    let (said, heard) = mpsc::channel();
    let long = Duration::from_secs(3600);
    let thread = thread::spawn(move || {
        run(&asked, long, |id, found| said.send((id, found)).unwrap());
    });
    // Due already: an hour and more ago, where the clock goes back so far.
    let due = Instant::now().checked_sub(long);
    if let Some(due) = due {
        looks.send(Look::Place(0, there.clone(), due)).unwrap();
        assert_eq!(heard.recv(), Ok((0, true)));
    }
    looks.send(place(1, &gone)).unwrap();
    looks.send(place(2, &there)).unwrap();
    let (answer, answers) = mpsc::channel();
    looks.send(Look::Now(answer)).unwrap();
    let mut all: Vec<_> = answers.iter().collect();
    if due.is_some() {
        assert_eq!(all.remove(0), (0, true));
    }
    assert_eq!(all, [(1, false), (2, true)]);
    drop(looks);
    thread.join().unwrap();
}
