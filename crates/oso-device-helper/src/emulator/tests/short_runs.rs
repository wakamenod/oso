//! Tests of the runs that ask an emulator for one thing, and of the codes that they end with.
//!
//! Must not depend on: an emulator, or the real curl and `lsof`.

use super::super::short::*;
use super::*;

const TIMES: Times = Times {
    appears: Duration::from_millis(300),
    starts: LONG,
    goes: LONG,
    turns: LONG,
    pace: Duration::from_millis(5),
};

#[test]
fn a_turn_lays_the_device_on_its_side_or_sets_it_upright_and_ends_once_it_is_there() {
    // The emulator keeps the angle it is told, and says one between for a while.
    let does = "case $(cat \"$at/config\") in *setPhysicalModel*)
        cp \"$at/asked\" \"$at/set\"; printf '\\0\\0\\0\\0\\0'; printf 0 >&2; exit;; esac
        [ -e \"$at/set\" ] && [ -e \"$at/late\" ] && { cat \"$at/set\"; printf 0 >&2; exit; }
        [ -e \"$at/set\" ] && : > \"$at/late\"; cat \"$at/answer\"; printf 0 >&2";
    for (n, (from, to)) in [
        (0.0, 90.0),
        (-4.0, 90.0),
        (44.0, 90.0),
        (46.0, 0.0),
        (90.0, 0.0),
        (180.0, 0.0),
        (-90.0, 0.0),
    ]
    .into_iter()
    .enumerate()
    {
        let curl = StandIn::new(&format!("turn-{n}"), does);
        curl.answers(&[&wire::angles_set([-5.0, 0.0, from])]);
        assert_eq!(turn(&|| Some(found()), &curl.curls(), TIMES), DONE);
        assert_eq!(
            curl.bytes("set"),
            framed(&wire::angles_set([-5.0, 0.0, to]))
        );
        assert!(curl.has("late"), "it did not wait");
    }
    let curl = StandIn::new("turn-none", does);
    assert_eq!(turn(&|| None, &curl.curls(), TIMES), NOT_THERE);
    curl.listens("[::1]:8554");
    assert_eq!(turn(&|| Some(found()), &curl.curls(), TIMES), NO_WAY);
}

#[test]
fn a_turn_whose_reading_fails_sets_nothing_and_one_that_never_arrives_takes_too_long() {
    let does = "case $(cat \"$at/config\") in *setPhysicalModel*)
        : > \"$at/set\"; printf '\\0\\0\\0\\0\\0'; printf 0 >&2; exit;; esac
        [ -e \"$at/set\" ] && exit 56; cat \"$at/answer\"; printf 0 >&2";
    let short = Times {
        turns: Duration::from_millis(300),
        ..TIMES
    };
    let curl = StandIn::new("turn-fails", does);
    let turns = || turn(&|| Some(found()), &curl.curls(), short);
    // Two angles instead of three, and none at all.
    for answer in [&[26, 10, 10, 8, 0, 0, 0, 0, 0, 0, 0, 0][..], &[]] {
        curl.answers(&[answer]);
        assert_eq!(turns(), NOT_TAKEN);
        assert!(!curl.has("set"), "{answer:?}");
    }
    curl.answers(&[&wire::angles_set([0.0; 3])]);
    assert_eq!(turns(), TOO_LONG);
    assert!(curl.has("set"));
}

#[test]
fn a_fold_closes_the_device_unless_it_is_closed_and_says_which_once_it_is_there() {
    let does = "case $(cat \"$at/config\") in *setPhysicalModel*)
        cp \"$at/asked\" \"$at/set\"; printf '\\0\\0\\0\\0\\0'; printf 0 >&2; exit;; esac
        [ -e \"$at/set\" ] && { cat \"$at/set\"; printf 0 >&2; exit; }
        cat \"$at/answer\"; printf 0 >&2";
    for (n, (from, angles, to, which)) in [
        (180.0, vec![0, 180], 0.0, "0\n"),
        // Half open, as far from the one as from the other.
        (90.0, vec![0, 180], 0.0, "0\n"),
        (31.0, vec![0, 180], 0.0, "0\n"),
        (0.0, vec![0, 180], 180.0, "1\n"),
        (20.0, vec![0, 180], 180.0, "1\n"),
        (180.0, vec![90], 90.0, "0\n"),
        (90.0, vec![90], 90.0, "0\n"),
    ]
    .into_iter()
    .enumerate()
    {
        let curl = StandIn::new(&format!("fold-{n}"), does);
        curl.answers(&[&wire::hinge_set(from)]);
        let mut out = Vec::new();
        let code = fold(&|| Some(found()), &curl.curls(), TIMES, (angles, &mut out));
        assert_eq!((code, out), (DONE, which.as_bytes().to_vec()));
        assert_eq!(curl.bytes("set"), framed(&wire::hinge_set(to)));
    }
    let curl = StandIn::new("fold-none", does);
    let folds = |find: Find<'_>, angles| fold(find, &curl.curls(), TIMES, (angles, Vec::new()));
    assert_eq!(folds(&|| None, vec![0]), NOT_THERE);
    // A device with no hinge may say nothing of one. Nothing is set then.
    curl.answers(&[&[]]);
    assert_eq!(folds(&|| Some(found()), vec![0, 180]), NOT_TAKEN);
    curl.answers(&[&wire::hinge_set(0.0)]);
    assert_eq!(folds(&|| Some(found()), Vec::new()), NOT_TAKEN);
    assert!(!curl.has("set"));
}

#[test]
fn only_plain_angles_are_taken() {
    let curl = StandIn::new("fold-args", "exit 7");
    for angles in [&["-1"][..], &["361"], &["0", "1e2"], &["0", ""], &["0180"]] {
        let args = [&["fold", "Pixel_9"], angles].concat();
        let io = (&[][..], Vec::new());
        let code = short_run(&args, &curl.0, &curl.curls(), TIMES, io);
        assert_eq!(code, NOT_ASKED, "{angles:?}");
    }
}

#[test]
fn a_point_of_a_turned_picture_is_turned_back() {
    let max = u16::MAX;
    let at = Point { x: 1000, y: 7000 };
    for (turn, x, y) in [
        (Turn::None, 1000, 7000),
        (Turn::Left, max - 7000, 1000),
        (Turn::Half, max - 1000, max - 7000),
        (Turn::Right, 7000, max - 1000),
    ] {
        assert_eq!(unturned(turn, at), Point { x, y }, "{turn:?}");
    }
}

#[test]
fn up_waits_until_the_device_has_started() {
    let curl = StandIn::new("up", "exit 7");
    let looks = AtomicUsize::new(0);
    let find = || {
        match looks.fetch_add(1, Ordering::Relaxed) {
            // It does not run yet, then does not answer, then has not started.
            0..3 => return None,
            3 => curl.does("exit 7"),
            4 => {
                curl.answers(&[&[16, 1]]);
                curl.does("cat \"$at/answer\"; printf 0 >&2");
            }
            _ => curl.answers(&[&[16, 1, 24, 1]]),
        }
        Some(found())
    };
    assert_eq!(up(&find, &curl.curls(), TIMES), DONE);
    assert_eq!(looks.load(Ordering::Relaxed), 6);
    assert!(curl.read("config").contains("/getStatus\""));
}

#[test]
fn up_ends_when_there_is_none_or_it_takes_too_long() {
    let curl = StandIn::new("none", "exit 7");
    assert_eq!(up(&|| None, &curl.curls(), TIMES), NOT_THERE);
    let looks = AtomicUsize::new(0);
    let goes = || (looks.fetch_add(1, Ordering::Relaxed) == 0).then(found);
    let long = Times {
        appears: LONG,
        ..TIMES
    };
    assert_eq!(up(&goes, &curl.curls(), long), NOT_THERE, "it went");
    let short = Times {
        starts: Duration::from_millis(50),
        ..TIMES
    };
    assert_eq!(up(&|| Some(found()), &curl.curls(), short), TOO_LONG);
}

#[test]
fn up_ends_soon_if_the_emulator_listens_elsewhere_and_goes_on_if_that_was_once() {
    let curl = StandIn::new("elsewhere", "cat \"$at/answer\"; printf 0 >&2");
    curl.answers(&[&[24, 1]]);
    let long = Times {
        appears: LONG,
        starts: LONG,
        ..TIMES
    };
    let up = |looks: &dyn Fn(usize)| {
        let count = AtomicUsize::new(0);
        let find = || {
            looks(count.fetch_add(1, Ordering::Relaxed));
            Some(found())
        };
        let code = up(&find, &curl.curls(), long);
        (code, count.into_inner())
    };
    let shut: [&dyn Fn(); 2] = [&|| curl.listens("[::1]:8554"), &|| curl.looks("exit 3")];
    for shut in shut {
        assert_eq!(up(&|_| shut()), (NO_WAY, 2));
        // Between two that find no way in, one that does.
        let once = |at| match at {
            1 => curl.looks("exit 1"),
            4 => curl.listens("127.0.0.1:8554"),
            _ => shut(),
        };
        assert_eq!(
            up(&|at| if at == 3 {
                curl.looks("exit 1")
            } else {
                once(at)
            }),
            (DONE, 5)
        );
    }
}

#[test]
fn up_ends_if_the_emulator_never_listens() {
    let curl = StandIn::new("never", "exit 7");
    curl.looks("exit 1");
    let soon = Times {
        appears: Duration::from_millis(50),
        starts: LONG,
        ..TIMES
    };
    assert_eq!(up(&|| Some(found()), &curl.curls(), soon), NO_WAY);
    assert_eq!(curl.runs().0, 0, "nothing was called");
}

#[test]
fn off_says_that_there_is_no_way_in_and_calls_nobody() {
    let curl = StandIn::new("no-way", "exit 7");
    for looks in ["exit 1", "exit 3", "printf 'p1\\nn127.0.0.1:8554\\n'"] {
        curl.looks(looks);
        assert_eq!(
            off(&|| Some(found()), &curl.curls(), TIMES),
            NO_WAY,
            "{looks}"
        );
    }
    curl.listens("[::1]:8554");
    assert_eq!(off(&|| Some(found()), &curl.curls(), TIMES), NO_WAY);
    assert_eq!(curl.runs().0, 0);
}

#[test]
fn up_ends_at_the_same_refusal_twice_and_not_at_one() {
    for code in [16, 12] {
        let curl = StandIn::new(&format!("refused-{code}"), &format!("printf {code} >&2"));
        assert_eq!(up(&|| Some(found()), &curl.curls(), TIMES), NOT_TAKEN);
        assert_eq!(curl.runs().0, 2);
    }
    // One of its first moments, another, and none between two: it goes on.
    let curl = StandIn::new("refused-once", "exit 7");
    let looks = AtomicUsize::new(0);
    let find = || {
        match looks.fetch_add(1, Ordering::Relaxed) {
            0 | 3 => curl.does("printf 16 >&2"),
            1 => curl.does("printf 12 >&2"),
            2 => curl.does("exit 7"),
            _ => {
                curl.answers(&[&[24, 1]]);
                curl.does("cat \"$at/answer\"; printf 0 >&2");
            }
        }
        Some(found())
    };
    assert_eq!(up(&find, &curl.curls(), TIMES), DONE);
    assert_eq!(looks.load(Ordering::Relaxed), 5);
}

#[test]
fn off_asks_once_and_waits_for_the_process_to_go() {
    let curl = StandIn::new("off", "cat \"$at/answer\"; printf 0 >&2");
    curl.answers(&[&[]]);
    let short = Times {
        goes: Duration::from_millis(50),
        ..TIMES
    };
    let off = |find: Find<'_>| off(find, &curl.curls(), short);
    assert_eq!(off(&|| None), NOT_THERE);
    assert_eq!(curl.runs().0, 0);
    assert_eq!(off(&|| Some(found())), TOO_LONG, "this process stays");
    assert_eq!(curl.bytes("asked"), framed(&wire::shut_down()));
    assert!(curl.read("config").contains("/setVmState\""));
    assert_eq!(curl.runs().0, 1);
    let gone = || {
        let process = Carried::new(std::process::id(), SystemTime::UNIX_EPOCH);
        Some(Found { process, ..found() })
    };
    // It went before it had answered.
    curl.does("exit 56");
    assert_eq!(off(&gone), DONE);
    curl.does("printf 16 >&2");
    assert_eq!(off(&|| Some(found())), NOT_TAKEN);
}

#[test]
fn a_still_is_a_png_or_nothing() {
    let curl = StandIn::new("still", "cat \"$at/answer\"; printf 0 >&2");
    let png = b"\x89PNG\r\n\x1a\nand more";
    let picture = [&[34, 16][..], png].concat();
    let still = |find: Find<'_>| {
        let mut out = Vec::new();
        (still(find, &curl.curls(), &mut out), out)
    };
    curl.answers(&[&picture]);
    assert_eq!(still(&|| Some(found())), (DONE, png.to_vec()));
    assert!(curl.read("config").contains("/getScreenshot\""));
    assert_eq!(curl.bytes("asked"), framed(&[]));
    for other in [&b"\x22\x03GIF"[..], b"", b"\x22\x09\x89PNG"] {
        curl.answers(&[other]);
        assert_eq!(still(&|| Some(found())), (NOT_TAKEN, Vec::new()));
    }
    assert_eq!(still(&|| None).0, NOT_THERE);
}

#[test]
fn a_short_run_that_nobody_knows_does_nothing() {
    let curl = StandIn::new("asked", "exit 7");
    let home = std::env::temp_dir().join("oso-no-such-home");
    let run = |args: &[&str]| {
        short_run(
            args,
            &home,
            &curl.curls(),
            TIMES,
            (std::io::empty(), std::io::sink()),
        )
    };
    for args in [
        &[][..],
        &["up"],
        &["off", "-wipe-data"],
        &["up", "a b"],
        &["wipe", "Pixel_9"],
    ] {
        assert_eq!(run(args), NOT_ASKED, "{args:?}");
    }
    assert_eq!(run(&["list"]), DONE);
    assert_eq!(run(&["off", "Pixel_9"]), NOT_THERE);
    assert_eq!(curl.runs().0, 0);
}

/// A text that is in nothing else of the test's.
const SECRET: &str = "hunter2 日本語 🔑";

#[test]
fn a_paste_puts_the_text_on_the_clipboard_and_it_is_nowhere_else() {
    let curl = StandIn::new("paste", "printf '\\0\\0\\0\\0\\0'; printf 0 >&2");
    let pastes = |text: &str| paste(&|| Some(found()), &curl.curls(), text.as_bytes());
    assert_eq!(pastes(SECRET), DONE);
    assert_eq!(curl.bytes("asked"), framed(&wire::clip(SECRET)));
    assert!(curl.read("config").contains("/setClipboard\""));
    for file in ["args", "variables", "config"] {
        assert!(!curl.read(file).contains("hunter2"), "{file}");
    }
    let most = "a".repeat(100_000);
    assert_eq!(pastes(&most), DONE);
    assert_eq!(curl.bytes("asked").len(), 5 + 4 + most.len());
}

#[test]
fn a_paste_that_fails_says_only_a_code() {
    let curl = StandIn::new("paste-fails", "exit 56");
    let find = || Some(found());
    let pastes = |text: &[u8]| paste(&find, &curl.curls(), text);
    // curl ends before it has read all, too.
    let long = SECRET.repeat(4_000);
    assert_eq!(pastes(long.as_bytes()), NOT_TAKEN);
    curl.does("printf '%s' \"$(cat \"$at/asked\")\"; printf 16 >&2");
    assert_eq!(pastes(SECRET.as_bytes()), NOT_TAKEN);
    let failure = (curl.curls())
        .call(&found(), "setClipboard", &wire::clip(SECRET))
        .unwrap_err();
    assert!(!format!("{failure:?} {}", failure.words()).contains("hunter2"));
    curl.listens("[::1]:8554");
    assert_eq!(pastes(SECRET.as_bytes()), NO_WAY);
    assert_eq!(paste(&|| None, &curl.curls(), SECRET.as_bytes()), NOT_THERE);
}

#[test]
fn what_is_no_text_or_too_long_is_not_sent() {
    let curl = StandIn::new("paste-not", "exit 0");
    let pastes = |text: &[u8]| paste(&|| Some(found()), &curl.curls(), text);
    assert_eq!(pastes(&[b'a', 0xff]), NOT_ASKED);
    assert_eq!(pastes(&vec![b'a'; 100_001]), NOT_ASKED);
    assert!(!curl.has("config"), "curl was started");
}
