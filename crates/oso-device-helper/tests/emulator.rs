//! The helper with macOS's own curl and `lsof` and a stand-in for an Android emulator (ADR 0380, step 3): that
//! curl takes the configuration, that the token gets there and to nobody else, and that pictures come back.
//!
//! Must not depend on: a real emulator, an SDK, or the person's folders.
//!
//! The stand-in is a copy of this program, called as an emulator is, which cargo's harness starts for
//! the ignored test `stand_in`. It writes an emulator's file into a home directory of the test's own, listens on
//! 127.0.0.1 alone on a port that the system picks, or where a test says, and speaks just enough of HTTP/2 to one
//! connection at a time. What its input call hears it keeps in the file [`HEARD`] of its home. It ends when it is asked to, with the test, or after [`LIFE`].
#![cfg(target_os = "macos")]
#![expect(
    clippy::disallowed_types,
    reason = "stands in for an emulator, which listens on the loopback; no program of oso's has it"
)]

use std::cell::Cell;
use std::fs::{self, Permissions};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::AsFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use oso_device::channel::Channel;
use oso_device::message::{Asked, Button, Finger, Point, Told};
use oso_device_helper::emulator::{Curls, Times, short_run, show};
use oso_platform::control::ControlStream;
use oso_platform::process::{
    Carried, Child, Executable, PassedFd, Signal, Sink, Source, Spawn, end_now, spawn, start_time,
};
use oso_platform::shared_map::SharedMap;

/// The most that anything here takes.
const LONG: Duration = Duration::from_secs(60);

/// How long the stand-in lives at most, and how long `off` waits for its end: never so long that the
/// one could pass for the other.
const LIFE: Duration = Duration::from_secs(180);
const GOES: Duration = Duration::from_secs(20);

/// Names the home directory to the stand-in.
const HOME: &str = "OSO_TEST_EMULATOR_HOME";
/// Where it listens, and the port that its file says, if a test says so. It listens nowhere at `none`.
const PLACE: &str = "OSO_TEST_EMULATOR_PLACE";
/// Where it listens otherwise: on 127.0.0.1, in the form that an emulator uses.
const LOOPBACK: &str = "[::ffff:127.0.0.1]:0";
const PORT: &str = "OSO_TEST_EMULATOR_PORT";
/// What the last input call heard, whole, once that ended.
const HEARD: &str = "heard";
const RUNNING: &str = "Library/Caches/TemporaryItems/avd/running";

/// A token that HTTP/2's shorter spelling makes longer, so that it comes as it is.
const TOKEN: &str = "~+~+~+~+~+~+~+~+~+~+~+~+~+~+~+~+";

/// The size of the pictures, larger than one of HTTP/2's frames.
const WIDTH: u32 = 100;
const HEIGHT: u32 = 130;

// --- The stand-in

#[test]
#[ignore = "the stand-in for an emulator, which the other test starts"]
fn stand_in() {
    let Some(home) = std::env::var_os(HOME).map(PathBuf::from) else {
        return;
    };
    std::thread::spawn(|| {
        std::thread::sleep(LIFE);
        std::process::exit(1);
    });
    let place = std::env::var(PLACE).unwrap_or_else(|_| LOOPBACK.into());
    let listener = (place != "none").then(|| TcpListener::bind(place).unwrap());
    let port = std::env::var(PORT).unwrap_or_else(|_| {
        let bound = listener.as_ref().unwrap().local_addr().unwrap();
        bound.port().to_string()
    });
    let text = format!("avd.id=Stand_in\ngrpc.port={port}\ngrpc.token={TOKEN}\n");
    let folder = home.join(RUNNING);
    let file = folder.join(format!("pid_{}.ini", std::process::id()));
    fs::write(folder.join("new"), text).unwrap();
    fs::set_permissions(folder.join("new"), Permissions::from_mode(0o600)).unwrap();
    fs::rename(folder.join("new"), &file).unwrap();
    let Some(listener) = listener else {
        return std::thread::sleep(LIFE);
    };
    for stream in listener.incoming() {
        std::thread::spawn(|| answer(stream.unwrap()));
    }
}

