//! The six calls of `xcrun simctl` (ADR 0357), on the devices' thread: the list, a boot, the wait
//! for it, a still, a shutdown and a text for a pasteboard (step 4), and the one of `xcrun
//! devicectl` (step 3), which turns a device. Each has a limit, after which its own child ends.
//!
//! Must not depend on: the editor or the UI thread, which only stops a call or ends its group.
//!
//! - Every call but the list names its device by its UDID, which is a UUID by its type. `booted`
//!   is never said, as it can mean another device.
//! - A text for a pasteboard goes in on standard input, never as an argument, and nothing that call
//!   writes is kept or said: it could be the text.
//! - The boot is the system's simulator service's: a wait that ends leaves it going on.
//! - **Nothing here makes or deletes a device.** `own_set` does, in a set of oso's own alone.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use oso_platform::process::{self, Child, Executable, Sink, Source, Spawn};
use serde_json::Value;

use super::which::{self, DeviceId, Way};
use crate::git::{Ender, Long, Next, printable};

pub(in crate::app) use super::which::{Power, Udid};

pub(in crate::app) mod own_set;

/// The program, by its path: it finds the tools of the Xcode chosen.
const PROGRAM: &str = "/usr/bin/xcrun";
/// The variable it gets on top of the base set: which Xcode is used.
const VARIABLES: [&str; 1] = ["DEVELOPER_DIR"];
/// How long a list, a still and a shutdown have.
const LIMIT: Duration = Duration::from_secs(10);
/// How long a boot is waited for: a device's first takes most of a minute.
const BOOT_LIMIT: Duration = Duration::from_secs(180);
/// How often a call that says nothing is looked at.
const POLL: Duration = Duration::from_millis(20);
/// What a text for a pasteboard is read as.
const UTF8: (&str, &str) = ("LC_ALL", "en_US.UTF-8");
/// The most bytes read of a list.
const MAX_LIST: usize = 4 * 1024 * 1024;
/// The most bytes kept of what another call says.
const MAX_WORDS: usize = 64 * 1024;
/// The most devices taken from a list.
const MAX_DEVICES: usize = 1000;
/// The most characters shown of a name, and of why a call failed.
const MAX_NAME: usize = 60;
const MAX_WHY: usize = 200;
/// What a system's identifier begins with.
const RUNTIME: &str = "com.apple.CoreSimulator.SimRuntime.";

/// A simulator of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct Device {
    pub(in crate::app) udid: Udid,
    /// Its name and its system, `iOS 26.5`, cleaned.
    pub(in crate::app) name: String,
    pub(in crate::app) system: String,
    pub(in crate::app) power: Power,
}

impl From<Device> for which::Device {
    fn from(device: Device) -> Self {
        Self {
            id: DeviceId::Simulator(device.udid),
            name: device.name,
            system: device.system,
            power: device.power,
        }
    }
}

/// Why a call did not do what it was asked.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::app) enum Failed {
    /// Why nothing ran.
    NotStarted(String),
    /// The person or oso's exit stopped it.
    Stopped,
    TimedOut(Duration),
    /// It ended with an error: what it said, cleaned and cut.
    Said(String),
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotStarted(why) => write!(f, "xcrun could not be started: {why}"),
            Self::Stopped => f.write_str("stopped"),
            Self::TimedOut(limit) => write!(f, "xcrun took over {} s", limit.as_secs()),
            Self::Said(why) => f.write_str(why),
        }
    }
}

/// How the UI thread ends the call that runs.
#[derive(Default)]
pub(in crate::app) struct Handle {
    stopped: AtomicBool,
    /// oso's exit ended it.
    ended: AtomicBool,
    ender: Mutex<Option<Ender>>,
}

impl Handle {
    /// Stops it: `SIGTERM` to its group, then `SIGKILL`.
    pub(in crate::app) fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    /// Ends its group at oso's exit, waiting for nothing.
    pub(in crate::app) fn end(&self) {
        self.ended.store(true, Ordering::SeqCst);
        self.stop();
        let ender = self.ender.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(ender) = &*ender {
            ender.end();
        }
    }

    pub(in crate::app) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Whether a call that `goes_on` though it is stopped, or another, is to end.
    fn ends(&self, goes_on: bool) -> bool {
        if goes_on {
            self.ended.load(Ordering::SeqCst)
        } else {
            self.stopped()
        }
    }

    fn runs(&self, ender: Option<Ender>) {
        *(self.ender.lock()).unwrap_or_else(PoisonError::into_inner) = ender;
    }
}

/// What a still is written as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// To show: small and quick.
    Jpeg,
    /// To save.
    Png,
}

