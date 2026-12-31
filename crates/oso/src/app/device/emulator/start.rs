//! The start of an emulator without a window (ADR 0380), in a session of its own, so that it outlives oso.
//!
//! Must not depend on: a project, or what is typed: an ID is the only thing that varies but the port.
//!
//! - **The port is never opened without the token:** one function makes the arguments, and a test holds it.
//! - It is chosen at random, as oso has no network code that could ask for a free one. If it is taken, the
//!   emulator opens its interface at another address, or not at all, and the wait for it says so.
//! - What it writes goes nowhere: a pipe would close with oso, and its next line could end it.

use std::ffi::{OsStr, OsString};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io;
use std::ops::Range;
use std::path::Path;

use oso_platform::process::{Child, Sink, Source, Spawn, spawn};

use super::sdk::Sdk;
use crate::app::device::which::AvdId;

/// The ports one is taken of: above those that programs like to have, below those that the system gives.
pub(super) const PORTS: Range<u16> = 20_000..30_000;

/// The variables it gets on top of the base set, as far as oso has them: where its devices are.
pub(super) const VARIABLES: [&str; 3] = [
    "ANDROID_AVD_HOME",
    "ANDROID_USER_HOME",
    "ANDROID_EMULATOR_HOME",
];

/// A port at random.
pub(super) fn port() -> u16 {
    let number = RandomState::new().build_hasher().finish() % PORTS.len() as u64;
    PORTS.start + u16::try_from(number).unwrap_or_default()
}

/// What the emulator is started with: always the token with the port.
pub(super) fn arguments(id: &AvdId, port: u16) -> Vec<OsString> {
    let port = port.to_string();
    [
        "-avd",
        id.as_str(),
        "-no-window",
        "-grpc",
        &port,
        "-grpc-use-token",
    ]
    .map(OsString::from)
    .to_vec()
}

/// A run of the emulator with `args`. The one that starts a device leaves oso.
pub(super) fn run(sdk: &Sdk, args: &[OsString], leaves: bool) -> io::Result<Child> {
    let set: [(&str, &OsStr); 1] = [("ANDROID_HOME", sdk.directory.as_os_str())];
    spawn(&Spawn {
        executable: &sdk.emulator,
        args,
        cwd: Some(Path::new("/")),
        project: None,
        inherit: &VARIABLES,
        stdin: Source::Closed,
        stdout: if leaves { Sink::Null } else { Sink::Piped },
        stderr: Sink::Null,
        own_process_group: !leaves,
        own_session: leaves,
        set: &set,
        terminal: None,
        pass_fd: None,
        args_logged: false,
    })
}
