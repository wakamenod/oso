//! Tests of an emulator's screen and of the short runs, with scripts in the places of curl and `lsof`.
//!
//! Must not depend on: an emulator, the real curl or `lsof`, or the person's folders.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use oso_platform::process::{Carried, Executable, Sink, Source, Spawn, spawn, start_time};

use super::wire::framed;
use super::wire::tests::sent;
use super::*;

const LONG: Duration = Duration::from_secs(60);

/// The token of [`found`].
pub(super) const TOKEN: &str = "a-token-of-a-test";

/// An emulator whose process is this one.
pub(super) fn found() -> Found {
    let started = start_time(std::process::id()).unwrap().unwrap();
    let process = Carried::new(std::process::id(), started);
    let text = format!("avd.id=Pixel_9\ngrpc.port=8554\ngrpc.token={TOKEN}\n");
    found::said(&text, process).unwrap()
}

/// A script in curl's place, in a folder that goes with it. It keeps what it gets, and then does what the
/// file `does` says. One in the place of `lsof` does what `looks` says: at first, that [`found`] listens.
pub(super) struct StandIn(PathBuf);

impl StandIn {
    pub(super) fn new(name: &str, does: &str) -> Self {
        let at = std::env::temp_dir().join(format!("oso-curl-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&at);
        fs::create_dir_all(at.join("running")).unwrap();
        let curl = Self(at);
        curl.does(does);
        let at = curl.0.display();
        let script = format!(
            "#!/bin/sh\n[ \"$1\" = first ] && exit 0\nat='{at}'\n: > \"$at/running/$$\"\n\
             printf '%s\\n' \"$@\" > \"$at/args\"\nenv > \"$at/variables\"\n\
             cat /dev/fd/3 > \"$at/config\"\ncat > \"$at/asked.$$\"\nmv \"$at/asked.$$\" \"$at/asked\"\n\
             . \"$at/does\"\n"
        );
        curl.write_script("curl", &script);
        let script =
            format!("#!/bin/sh\n[ \"$1\" = first ] && exit 0\nat='{at}'\n. \"$at/looks\"\n");
        curl.write_script("lsof", &script);
        curl.listens("127.0.0.1:8554");
        curl
    }

    /// What `lsof` does next.
    pub(super) fn looks(&self, script: &str) {
        fs::write(self.0.join("next-looks"), script).unwrap();
        fs::rename(self.0.join("next-looks"), self.0.join("looks")).unwrap();
    }

    /// The emulator listens at `place`.
    pub(super) fn listens(&self, place: &str) {
        let pid = std::process::id();
        self.looks(&format!("printf 'p{pid}\\nf9\\nn{place}\\n'"));
    }

    /// A shell writes it, so that this process never holds it open for writing: Linux starts no such file.
    /// It is started once, as macOS looks at a new program for a while then.
    fn write_script(&self, name: &str, script: &str) {
        let path = self.0.join(name);
        let sh = |program: &std::path::Path, args: &[std::ffi::OsString]| {
            let mut child = spawn(&Spawn {
                executable: &Executable::absolute(program).unwrap(),
                args,
                cwd: None,
                project: None,
                inherit: &[],
                stdin: Source::Piped,
                stdout: Sink::Null,
                stderr: Sink::Null,
                own_process_group: false,
                own_session: false,
                set: &[],
                terminal: None,
                pass_fd: None,
                args_logged: true,
            })
            .unwrap();
            let mut stdin = child.stdin.take().unwrap();
            let _ = stdin.write_all(script.as_bytes());
            drop(stdin);
            assert!(child.wait().unwrap().success());
        };
        let writes = "exec cat > \"$1\"".into();
        sh(
            "/bin/sh".as_ref(),
            &["-c".into(), writes, "sh".into(), path.clone().into()],
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        sh(&path, &["first".into()]);
    }

    pub(super) fn curls(&self) -> Curls {
        let program = |name| Executable::absolute(self.0.join(name)).unwrap();
        Curls::new(program("curl"), program("lsof"))
    }

    /// What the next run does. It is there at once, never half of it.
    pub(super) fn does(&self, script: &str) {
        fs::write(self.0.join("next"), script).unwrap();
        fs::rename(self.0.join("next"), self.0.join("does")).unwrap();
    }

    /// What `answer` holds: these messages, as the interface sends them.
    pub(super) fn answers(&self, messages: &[&[u8]]) {
        let framed: Vec<u8> = messages
            .iter()
            .flat_map(|message| framed(message))
            .collect();
        fs::write(self.0.join("answer"), framed).unwrap();
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }

    pub(super) fn bytes(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }

    pub(super) fn read(&self, name: &str) -> String {
        String::from_utf8(self.bytes(name)).unwrap()
    }

    /// How many runs there were, and how many of them still run.
    fn runs(&self) -> (usize, usize) {
        let all = fs::read_dir(self.0.join("running")).unwrap().flatten();
        let pids: Vec<u32> = all
            .map(|entry| entry.file_name().to_str().unwrap().parse().unwrap())
            .collect();
        let running = |pid: &&u32| matches!(start_time(**pid), Ok(Some(_)));
        (pids.len(), pids.iter().filter(running).count())
    }

    pub(super) fn until_running(&self, count: usize) {
        until(&format!("{count} runs"), || self.runs().1 == count);
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn until(what: &str, mut is: impl FnMut() -> bool) {
    let end = Instant::now() + LONG;
    while !is() {
        assert!(Instant::now() < end, "no {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Gives a picture, and stays.
const SHOWS: &str = "cat \"$at/answer\"; exec sleep 600";

struct Test {
    curl: StandIn,
    screen: Emulator,
    curls: Curls,
    news: Arc<AtomicUsize>,
}

impl Test {
    /// An emulator that shows a picture of `size`, red alone.
    fn new(name: &str, size: (u32, u32)) -> Self {
        let curl = StandIn::new(name, SHOWS);
        curl.shows(size);
        let curls = curl.curls();
        let news = Arc::new(AtomicUsize::new(0));
        let tells = Arc::clone(&news);
        let tell = Arc::new(move || {
            tells.fetch_add(1, Ordering::Relaxed);
        });
        let screen = Emulator::new(found(), curls.clone(), tell).unwrap();
        Self {
            curl,
            screen,
            curls,
            news,
        }
    }

    fn size(&mut self) -> Option<(usize, usize)> {
        match self.screen.now() {
            Now::Picture { width, height, .. } => Some((width, height)),
            Now::Nothing => None,
            other => panic!("{other:?}"),
        }
    }

    fn until_it_shows(&mut self, size: (usize, usize)) {
        until(&format!("picture of {size:?}"), || {
            self.size() == Some(size)
        });
    }
}

impl StandIn {
    fn shows(&self, (width, height): (u32, u32)) {
        let pixels = [200, 100, 50].repeat((width * height) as usize);
        self.answers(&[&sent((width, height), &pixels)]);
    }
}

#[test]
fn a_picture_comes_with_blue_first_and_a_number() {
    let mut test = Test::new("picture", (3, 2));
    test.until_it_shows((3, 2));
    assert!(test.news.load(Ordering::Relaxed) >= 1);
    assert_eq!(test.curl.bytes("asked"), framed(&wire::pictures(FIRST)));
    let layout = Layout::new(3, 2, 64).unwrap();
    let mut out = vec![7; layout.frame_len()];
    assert_eq!(test.screen.copy(layout, None, &mut out), Some(1));
    for row in out.chunks(64) {
        assert_eq!(row[..12], [50, 100, 200, 255].repeat(3));
        assert!(row[12..].iter().all(|&byte| byte == 7));
    }
    out.fill(9);
    assert_eq!(test.screen.copy(layout, Some(1), &mut out), Some(1));
    assert!(out.iter().all(|&byte| byte == 9), "nothing is new");
    let other = Layout::new(2, 3, 64).unwrap();
    assert_eq!(test.screen.copy(other, None, &mut out), None);
    assert_eq!(test.screen.hands(), Some(false));
    assert!(test.screen.elements().is_err());
    test.curl.until_running(1);
    drop(test.screen);
    test.curl.until_running(0);
}

#[test]
fn the_picture_before_stays_until_one_of_the_new_size_is_there() {
    let mut test = Test::new("fit", (3, 2));
    test.until_it_shows((3, 2));
    test.curl.shows((6, 4));
    test.curl
        .does("while [ ! -e \"$at/go\" ]; do sleep 0.01; done; cat \"$at/answer\"; exec sleep 600");
    test.screen.fit(60, 40);
    test.curl.until_running(2);
    assert_eq!(test.size(), Some((3, 2)));
    fs::write(test.curl.0.join("go"), "").unwrap();
    test.until_it_shows((6, 4));
    test.curl.until_running(1);
    assert_eq!(test.curl.bytes("asked"), framed(&wire::pictures((60, 40))));
    // The same again asks for nothing.
    test.screen.fit(60, 40);
    assert_eq!(test.curl.runs(), (2, 1));
}

#[test]
fn of_many_sizes_the_last_one_wins_and_there_is_never_a_third_run() {
    let mut test = Test::new("many", (3, 2));
    test.until_it_shows((3, 2));
    test.curl.shows((6, 4));
    for side in 1..=200 {
        test.screen.fit(side, side);
        assert!(test.curls.running() <= 2);
        std::thread::sleep(Duration::from_millis(1));
    }
    let last = framed(&wire::pictures((200, 200)));
    until("the last size", || {
        assert!(test.curls.running() <= 2);
        test.size();
        test.curls.running() == 1 && test.curl.bytes("asked") == last
    });
    assert!(test.curl.runs().0 < 200, "{:?}", test.curl.runs());
}

#[test]
fn a_new_size_that_gets_no_picture_leaves_the_one_there_is() {
    let mut test = Test::new("fails", (3, 2));
    test.until_it_shows((3, 2));
    test.curl.does("printf 13 >&2");
    test.screen.fit(60, 40);
    until("end of the new run", || {
        test.size() == Some((3, 2)) && test.screen.comes.is_none()
    });
    test.curl.until_running(1);
    test.curl.shows((6, 4));
    test.curl.does(SHOWS);
    test.screen.fit(61, 40);
    test.until_it_shows((6, 4));
}

#[test]
fn a_size_that_waits_for_a_silent_run_gets_its_turn() {
    let mut test = Test::new("silent", (3, 2));
    test.until_it_shows((3, 2));
    test.curl.does("exec sleep 600");
    test.screen.fit(60, 40);
    test.curl.until_running(2);
    test.curl.shows((6, 4));
    // The silent run may still have to read what it does.
    until("the silent run's request", || {
        test.curl.bytes("asked") == framed(&wire::pictures((60, 40)))
    });
    std::thread::sleep(Duration::from_millis(200));
    test.curl.does(SHOWS);
    test.screen.fit(61, 40);
    let before = test.news.load(Ordering::Relaxed);
    until("news", || test.news.load(Ordering::Relaxed) > before);
    test.until_it_shows((6, 4));
    test.curl.until_running(1);
}

#[test]
fn a_run_that_was_given_up_cannot_stop_the_one_that_is_shown() {
    let mut test = Test::new("late", (3, 2));
    test.until_it_shows((3, 2));
    // Its picture comes when another size is already waited for.
    lock(&test.screen.seen).comes = Some(9);
    test.curl.shows((6, 4));
    test.curl.does(SHOWS);
    let (running, out) = (test.curls)
        .stream(&found(), "streamScreenshot", &[])
        .unwrap();
    assert!(reads(out, 8, &test.screen.seen, &|| {}).is_none());
    drop(running);
    assert_eq!(test.size(), Some((3, 2)));
    let seen = lock(&test.screen.seen);
    assert_eq!((seen.shows, seen.comes), (1, Some(9)));
}

#[test]
fn an_end_is_told_with_its_reason_and_off_once_the_emulator_is_gone() {
    let ends = |name: &str, does: &str| {
        let mut test = Test::new(name, (3, 2));
        test.until_it_shows((3, 2));
        test.curl.does(does);
        // Of a run that shows, not of one that comes.
        test.screen = {
            let (news, curls) = (Arc::clone(&test.screen.news), test.curls.clone());
            Emulator::new(found(), curls, news).unwrap()
        };
        let mut end = Now::Nothing;
        until("end", || {
            end = test.screen.now();
            !matches!(end, Now::Nothing | Now::Picture { .. })
        });
        (test, end)
    };
    let said = |failure: Failure| Now::Unfit(failure.words());
    assert_eq!(
        ends("cut", "head -c 20 \"$at/answer\"").1,
        said(Failure::Ended)
    );
    assert_eq!(
        ends("status", "cat \"$at/answer\"; printf 16 >&2").1,
        said(Failure::Refused)
    );
    let lies = "printf '\\0\\377\\377\\377\\377ab'; exec sleep 600";
    assert_eq!(ends("lies", lies).1, said(Failure::Wrong));
    let none = "printf '\\0\\0\\0\\0\\2ab'; exec sleep 600";
    assert_eq!(ends("none", none).1, said(Failure::Wrong));
    let (mut test, end) = ends("gone", "exit 56");
    assert_eq!(end, said(Failure::Ended));
    test.screen.found.process = Carried::new(std::process::id(), SystemTime::UNIX_EPOCH);
    assert_eq!(test.screen.now(), Now::Off);
}

const TIMES: Times = Times {
    appears: Duration::from_millis(300),
    starts: LONG,
    goes: LONG,
    pace: Duration::from_millis(5),
};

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
    let run = |args: &[&str]| short_run(args, &home, &curl.curls(), TIMES, std::io::sink());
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