/// `xcrun simctl`, as each call starts it.
#[derive(Clone, Debug)]
pub(in crate::app) struct Simctl {
    program: Executable,
    /// Its first argument, `simctl`; a test's is a script of its own.
    first: OsString,
    /// The same for a turn, `devicectl`.
    turns: OsString,
    /// The folder of a device set of oso's own, which every call then names. None for the person's.
    set: Option<PathBuf>,
    limit: Duration,
    boot_limit: Duration,
}

/// A dev build's end-to-end flow's stand-in for `xcrun`, at the path `OSO_DEV_SIMCTL` names.
#[cfg(feature = "dev")]
fn dev_program() -> Option<std::path::PathBuf> {
    std::env::var_os("OSO_DEV_SIMCTL").map(Into::into)
}

#[cfg(not(feature = "dev"))]
fn dev_program() -> Option<std::path::PathBuf> {
    None
}

impl Simctl {
    /// # Errors
    ///
    /// That `xcrun` is not there.
    pub(in crate::app) fn find() -> Result<Self, Failed> {
        let program = dev_program().unwrap_or_else(|| PROGRAM.into());
        let program =
            Executable::absolute(program).map_err(|e| Failed::NotStarted(e.to_string()))?;
        Ok(Self {
            program,
            first: "simctl".into(),
            turns: "devicectl".into(),
            set: None,
            limit: LIMIT,
            boot_limit: BOOT_LIMIT,
        })
    }

    /// A test's: `/bin/sh` runs `script`, and each call has `limit`.
    #[cfg(test)]
    pub(in crate::app) fn fake(script: &Path, limit: Duration) -> Self {
        Self {
            program: Executable::absolute("/bin/sh").expect("every Mac has a shell"),
            first: script.into(),
            turns: script.into(),
            set: None,
            limit,
            boot_limit: limit,
        }
    }

    /// The simulators whose system is installed.
    pub(super) fn list(&self, handle: &Handle) -> Result<Vec<Device>, Failed> {
        let args = ["list", "-j", "devices", "available"].map(OsString::from);
        // Its errors apart, so that no warning lands in the middle of the list.
        let call = Call {
            stderr: Sink::Null,
            ..Call::new(args.to_vec())
        };
        let bounds = (self.limit, Some(MAX_LIST));
        let (status, wrote) = self.run(call, bounds, (handle, &mut || {}))?;
        if !status {
            return Err(Failed::Said(
                "simctl gave no list. Is Xcode installed? `xcrun simctl list` in a terminal says why"
                    .into(),
            ));
        }
        parse(&wrote).ok_or_else(|| Failed::Said("simctl's list could not be read".into()))
    }

    /// Asks for `udid` to be turned on, which goes on after this returns.
    pub(super) fn boot(&self, udid: &Udid, handle: &Handle) -> Result<(), Failed> {
        self.act(&["boot", udid.as_str()], self.limit, handle)
    }

    /// [`Self::boot`], for a `handle` that stops the wait alone: only the limit and oso's exit end
    /// this call.
    pub(super) fn boot_whole(&self, udid: &Udid, handle: &Handle) -> Result<(), Failed> {
        let call = Call {
            goes_on: true,
            ..Call::new(["boot", udid.as_str()].map(OsString::from).to_vec())
        };
        let bounds = (self.limit, Some(MAX_WORDS));
        judge(self.run(call, bounds, (handle, &mut || {}))?)
    }

    /// Waits until `udid` is on, doing `meanwhile` again and again, which may call the others.
    pub(super) fn wait_for_boot(
        &self,
        udid: &Udid,
        handle: &Handle,
        meanwhile: &mut dyn FnMut(),
    ) -> Result<(), Failed> {
        let args = ["bootstatus", udid.as_str()].map(OsString::from);
        let bounds = (self.boot_limit, Some(MAX_WORDS));
        judge(self.run(Call::new(args.to_vec()), bounds, (handle, meanwhile))?)
    }

    pub(super) fn shut_down(&self, udid: &Udid, handle: &Handle) -> Result<(), Failed> {
        self.act(&["shutdown", udid.as_str()], self.limit, handle)
    }

    /// Turns `udid`, as a person turns a phone in the hand. An app turns with it if it can.
    pub(super) fn turn(&self, udid: &Udid, way: Way, handle: &Handle) -> Result<(), Failed> {
        let way = match way {
            Way::Upright => "portrait",
            Way::Sideways => "landscapeLeft",
        };
        let devicectl = Self {
            first: self.turns.clone(),
            ..self.clone()
        };
        let args = [
            "device",
            "orientation",
            "set",
            "--device",
            udid.as_str(),
            way,
        ];
        devicectl.act(&args, self.limit, handle)
    }

