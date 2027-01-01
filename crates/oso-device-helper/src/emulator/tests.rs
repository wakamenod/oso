//! Tests of an emulator's screen and of the short runs, with scripts in the places of curl and `lsof`.
//!
//! Must not depend on: an emulator, the real curl or `lsof`, or the person's folders.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use oso_platform::process::{Carried, Executable, Sink, Source, Spawn, spawn, start_time};

use super::wire::framed;
use super::wire::tests::sent;
use super::*;

mod short_runs;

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

/// How many [`Scripts`] are held: their folder goes with the last.
// `cfg(test)` again, as this file is a test module only through `emulator.rs`: the architecture test
// sees each file alone, and lets a `static` be only in a test item (ADR 0038).
#[cfg(test)]
static HELD: Mutex<usize> = Mutex::new(0);

/// A hold on the two scripts that all the [`StandIn`]s share. Each links to them: macOS looks at a new
/// program before its first start, at one at a time for the whole Mac, and a link to one that ran already
/// costs nothing. So they name no folder, and nobody writes to one that is there.
struct Scripts;

impl Scripts {
    fn hold() -> Self {
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        if *held == 0 {
            let at = Self::folder();
            let _ = fs::remove_dir_all(&at);
            fs::create_dir(&at).unwrap();
            write_script(
                &at.join("curl"),
                "#!/bin/sh\n[ \"$1\" = first ] && exit 0\nat=${0%/*}\n: > \"$at/running/$$\"\n\
                 printf '%s\\n' \"$@\" > \"$at/args\"\nenv > \"$at/variables\"\n\
                 cat /dev/fd/3 > \"$at/config\"\ncat > \"$at/asked.$$\"\nmv \"$at/asked.$$\" \"$at/asked\"\n\
                 . \"$at/does\"\n",
            );
            write_script(
                &at.join("lsof"),
                "#!/bin/sh\n[ \"$1\" = first ] && exit 0\nat=${0%/*}\n. \"$at/looks\"\n",
            );
        }
        *held += 1;
        Self
    }

    fn folder() -> PathBuf {
        std::env::temp_dir().join(format!("oso-curl-{}-scripts", std::process::id()))
    }
}

impl Drop for Scripts {
    fn drop(&mut self) {
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        *held -= 1;
        if *held == 0 {
            let _ = fs::remove_dir_all(Self::folder());
        }
    }
}

/// A shell writes it, so that this process never holds it open for writing: Linux starts no such file.
/// It is started once, as macOS looks at a new program for a while then.
fn write_script(path: &Path, script: &str) {
    let sh = |program: &Path, args: &[std::ffi::OsString]| {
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
        &["-c".into(), writes, "sh".into(), path.into()],
    );
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    sh(path, &["first".into()]);
}

/// A script in curl's place, in a folder that goes with it. It keeps what it gets, and then does what the
/// file `does` says. One in the place of `lsof` does what `looks` says: at first, that [`found`] listens.
pub(super) struct StandIn(PathBuf, Scripts);

impl StandIn {
    pub(super) fn new(name: &str, does: &str) -> Self {
        // Two tests may use one name at a time.
        let own = (0..)
            .map(|n| format!("oso-curl-{}-{name}-{n}", std::process::id()))
            .map(|own| std::env::temp_dir().join(own))
            .find(|at| fs::create_dir(at).is_ok());
        let at = own.unwrap();
        fs::create_dir(at.join("running")).unwrap();
        let curl = Self(at, Scripts::hold());
        curl.does(does);
        for name in ["curl", "lsof"] {
            fs::hard_link(Scripts::folder().join(name), curl.0.join(name)).unwrap();
        }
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

    /// The run that has heard `whole` so far, once there is one.
    pub(super) fn until_heard(&self, whole: &[u8]) -> u32 {
        let mut heard = None;
        until("run that heard it", || {
            let all = fs::read_dir(self.0.join("running")).unwrap().flatten();
            heard = all
                .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
                .find(|pid| {
                    let at = self.0.join(format!("asked.{pid}"));
                    fs::read(at).is_ok_and(|asked| asked == whole)
                });
            heard.is_some()
        });
        heard.unwrap()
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

pub(super) fn until(what: &str, mut is: impl FnMut() -> bool) {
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
    /// Where its hands find nobody.
    handless: StandIn,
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
        let handless = StandIn::new(&format!("{name}-hands"), "exit 7");
        let hands = handless.hands();
        let screen = Emulator::new(found(), curls.clone(), tell, Some(hands)).unwrap();
        Self {
            curl,
            handless,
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
        // As oso looks again at the news of each picture: the run before may be there until then.
        self.size();
    }
}

impl StandIn {
    fn hands(&self) -> Hands {
        Hands::new(found(), self.curls(), Arc::new(|| {})).unwrap()
    }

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
    assert_ne!(test.screen.hands(), Some(true));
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
}

/// The device was turned, and drew nothing: the run there is stays silent.
#[test]
fn the_same_size_again_brings_the_picture_as_the_device_lies_now() {
    let mut test = Test::new("turned", (3, 2));
    test.until_it_shows((3, 2));
    test.screen.fit(60, 40);
    until("the run for that size", || {
        test.size();
        test.curl.runs() == (2, 1)
    });
    test.curl.shows((2, 3));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(test.size(), Some((3, 2)), "nothing says so by itself");
    test.screen.fit(60, 40);
    test.until_it_shows((2, 3));
    test.curl.until_running(1);
    assert_eq!(test.curl.runs(), (3, 1));
    assert_eq!(test.curl.bytes("asked"), framed(&wire::pictures((60, 40))));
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
            Emulator::new(found(), curls, news, Some(test.handless.hands())).unwrap()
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

#[test]
fn one_that_only_watches_says_nothing_of_touches_and_asks_for_pictures_alone() {
    let curl = StandIn::new("watches", SHOWS);
    curl.shows((3, 2));
    let mut screen = Emulator::new(found(), curl.curls(), Arc::new(|| {}), None).unwrap();
    until("its picture", || {
        matches!(screen.now(), Now::Picture { .. })
    });
    screen.touch(Finger::Down, Point { x: 1, y: 1 });
    screen.press(Button::Home);
    assert_eq!(screen.hands(), None, "nothing is said of it");
    let (say, said) = std::sync::mpsc::channel();
    screen.went(Box::new(move |went| say.send(went).unwrap()));
    assert!(!said.recv().unwrap());
    assert_eq!(curl.runs(), (1, 1), "the run for pictures, and no other");
    assert!(curl.read("config").contains("/streamScreenshot\""));
    drop(screen);
    curl.until_running(0);
}
