//! Tests of the emulators on the devices' thread, against two scripts of the test's own: one in the place of
//! the SDK's emulator, and one in the place of the device helper.
//!
//! Must not depend on: an SDK, a real emulator or the helper itself.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use super::super::simctl::Simctl;
use super::super::which::Way;
use super::super::worker::{Asked, Job, Told, Whose, Worker};
use super::*;

const LONG: Duration = Duration::from_secs(60);

/// It notes its words and lists the devices in the file `ids`. A start does what the file `starts` says, or
/// runs until there is a file `over`.
const EMULATOR: &str = r#"#!/bin/sh
[ "$1" = first ] && exit 0
at=${0%/sdk/*}
echo "$*" >> "$at/emulator-calls"
[ "$1" = -list-avds ] && { cat "$at/ids"; exit 0; }
echo "$ANDROID_HOME" > "$at/android-home"
[ -f "$at/starts" ] && . "$at/starts"
while [ ! -f "$at/over" ]; do sleep 0.05; done
"#;

/// It lists the devices in the file `running`, and does for the rest what the file of that name says.
const HELPER: &str = r#"#!/bin/sh
[ "$1" = first ] && exit 0
at=${0%/*}
echo "$*" >> "$at/helper-calls"
case $2 in
  list) cat "$at/running" ;;
  *) . "$at/$2" ;;
esac
"#;

struct Fake {
    dir: PathBuf,
    worker: Option<Worker>,
    told: Receiver<Told>,
}

/// It is started once here: on a busy Mac the first start of a new program may take longer than the 10 s that
/// oso gives it.
fn script(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    let mut first = spawn(&Spawn {
        executable: &Executable::absolute(path).unwrap(),
        args: &["first".into()],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: false,
    })
    .unwrap();
    assert!(first.wait().unwrap().success());
}

impl Fake {
    fn new(name: &str) -> Self {
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-emulators-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        script(&dir.join("sdk/emulator/emulator"), EMULATOR);
        script(&dir.join("helper"), HELPER);
        fs::write(dir.join("ids"), "Pixel_9\n").unwrap();
        for (file, does) in [("running", ""), ("up", "exit 0"), ("off", "exit 0")] {
            fs::write(dir.join(file), does).unwrap();
        }
        // No simulator is there.
        fs::write(dir.join("simctl"), "echo '{\"devices\":{}}'").unwrap();
        let (worker, told) = worker(&dir);
        let mut fake = Self {
            dir,
            worker: Some(worker),
            told,
        };
        assert_eq!(fake.listed().unwrap().len(), 1);
        fake
    }

    /// Another oso takes over.
    fn restarts(&mut self) {
        self.worker.take().unwrap().leave();
        let (worker, told) = worker(&self.dir);
        (self.worker, self.told) = (Some(worker), told);
    }

    fn does(&self, file: &str, script: &str) {
        fs::write(self.dir.join(file), script).unwrap();
    }

    fn send(&mut self, job: Job) -> Arc<Handle> {
        self.worker.as_mut().unwrap().send(job)
    }

    fn told(&self) -> Told {
        self.told.recv_timeout(LONG).unwrap()
    }

    fn listed(&mut self) -> Result<Vec<Device>, String> {
        self.send(Job::List(Asked::All(Whose::Pane, None)));
        match self.told() {
            Told::Listed {
                simulators: Some(Ok(simulators)),
                emulators: Some(emulators),
                ..
            } if simulators.is_empty() => emulators,
            other => panic!("{other:?}"),
        }
    }

    /// Boots the device, which oso starts: its process.
    fn started(&mut self) -> (Arc<Handle>, Carried) {
        let handle = self.send(Job::Boot(pixel()));
        match self.told() {
            Told::TurnedOn(id, Some(process)) if id == pixel() => (handle, process),
            other => panic!("{other:?}"),
        }
    }

    fn up(&self) -> Result<bool, String> {
        match self.told() {
            Told::Up(id, up) if id == pixel() => up,
            other => panic!("{other:?}"),
        }
    }

    fn down(&mut self) -> Result<(), String> {
        self.down_of(None)
    }

    fn down_of(&mut self, process: Option<Carried>) -> Result<(), String> {
        self.send(Job::ShutDown(pixel(), process));
        match self.told() {
            Told::Down(id, down) if id == pixel() => down,
            other => panic!("{other:?}"),
        }
    }

    fn turned(&mut self) -> Result<(), String> {
        // Which way oso would turn a simulator says nothing here.
        self.send(Job::Turn(pixel(), Way::Upright));
        match self.told() {
            Told::Turned(id, turned) if id == pixel() => turned,
            other => panic!("{other:?}"),
        }
    }

    fn starts(&self) -> usize {
        let calls = fs::read_to_string(self.dir.join("emulator-calls")).unwrap();
        calls
            .lines()
            .filter(|call| call.starts_with("-avd"))
            .count()
    }

    fn helped(&self) -> String {
        fs::read_to_string(self.dir.join("helper-calls")).unwrap_or_default()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.does("over", "");
        if let Some(worker) = self.worker.take() {
            worker.leave();
        }
        // What still runs looks for `over` a moment longer.
        std::thread::sleep(Duration::from_millis(200));
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn worker(dir: &Path) -> (Worker, Receiver<Told>) {
    let (tell, told) = channel();
    let of = (Simctl::fake(&dir.join("simctl"), LONG), emulators(dir));
    let worker = Worker::start(of, None, move |of| {
        let _ = tell.send(of);
    });
    (worker.unwrap(), told)
}

fn emulators(dir: &Path) -> Emulators {
    let at = dir.to_owned();
    let var = move |name: &str| match name {
        "ANDROID_SDK_ROOT" => Some(at.join("sdk").into()),
        "ANDROID_USER_HOME" => Some(at.join("user").into()),
        _ => None,
    };
    let places = Places {
        home: None,
        var: Box::new(var),
    };
    let helper = Executable::absolute(dir.join("helper")).unwrap();
    Emulators::new(Some(helper), places)
}

fn pixel() -> DeviceId {
    DeviceId::Emulator(avd("Pixel_9"))
}

fn avd(id: &str) -> AvdId {
    AvdId::parse(id).unwrap()
}

fn runs_on(process: Carried) {
    assert!(process.runs().unwrap(), "oso ends no emulator");
}

#[test]
fn a_port_never_comes_without_the_token() {
    let mut ports = std::collections::HashSet::new();
    for _ in 0..50 {
        let port = start::port();
        assert!(start::PORTS.contains(&port));
        ports.insert(port);
        let args = start::arguments(&avd("Pixel_9"), port);
        let port = port.to_string();
        let all = [
            "-avd",
            "Pixel_9",
            "-no-window",
            "-grpc",
            &port,
            "-grpc-use-token",
        ];
        assert_eq!(args, all);
    }
    assert!(ports.len() > 1);
}

#[test]
fn the_sdk_is_the_settings_or_the_first_that_has_an_emulator() {
    let dir = std::env::temp_dir().join(format!("oso-sdks-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for sdk in ["root", "home/Library/Android/sdk", "home/own"] {
        script(&dir.join(sdk).join("emulator/emulator"), "#!/bin/sh\n");
    }
    let places = |home: Option<&str>, root: Option<&'static str>| {
        let (home, at) = (home.map(|home| dir.join(home)), dir.clone());
        let var = move |name: &str| match name {
            // It is set, and has no emulator.
            "ANDROID_HOME" => Some(at.join("empty").into()),
            "ANDROID_SDK_ROOT" => root.map(|root| match root {
                "relative" => "root".into(),
                root => at.join(root).into(),
            }),
            _ => None,
        };
        Places {
            home,
            var: Box::new(var),
        }
    };
    let found = |written: Option<&str>, places: &Places| {
        sdk::find(written, places).map(|sdk| sdk.map(|sdk| sdk.directory))
    };
    let usual = Ok(Some(dir.join("home/Library/Android/sdk")));
    let own = Ok(Some(dir.join("home/own")));
    assert_eq!(found(None, &places(Some("home"), None)), usual);
    assert_eq!(found(None, &places(Some("home"), Some("relative"))), usual);
    let root = places(Some("home"), Some("root"));
    assert_eq!(found(None, &root), Ok(Some(dir.join("root"))));
    assert_eq!(found(Some("~/own"), &root), own);
    let wrong = found(Some("~/other"), &root).unwrap_err();
    assert!(wrong.contains("~/other"), "no other is tried: {wrong}");
    assert_eq!(found(None, &places(None, None)), Ok(None));
    // As the program itself looks, here: at nothing of the person's.
    assert_eq!(found(None, &Places::new()), Ok(None));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_list_has_each_devices_own_name_and_whether_it_is_on() {
    let mut fake = Fake::new("list");
    let ids = "INFO    | Storing crashdata in: /tmp/x\nPixel_9\nTablet\n-wipe-data\nOld\nLinked\n";
    fake.does("ids", ids);
    fake.does("running", "Tablet\n");
    let dir = fake.dir.clone();
    let settings = |id: &str| {
        let folder = dir.join(format!("user/avd/{id}.avd"));
        fs::create_dir_all(&folder).unwrap();
        folder.join("config.ini")
    };
    let image = |level: &str| format!("image.sysdir.1=system-images/android-{level}/google/arm/\n");
    let pixel = format!("avd.ini.displayname=Pixel 9\u{7}\n{}", image("36.1"));
    fs::write(settings("Pixel_9"), pixel).unwrap();
    fs::write(settings("Old"), image("31")).unwrap();
    let elsewhere = fake.dir.join("elsewhere");
    fs::write(&elsewhere, "avd.ini.displayname=Secret").unwrap();
    symlink(elsewhere, settings("Linked")).unwrap();
    let listed: Vec<(String, String, Power)> = (fake.listed().unwrap().into_iter())
        .map(|device| (device.name, device.system, device.power))
        .collect();
    let row = |name: &str, system: &str, power| (name.to_owned(), system.to_owned(), power);
    assert_eq!(
        listed,
        [
            row("Pixel 9\\u{7}", "Android 16", Power::Off),
            row("Tablet", "Android", Power::On),
            row("Old", "Android 12", Power::Off),
            row("Linked", "Android", Power::Off),
        ]
    );
    fs::write(settings("Old"), vec![b'a'; 70_000]).unwrap();
    assert_eq!(fake.listed().unwrap()[2].system, "Android", "too large");
}

#[test]
fn a_devices_size_is_plain_digits_that_a_picture_could_have() {
    let mut fake = Fake::new("size");
    let folder = fake.dir.join("user/avd/Pixel_9.avd");
    fs::create_dir_all(&folder).unwrap();
    let mut size = |settings: &str| {
        fs::write(folder.join("config.ini"), settings).unwrap();
        fake.listed().unwrap()[0].size
    };
    let sides =
        |width: &str, height: &str| format!("hw.lcd.width={width}\nhw.lcd.height={height}\n");
    assert_eq!(size(&sides("1080", "2400")), Some((1080, 2400)));
    assert_eq!(size(&sides("2560", "1600")), Some((2560, 1600)), "wide");
    assert_eq!(
        size("hw.lcd.height = 1600\nhw.lcd.width = 4096\n"),
        Some((4096, 1600))
    );
    assert_eq!(size("hw.lcd.width=1080\n"), None, "one alone");
    assert_eq!(size(""), None);
    for no in [
        "",
        "0",
        "4097",
        "99999999999",
        "-1080",
        "+1080",
        "1080px",
        "0x438",
        "١٠٨٠",
    ] {
        assert_eq!(size(&sides(no, "2400")), None, "{no}");
        assert_eq!(size(&sides("1080", no)), None, "{no}");
    }
}

#[test]
fn oso_starts_one_waits_for_it_and_leaves_it_on() {
    let mut fake = Fake::new("start");
    fake.does(
        "up",
        r#"while [ ! -f "$at/is-up" ]; do sleep 0.05; done; exit 0"#,
    );
    let (_, process) = fake.started();
    // The other jobs go on, and a second start of the same is none.
    fake.listed().unwrap();
    fake.send(Job::Boot(pixel()));
    fake.does("is-up", "");
    assert_eq!((fake.up(), fake.up()), (Ok(true), Ok(true)));
    assert_eq!(fake.starts(), 1);
    let home = fs::read_to_string(fake.dir.join("android-home")).unwrap();
    assert_eq!(home.trim(), fake.dir.join("sdk").to_str().unwrap());
    fake.worker.take().unwrap().leave();
    runs_on(process);
}

#[test]
fn one_that_runs_already_is_not_started() {
    let mut fake = Fake::new("runs");
    fake.does("running", "Pixel_9\n");
    fake.send(Job::Boot(pixel()));
    assert_eq!(fake.up(), Ok(true));
    assert_eq!(fake.starts(), 0);
    for runs in [true, false] {
        fake.send(Job::Still(pixel()));
        assert!(matches!(fake.told(), Told::Runs(id, is) if id == pixel() && is == runs));
        fake.does("running", "");
    }
}

#[test]
fn an_early_end_is_told_at_once_with_what_to_do() {
    let mut fake = Fake::new("early");
    fake.does("starts", "exit 1");
    fake.does("up", "exec sleep 60");
    let begun = Instant::now();
    fake.started();
    let why = fake.up().unwrap_err();
    assert!(begun.elapsed() < LONG / 2);
    assert!(why.contains("emulator -avd Pixel_9"), "{why}");
    assert!(why.contains("runs already"), "{why}");
    // It is not tried again by itself, and can be by the person.
    assert_eq!(fake.starts(), 1);
    fake.started();
    assert!(fake.up().is_err());
}

#[test]
fn an_early_end_is_told_also_if_the_wait_takes_a_while_to_stop() {
    let mut fake = Fake::new("slow");
    fake.does("starts", "exit 1");
    // Deaf to the first signal, so it is looked at again and again after it was stopped.
    fake.does("up", "trap '' TERM; while :; do sleep 0.05; done");
    fake.started();
    let why = fake.up().unwrap_err();
    assert!(why.contains("ended by itself"), "{why}");
}

#[test]
fn one_whose_interface_did_not_open_is_told_and_cannot_be_shut_down_here() {
    let mut fake = Fake::new("shut");
    for file in ["up", "off"] {
        fake.does(file, "exit 3");
    }
    let (_, process) = fake.started();
    assert_eq!(fake.up(), Err(NO_WAY_IN.into()));
    assert_eq!(fake.down(), Err(NO_WAY_IN.into()));
    runs_on(process);
    // Once the person ended it, it is off.
    fake.does("over", "");
    let begun = Instant::now();
    while process.runs().unwrap() && begun.elapsed() < LONG {
        // It is reaped as it is looked for.
        let _ = fake.listed();
        if fake.down() == Ok(()) {
            break;
        }
    }
    assert_eq!(fake.down(), Ok(()));
}

#[test]
fn one_that_listens_elsewhere_is_told_whoever_started_it() {
    let mut fake = Fake::new("elsewhere");
    fake.does("running", "Pixel_9");
    for file in ["up", "off"] {
        fake.does(file, "exit 6");
    }
    fake.send(Job::Boot(pixel()));
    assert_eq!(fake.up(), Err(NO_WAY_IN.into()));
    assert_eq!(fake.down(), Err(NO_WAY_IN.into()));
    assert_eq!(fake.starts(), 0);
}

#[test]
fn the_next_oso_does_not_call_one_off_that_runs() {
    let mut fake = Fake::new("next");
    for file in ["up", "off"] {
        fake.does(file, "exit 3");
    }
    let (_, process) = fake.started();
    assert_eq!(fake.up(), Err(NO_WAY_IN.into()));
    fake.restarts();
    assert_eq!(fake.down_of(Some(process)), Err(NO_WAY_IN.into()));
    runs_on(process);
    // Its number is another's now, or oso did not start it.
    let before = process.started() - Duration::from_secs(1);
    let other = Carried::new(process.id(), before);
    assert_eq!(fake.down_of(Some(other)), Ok(()));
    assert_eq!(fake.down(), Ok(()));
}

#[test]
fn a_list_for_flutter_starts_only_what_it_is_of() {
    let mut fake = Fake::new("alone");
    let calls = |fake: &Fake| {
        ["emulator-calls", "helper-calls"].map(|file| fs::read(fake.dir.join(file)).unwrap())
    };
    let before = calls(&fake);
    for (simulators, not_asked) in [(true, "emulators: None"), (false, "simulators: None")] {
        let emulators = (!simulators).then_some(None);
        fake.send(Job::List(Asked::Flutters {
            simulators,
            emulators,
        }));
        let told = format!("{:?}", fake.told());
        assert!(told.contains(not_asked), "{told}");
        assert_eq!(calls(&fake) == before, simulators);
    }
}

#[test]
fn a_wait_that_is_stopped_or_too_long_leaves_the_emulator() {
    let mut fake = Fake::new("stopped");
    fake.does("up", "exec sleep 60");
    let (wait, process) = fake.started();
    wait.stop();
    assert_eq!(fake.up(), Ok(false));
    fake.does("up", "exit 4");
    fake.send(Job::Boot(pixel()));
    assert_eq!(fake.up(), Ok(false));
    fake.does("up", "exit 5");
    fake.send(Job::Boot(pixel()));
    assert!(fake.up().unwrap_err().contains("refuses"));
    assert_eq!(fake.starts(), 1);
    runs_on(process);
}

#[test]
fn a_shutdown_says_whether_it_is_off() {
    let mut fake = Fake::new("off");
    assert_eq!(fake.down(), Ok(()));
    assert!(fake.helped().ends_with("emulator off Pixel_9\n"));
    fake.does("off", "exit 3");
    assert_eq!(fake.down(), Ok(()), "there is none");
    fake.does("off", "exit 4");
    assert!(fake.down().unwrap_err().contains("in time"));
    fake.does("off", "exit 5");
    assert!(fake.down().unwrap_err().contains("refused"));
}

#[test]
fn a_picture_is_saved_as_the_helper_gives_it() {
    let mut fake = Fake::new("save");
    fake.does("still", "printf picture");
    let path = fake.dir.join("saved.png");
    let save = |fake: &mut Fake| {
        fake.send(Job::Save(pixel(), path.clone()));
        match fake.told() {
            Told::Saved(_, saved) => saved,
            other => panic!("{other:?}"),
        }
    };
    save(&mut fake).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "picture");
    assert!(save(&mut fake).is_err(), "never over one");
    fs::remove_file(&path).unwrap();
    fake.does("still", "printf half; exit 5");
    assert!(save(&mut fake).unwrap_err().contains("no picture"));
    assert!(!path.exists());
}

#[test]
fn a_turn_is_the_helpers_and_says_why_not() {
    let mut fake = Fake::new("turn");
    for (does, said) in [
        ("exit 0", Ok(())),
        ("exit 3", Err("the emulator is not on")),
        ("exit 4", Err("its sensor did not follow in time")),
        ("exit 5", Err("the emulator refused")),
        ("exit 6", Err("oso cannot reach it")),
    ] {
        fake.does("turn", does);
        assert_eq!(fake.turned(), said.map_err(str::to_owned));
    }
    let calls = fs::read_to_string(fake.dir.join("helper-calls")).unwrap();
    assert_eq!(calls.matches("emulator turn Pixel_9\n").count(), 5);
}

#[test]
fn a_text_to_paste_is_on_the_helpers_input_alone() {
    let mut fake = Fake::new("paste");
    let text = "qwzxvjq 日本語\n";
    let pastes = |fake: &mut Fake| {
        fake.send(Job::Paste(pixel(), text.to_owned().into()));
        match fake.told() {
            Told::Pasted(id, pasted) if id == pixel() => pasted,
            other => panic!("{other:?}"),
        }
    };
    fake.does("paste", "cat > \"$at/pasted\"");
    assert_eq!(pastes(&mut fake), Ok(()));
    assert_eq!(fs::read_to_string(fake.dir.join("pasted")).unwrap(), text);
    let calls = fs::read_to_string(fake.dir.join("helper-calls")).unwrap();
    assert!(calls.contains("emulator paste Pixel_9\n"), "{calls}");
    assert!(!calls.contains("qwzxvjq"), "{calls}");
    // What a helper that fails says is not said on, though it is the text.
    for (does, why) in [
        ("cat; exit 3", "the emulator is not on"),
        ("cat; exit 5", "the emulator refused"),
        ("cat >&2; exit 6", "oso cannot reach it"),
    ] {
        fake.does("paste", does);
        assert_eq!(pastes(&mut fake), Err(why));
    }
    let job = format!("{:?}", Job::Paste(pixel(), text.to_owned().into()));
    assert!(!job.contains("qwzxvjq"), "{job}");
}