    /// Starts `udid`'s shutdown and lets it go on by itself, as oso exits: nothing waits for it,
    /// and nothing it says is read.
    pub(super) fn shut_down_alone(&self, udid: &Udid) -> Result<(), Failed> {
        let args = ["shutdown", udid.as_str()].map(OsString::from);
        let call = Call {
            stderr: Sink::Null,
            ..Call::new(args.to_vec())
        };
        self.spawn(&call, Sink::Null).map(drop)
    }

    /// Writes what `udid` shows over the file at `into`.
    pub(super) fn still(
        &self,
        udid: &Udid,
        kind: Kind,
        into: &Path,
        handle: &Handle,
    ) -> Result<(), Failed> {
        let kind: &[&str] = match kind {
            // Its corners black, as the frame around it is.
            Kind::Jpeg => &["--type=jpeg", "--mask=black"],
            Kind::Png => &["--type=png"],
        };
        let mut args: Vec<OsString> = (["io", udid.as_str(), "screenshot"].iter())
            .chain(kind)
            .map(OsString::from)
            .collect();
        args.push(into.into());
        self.act_with(args, self.limit, handle)
    }

    /// Puts `text` on `udid`'s pasteboard. Why it did not is said in oso's words alone.
    pub(super) fn copy(
        &self,
        udid: &Udid,
        text: String,
        handle: &Handle,
    ) -> Result<(), &'static str> {
        let call = Call {
            input: Some(text.into_bytes()),
            ..Call::new(["pbcopy", udid.as_str()].map(OsString::from).to_vec())
        };
        match self.run(call, (self.limit, None), (handle, &mut || {})) {
            Ok((true, _)) => Ok(()),
            Err(Failed::NotStarted(_)) => Err("xcrun could not be started"),
            Err(Failed::Stopped) => Err("it was stopped"),
            Err(Failed::TimedOut(_)) => Err("xcrun took too long"),
            Ok((false, _)) | Err(Failed::Said(_)) => Err("simctl failed"),
        }
    }

    fn act(&self, args: &[&str], limit: Duration, handle: &Handle) -> Result<(), Failed> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        self.act_with(args, limit, handle)
    }

    fn act_with(
        &self,
        args: Vec<OsString>,
        limit: Duration,
        handle: &Handle,
    ) -> Result<(), Failed> {
        let bounds = (limit, Some(MAX_WORDS));
        judge(self.run(Call::new(args), bounds, (handle, &mut || {}))?)
    }

    /// Runs one call to its end: whether it did well, and the first bytes it wrote. One that
    /// writes over `most` bytes is ended; with no `most` they are dropped unread. `meanwhile` is
    /// done while it says nothing.
    fn run(
        &self,
        call: Call,
        (limit, most): (Duration, Option<usize>),
        (handle, meanwhile): (&Handle, &mut dyn FnMut()),
    ) -> Result<(bool, Vec<u8>), Failed> {
        let goes_on = call.goes_on;
        if handle.ends(goes_on) {
            return Err(Failed::Stopped);
        }
        let mut long = self.start(call)?;
        handle.runs(Some(long.ender()));
        let begun = Instant::now();
        let (mut wrote, mut late, mut over) = (Vec::new(), false, false);
        let status = loop {
            if handle.ends(goes_on) {
                long.stop();
            } else if begun.elapsed() >= limit {
                late = true;
                long.stop();
            }
            match long.next(POLL) {
                Ok(Next::Out(piece)) => {
                    let Some(most) = most else {
                        continue;
                    };
                    let room = most.saturating_sub(wrote.len());
                    if piece.len() > room {
                        over = true;
                        long.stop();
                    }
                    wrote.extend_from_slice(&piece[..room.min(piece.len())]);
                }
                Ok(Next::Quiet) => meanwhile(),
                Ok(Next::Ended(status)) => break Ok(status),
                Err(e) => break Err(e.to_string()),
            }
        };
        // Reaped: its number may be another's by now.
        handle.runs(None);
        match status {
            _ if late => Err(Failed::TimedOut(limit)),
            _ if over => Err(Failed::Said("xcrun wrote more than oso reads".into())),
            _ if long.stopped() => Err(Failed::Stopped),
            Err(why) => Err(Failed::Said(why)),
            Ok(status) => Ok((status.success(), wrote)),
        }
    }

    fn start(&self, mut call: Call) -> Result<Long, Failed> {
        let child = self.spawn(&call, Sink::Piped)?;
        Long::adopt(child, call.input.take()).map_err(|e| Failed::NotStarted(e.to_string()))
    }

    /// Starts the tool for `call`, with no shell, in a process group of its own and at the root.
    fn spawn(&self, call: &Call, stdout: Sink) -> Result<Child, Failed> {
        let set = (self.set.iter()).flat_map(|set| ["--set".into(), set.clone().into_os_string()]);
        let args: Vec<OsString> = std::iter::once(self.first.clone())
            .chain(set)
            .chain(call.args.iter().cloned())
            .collect();
        let text = [(UTF8.0, OsStr::new(UTF8.1))];
        process::spawn(&Spawn {
            executable: &self.program,
            args: &args,
            cwd: Some(Path::new("/")),
            project: None,
            inherit: &VARIABLES,
            stdin: match call.input {
                Some(_) => Source::Piped,
                None => Source::Closed,
            },
            stdout,
            stderr: call.stderr,
            own_process_group: true,
            own_session: false,
            set: match call.input {
                Some(_) => &text,
                None => &[],
            },
            terminal: None,
            pass_fd: None,
            args_logged: false,
        })
        .map_err(|e| Failed::NotStarted(e.to_string()))
    }
}