const DATA: u8 = 0;
const HEADERS: u8 = 1;
const SETTINGS: u8 = 4;
/// Of data and headers: nothing comes after. Of settings: they are taken.
const LAST: u8 = 1;
const WHOLE_HEADERS: u8 = 4;

fn frame(kind: u8, flags: u8, stream: u32, body: &[u8]) -> Vec<u8> {
    let len = u32::try_from(body.len()).unwrap().to_be_bytes();
    [&len[1..], &[kind, flags], &stream.to_be_bytes(), body].concat()
}

/// A header that is spelled out.
fn header(name: &str, value: &str) -> Vec<u8> {
    let part = |text: &str| [&[u8::try_from(text.len()).unwrap()], text.as_bytes()].concat();
    [vec![0], part(name), part(value)].concat()
}

/// Waits until curl closed the connection. One that is closed while something of curl's is on its way is
/// reset, and curl may then end with an error before it has read the answer.
fn until_curl_goes(mut stream: TcpStream) {
    stream.set_read_timeout(Some(LONG)).unwrap();
    let _ = std::io::copy(&mut stream, &mut std::io::sink());
}

/// Answers the one call of a connection.
fn answer(mut stream: TcpStream) {
    let mut preface = [0; 24];
    stream.read_exact(&mut preface).unwrap();
    assert_eq!(&preface, b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n");
    stream.write_all(&frame(SETTINGS, 0, 0, &[])).unwrap();
    let (mut headers, mut asked) = (Vec::new(), Vec::new());
    let call = loop {
        let mut head = [0; 9];
        if stream.read_exact(&mut head).is_err() {
            // An input call whose curl was killed.
            return heard(&asked);
        }
        let [a, b, c, kind, flags, d, e, f, g] = head;
        let mut body = vec![0; u32::from_be_bytes([0, a, b, c]) as usize];
        stream.read_exact(&mut body).unwrap();
        match kind {
            SETTINGS if flags & LAST == 0 => {
                stream.write_all(&frame(SETTINGS, LAST, 0, &[])).unwrap();
            }
            HEADERS => headers.extend(body),
            DATA => asked.extend(body),
            _ => {}
        }
        if matches!(kind, HEADERS | DATA) && flags & LAST != 0 {
            break u32::from_be_bytes([d, e, f, g]);
        }
    };
    // `:status: 200` is the number 8 of the names that everybody knows.
    let begins = [vec![0x88], header("content-type", "application/grpc")].concat();
    let named = format!("Bearer {TOKEN}");
    if !headers
        .windows(named.len())
        .any(|at| at == named.as_bytes())
    {
        let refuses = [begins, header("grpc-status", "16")].concat();
        let flags = LAST | WHOLE_HEADERS;
        stream
            .write_all(&frame(HEADERS, flags, call, &refuses))
            .unwrap();
        return until_curl_goes(stream);
    }
    stream
        .write_all(&frame(HEADERS, WHOLE_HEADERS, call, &begins))
        .unwrap();
    let mut says = |message: &[u8]| {
        let len = u32::try_from(message.len()).unwrap().to_be_bytes();
        let framed = [&[0][..], &len, message].concat();
        for part in framed.chunks(16_384) {
            stream.write_all(&frame(DATA, 0, call, part)).unwrap();
        }
    };
    match &asked[5..] {
        // Its screen, of which the size is there.
        [] if is_of(&headers, "getScreenshot") => {
            let sides = [WIDTH.to_be_bytes(), HEIGHT.to_be_bytes()].concat();
            let png = [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", &sides[..]].concat();
            says(&[&[4 << 3 | 2, u8::try_from(png.len()).unwrap()], &png[..]].concat());
        }
        // Its status: it has started.
        [] => says(&[24, 1]),
        // A finger or a press, and all that came after.
        [18 | 10, ..] => {
            heard(&asked);
            says(&[]);
        }
        // It is to shut down.
        [8, 5] => says(&[]),
        // Pictures, of which there are two.
        _ => {
            for shade in [1, 2] {
                says(&picture(shade));
                std::thread::sleep(Duration::from_millis(50));
            }
            std::thread::sleep(LONG);
        }
    }
    let ends = header("grpc-status", "0");
    let flags = LAST | WHOLE_HEADERS;
    stream
        .write_all(&frame(HEADERS, flags, call, &ends))
        .unwrap();
    until_curl_goes(stream);
    if asked[5..] == [8, 5] {
        std::process::exit(0);
    }
}

/// Keeps what an input call heard, where the test finds it.
fn heard(asked: &[u8]) {
    if let Some(home) = std::env::var_os(HOME).map(PathBuf::from) {
        let _ = fs::write(home.join("next-heard"), asked);
        let _ = fs::rename(home.join("next-heard"), home.join(HEARD));
    }
}

/// Whether a call's `headers` are of `method`: by the length of its path, which comes in HTTP/2's shorter
/// spelling. No two calls without a message have the same.
fn is_of(headers: &[u8], method: &str) -> bool {
    let path = format!("/android.emulation.control.EmulatorController/{method}");
    let bits: usize = path
        .bytes()
        .map(|letter| match letter {
            b'a' | b'c' | b'e' | b'i' | b'o' | b's' | b't' => 5,
            b'v' | b'A'..=b'Z' => 7,
            _ => 6,
        })
        .sum();
    let len = u8::try_from(bits.div_ceil(8)).unwrap() | 0x80;
    // A path that is spelled out, to be kept or not.
    (headers.windows(2)).any(|at| matches!(at, [4 | 0x44, of] if *of == len))
}

/// A picture that is all of one shade.
fn picture(shade: u8) -> Vec<u8> {
    let number = |field: u8, value: u32| {
        // Two bytes hold every number here.
        let [low, high] = [value & 0x7f | 0x80, value >> 7].map(|part| u8::try_from(part).unwrap());
        [field, low, high]
    };
    let format = [number(3 << 3, WIDTH), number(4 << 3, HEIGHT)].concat();
    let pixels = vec![shade; (WIDTH * HEIGHT * 3) as usize];
    let len = u32::try_from(pixels.len()).unwrap();
    let len = [len & 0x7f | 0x80, len >> 7 & 0x7f | 0x80, len >> 14]
        .map(|part| u8::try_from(part).unwrap());
    let begins = [&[1 << 3 | 2, 6][..], &format, &[4 << 3 | 2], &len].concat();
    [begins, pixels].concat()
}

// --- The helper

#[test]
#[ignore = "the helper, which another test starts in a process of its own"]
fn helper() {
    let Some(home) = std::env::var_os(HOME).map(PathBuf::from) else {
        return;
    };
    let channel = Channel::new(ControlStream::inherited().unwrap()).unwrap();
    let curls = macos_curls();
    let shown = show(channel, "Stand_in", &home, &curls, true);
    end_now(i32::from(shown.is_err()))
}

/// The helper for the emulator of `home`, as oso's client starts it, and oso's end of its channel.
fn helper_of(home: &Path) -> (Child, Channel) {
    let (ours, theirs) = ControlStream::pair().unwrap();
    let args = ["--ignored", "--exact", "helper"].map(Into::into);
    let child = spawn(&Spawn {
        executable: &Executable::absolute(std::env::current_exe().unwrap()).unwrap(),
        args: &args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Inherit,
        own_process_group: true,
        own_session: false,
        set: &[(HOME, home.as_os_str())],
        terminal: None,
        pass_fd: Some(PassedFd::new(theirs.as_fd())),
        args_logged: true,
    })
    .unwrap();
    (child, Channel::new(ours).unwrap())
}

// --- The tests

/// The stand-in, and its home. Both go with it.
struct Emulator {
    home: PathBuf,
    child: Child,
}

impl Emulator {
    fn new(name: &str) -> Self {
        Self::at(name, &[])
    }

    /// With more variables: where it listens, and what its file says.
    fn at(name: &str, more: &[(&str, &str)]) -> Self {
        let home = std::env::temp_dir().join(format!("oso-emulator-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join(RUNNING)).unwrap();
        fs::set_permissions(home.join(RUNNING), Permissions::from_mode(0o700)).unwrap();
        let program = home.join("qemu-system-stand-in");
        fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let args = ["--ignored", "--exact", "stand_in"].map(Into::into);
        let more = more.iter().map(|(name, value)| (*name, value.as_ref()));
        let set: Vec<_> = more.chain([(HOME, home.as_os_str())]).collect();
        let child = spawn(&Spawn {
            executable: &Executable::absolute(program).unwrap(),
            args: &args,
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Inherit,
            own_process_group: false,
            own_session: false,
            set: &set,
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        Self { home, child }
    }

    /// Until its file is there. macOS may take seconds to start a program that it sees for the first time.
    fn wait_for_its_file(&self) {
        let file = self.home.join(RUNNING);
        let file = file.join(format!("pid_{}.ini", self.child.id()));
        let until = Instant::now() + LONG;
        while !file.exists() {
            assert!(Instant::now() < until, "the stand-in did not start");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Emulator {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.home);
    }
}

/// macOS's own.
fn macos_curls() -> Curls {
    let program = |path: &str| Executable::absolute(path).unwrap();
    Curls::new(program("/usr/bin/curl"), program("/usr/sbin/lsof"))
}

fn run(args: &[&str], home: &Path, curls: &Curls) -> (u8, String) {
    run_within(LONG, args, home, curls)
}

fn run_within(appears: Duration, args: &[&str], home: &Path, curls: &Curls) -> (u8, String) {
    let mut out = Vec::new();
    let times = Times {
        appears,
        starts: LONG,
        goes: GOES,
        turns: LONG,
        pace: Duration::from_millis(20),
    };
    let code = short_run(args, home, curls, times, (std::io::empty(), &mut out));
    (code, String::from_utf8(out).unwrap())
}

/// A finger goes down in the last corner and stays there, and Back is pressed, once the helper `takes` touches.
fn touches(oso: &Channel, mut takes: bool, until: Instant) {
    while !takes {
        // The pictures go on, and one may come first.
        if let Told::Hands(hands) = oso.told(Some(until)).unwrap() {
            takes = hands;
        }
    }
    let at = Point {
        x: u16::MAX,
        y: u16::MAX,
    };
    let finger = Finger::Down;
    oso.ask(Asked::Touch { finger, at }).unwrap();
    oso.ask(Asked::Press(Button::Back)).unwrap();
    // What still waits as oso goes is left out.
    oso.ask(Asked::Handed { number: 7 }).unwrap();
    while !matches!(
        oso.told(Some(until)).unwrap(),
        Told::Handed {
            number: 7,
            on: true
        }
    ) {}
}

/// What the stand-in heard of [`touches`], between a lift with no place and the last one.
fn heard_of_touches() -> Vec<u8> {
    let down = [18, 10, 10, 8, 8, 99, 16, 0x81, 1, 32, 0x80, 8];
    let back = [&[10, 10, 16, 2, 34, 6][..], b"GoBack"].concat();
    let up = [18, 7, 10, 5, 8, 99, 16, 0x81, 1];
    [&[18, 2, 10, 0][..], &down, &back, &up]
        .map(|message| {
            let len = u32::try_from(message.len()).unwrap().to_be_bytes();
            [&[0][..], &len, message].concat()
        })
        .concat()
}

#[test]
fn macos_own_curl_gets_an_emulators_pictures_and_ends_it() {
    let mut emulator = Emulator::new("pictures");
    let home = emulator.home.clone();
    let curls = macos_curls();
    assert_eq!(run(&["up", "Stand_in"], &home, &curls).0, 0);
    let listed = run(&["list"], &home, &curls);
    assert_eq!(listed, (0, "Stand_in\n".into()));

    let (ours, theirs) = ControlStream::pair().unwrap();
    let (its_home, its) = (home.clone(), curls.clone());
    let helper = std::thread::spawn(move || {
        let channel = Channel::new(theirs).unwrap();
        show(channel, "Stand_in", &its_home, &its, true)
    });
    let oso = Channel::new(ours).unwrap();
    let until = Instant::now() + LONG;
    let takes = Cell::new(false);
    let told = || loop {
        match oso.told(Some(until)).unwrap() {
            Told::Hello { .. } => {}
            Told::Hands(hands) => takes.set(hands),
            told => return told,
        }
    };
    let Told::Size(layout) = told() else {
        panic!("no size")
    };
    assert_eq!((layout.width(), layout.height()), (WIDTH, HEIGHT));
    let map = SharedMap::create(layout.memory_len()).unwrap();
    let len = u32::try_from(map.len()).unwrap();
    oso.give_memory(len, map.as_fd()).unwrap();
    let mut frame = Vec::new();
    loop {
        let Told::Frame { place } = told() else {
            panic!("no frame")
        };
        let start = layout.start_of(place).unwrap();
        map.copy_out(start, layout.frame_len(), &mut frame).unwrap();
        oso.ask(Asked::Free { place }).unwrap();
        // The first may have been passed over.
        assert!(matches!(frame[..4], [1, 1, 1, 255] | [2, 2, 2, 255]));
        if frame[0] == 2 {
            break;
        }
    }
    let last = layout.stride() as usize * (HEIGHT as usize - 1) + WIDTH as usize * 4 - 4;
    assert_eq!(frame[last..last + 4], [2, 2, 2, 255]);
    touches(&oso, takes.get(), until);
    // It goes with the finger down.
    drop(oso);
    helper.join().unwrap().unwrap();
    assert_eq!(fs::read(home.join(HEARD)).unwrap(), heard_of_touches());
    assert_eq!(
        run(&["off", "Stand_in"], &home, &curls).0,
        5,
        "it starts none"
    );
    let curls = macos_curls();

    assert_eq!(run(&["off", "Stand_in"], &home, &curls).0, 0);
    assert!(emulator.child.wait().unwrap().success());
    assert_eq!(run(&["off", "Stand_in"], &home, &curls).0, 3);
}

#[test]
fn a_text_to_paste_comes_whole_to_the_emulator() {
    let emulator = Emulator::new("pastes");
    let (home, curls) = (&emulator.home, macos_curls());
    assert_eq!(run(&["up", "Stand_in"], home, &curls).0, 0);
    let text = "日本語 @file \"quoted\" 'and' $HOME\nüber zwei Zeilen";
    let mut out = Vec::new();
    let io = (text.as_bytes(), &mut out);
    let args = ["paste", "Stand_in"];
    assert_eq!(short_run(&args, home, &curls, Times::default(), io), 0);
    assert!(out.is_empty(), "it says nothing");
    let len = u8::try_from(text.len()).unwrap();
    let message = [&[10, len][..], text.as_bytes()].concat();
    let framed = [&[0, 0, 0, 0, len + 2][..], &message].concat();
    assert_eq!(fs::read(home.join(HEARD)).unwrap(), framed);
}

#[test]
fn a_wrong_token_is_refused_by_the_stand_in() {
    let mut emulator = Emulator::new("refuses");
    let home = &emulator.home;
    let curls = macos_curls();
    assert_eq!(run(&["up", "Stand_in"], home, &curls).0, 0);
    let file = home
        .join(RUNNING)
        .join(format!("pid_{}.ini", emulator.child.id()));
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace(TOKEN, "another")).unwrap();
    let refused = run(&["off", "Stand_in"], home, &curls).0;
    assert_eq!(refused, 5, "the refusal did not arrive as one");
    assert!(emulator.child.try_wait().unwrap().is_none(), "it runs on");
}

/// What another program keeps of each call, before what the caller says.
const CALLED: &[u8] = b"called;";

/// Another program at a port of 127.0.0.1, which keeps what comes to it.
struct Stranger {
    port: u16,
    heard: Arc<Mutex<Vec<u8>>>,
}

impl Stranger {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = Arc::<Mutex<Vec<u8>>>::default();
        let keeps = heard.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (mut stream, mut some) = (stream.unwrap(), [0; 4096]);
                keeps.lock().unwrap().extend(CALLED);
                while let Ok(len @ 1..) = stream.read(&mut some) {
                    keeps.lock().unwrap().extend(&some[..len]);
                }
            }
        });
        Self { port, heard }
    }

    /// It heard nothing of `what` since the last time. A call of the test's own shows that it listens.
    fn heard_nothing_of(&self, what: &str) {
        let own = "the test's own";
        let mut calls = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        calls.write_all(own.as_bytes()).unwrap();
        drop(calls);
        let until = Instant::now() + LONG;
        loop {
            let mut heard = self.heard.lock().unwrap();
            if heard.ends_with(own.as_bytes()) {
                let before = heard.len() - own.len() - CALLED.len();
                assert_eq!(before, 0, "another program heard so many bytes of {what}");
                return heard.clear();
            }
            drop(heard);
            assert!(Instant::now() < until, "it does not listen");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// What oso is told first of the pictures.
fn shows(home: &Path, curls: &Curls) -> Told {
    let (ours, theirs) = ControlStream::pair().unwrap();
    let (home, curls) = (home.to_owned(), curls.clone());
    let helper = std::thread::spawn(move || {
        let channel = Channel::new(theirs).unwrap();
        show(channel, "Stand_in", &home, &curls, true)
    });
    let oso = Channel::new(ours).unwrap();
    let until = Instant::now() + LONG;
    let told = loop {
        match oso.told(Some(until)).unwrap() {
            Told::Hello { .. } | Told::Hands(false) => {}
            told => break told,
        }
    };
    drop(oso);
    let _ = helper.join().unwrap();
    told
}

/// `up`, `off` and the pictures find no way in to `emulator`, and `stranger` hears nothing of it.
fn hears_nothing(stranger: &Stranger, emulator: &mut Emulator) {
    let (home, curls) = (emulator.home.clone(), macos_curls());
    emulator.wait_for_its_file();
    let up = run_within(Duration::from_secs(5), &["up", "Stand_in"], &home, &curls);
    stranger.heard_nothing_of("`up`");
    let off = run(&["off", "Stand_in"], &home, &curls);
    stranger.heard_nothing_of("`off`");
    let shows = shows(&home, &curls);
    stranger.heard_nothing_of("the pictures");
    assert_eq!((up.0, off.0), (6, 6));
    let Told::Failed(why) = shows else {
        panic!("{shows:?}")
    };
    assert!(
        why.as_str().contains("the emulator's port"),
        "{}",
        why.as_str()
    );
    assert!(emulator.child.try_wait().unwrap().is_none(), "it runs on");
}

#[test]
fn a_program_that_has_the_port_first_hears_nothing() {
    let stranger = Stranger::new();
    let place = format!("[::1]:{}", stranger.port);
    let mut emulator = Emulator::at("elsewhere", &[(PLACE, &place)]);
    hears_nothing(&stranger, &mut emulator);
}

#[test]
fn a_program_at_the_port_of_an_emulator_that_does_not_listen_hears_nothing() {
    let stranger = Stranger::new();
    let port = stranger.port.to_string();
    let mut emulator = Emulator::at("nowhere", &[(PLACE, "none"), (PORT, &port)]);
    hears_nothing(&stranger, &mut emulator);
}

#[test]
fn a_helpers_curl_ends_with_it_when_oso_is_gone_and_when_it_is_killed() {
    let emulator = Emulator::new("ends");
    let home = &emulator.home;
    let curls = macos_curls();
    assert_eq!(run(&["up", "Stand_in"], home, &curls).0, 0);
    for killed in [false, true] {
        let (mut helper, oso) = helper_of(home);
        let until = Instant::now() + LONG;
        // Then both of its calls run, for the pictures and for the input.
        let (mut size, mut hands) = (false, false);
        while !(size && hands) {
            match oso.told(Some(until)).unwrap() {
                Told::Size(_) => size = true,
                Told::Hands(takes) => hands = takes,
                _ => {}
            }
        }
        let started = start_time(helper.id()).unwrap().unwrap();
        let children = Carried::new(helper.id(), started).children().unwrap();
        assert_eq!(children.len(), 2, "{children:?}");
        for curl in &children {
            assert_eq!(curl.program().unwrap(), Path::new("/usr/bin/curl"));
        }
        if killed {
            helper.signal_group(Signal::Kill).unwrap();
        } else {
            // As when oso itself is killed: its end closes, and nobody signals.
            drop(oso);
        }
        while children.iter().any(|curl| curl.runs().unwrap()) || !helper.exited().unwrap() {
            assert!(Instant::now() < until, "killed: {killed}");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(helper.wait().unwrap().success(), !killed);
    }
}