/// A call of the tool.
struct Call {
    args: Vec<OsString>,
    stderr: Sink,
    /// The text it reads on its standard input, if it reads any.
    input: Option<Vec<u8>>,
    /// Whether it goes on once its handle is stopped, until oso's exit.
    goes_on: bool,
}

impl Call {
    /// One that reads nothing, and whose errors join what it writes.
    fn new(args: Vec<OsString>) -> Self {
        Self {
            args,
            stderr: Sink::Stdout,
            input: None,
            goes_on: false,
        }
    }
}

/// What a call that ended came to: its last line says why it failed; those before it, in what.
fn judge((done, wrote): (bool, Vec<u8>)) -> Result<(), Failed> {
    if done {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&wrote);
    let why = (said.lines().rev().map(str::trim)).find(|line| !line.is_empty());
    Err(Failed::Said(why.map_or_else(
        || "xcrun failed and did not say why".into(),
        |why| printable(why, MAX_WHY),
    )))
}

/// The devices of `simctl list -j devices`: those on first, then by system, the newest first,
/// and name. One with no name, or an identifier that is no UUID, is left out.
fn parse(list: &[u8]) -> Option<Vec<Device>> {
    let all = parse_all(list)?.into_iter();
    Some((all.filter_map(|(device, usable)| usable.then_some(device))).collect())
}

/// The same with those whose system is gone, and whether each can be used.
fn parse_all(list: &[u8]) -> Option<Vec<(Device, bool)>> {
    let list: Value = serde_json::from_slice(list).ok()?;
    let mut devices = Vec::new();
    for (runtime, of) in list.get("devices")?.as_object()? {
        let system = system(runtime);
        for device in of.as_array().into_iter().flatten() {
            let text = |key: &str| device.get(key).and_then(Value::as_str);
            let (Some(udid), Some(name)) = (text("udid").and_then(Udid::parse), text("name"))
            else {
                continue;
            };
            let usable = device.get("isAvailable").and_then(Value::as_bool) != Some(false);
            let power = match text("state") {
                Some("Booted") => Power::On,
                Some("Booting") => Power::Booting,
                _ => Power::Off,
            };
            let device = Device {
                udid,
                name: printable(name, MAX_NAME),
                system: system.clone(),
                power,
            };
            devices.push((device, usable));
        }
    }
    devices.sort_by(|(a, _), (b, _)| {
        let key = |device: &Device| (device.power != Power::On, version(&device.system));
        let ((a_off, a_version), (b_off, b_version)) = (key(a), key(b));
        (a_off, b_version, &a.name, &a.udid).cmp(&(b_off, a_version, &b.name, &b.udid))
    });
    devices.truncate(MAX_DEVICES);
    Some(devices)
}

/// `iOS 26.5` of `com.apple.CoreSimulator.SimRuntime.iOS-26-5`; another identifier, cleaned.
fn system(runtime: &str) -> String {
    let short = runtime.strip_prefix(RUNTIME).unwrap_or(runtime);
    let said = match short.split_once('-') {
        Some((name, version)) => format!("{name} {}", version.replace('-', ".")),
        None => short.to_owned(),
    };
    printable(&said, MAX_NAME)
}

/// The numbers of a system's version, to put 26.10 after 26.5.
fn version(system: &str) -> Vec<u32> {
    let version = system.rsplit(' ').next().unwrap_or_default();
    (version.split('.')).map_while(|n| n.parse().ok()).collect()
}

#[cfg(test)]
mod tests;
