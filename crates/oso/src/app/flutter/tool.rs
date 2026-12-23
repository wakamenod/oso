//! Starting the Flutter SDK's own `flutter` (ADR 0343, Safety): the one place that does, with the
//! variables it gets.
//!
//! Must not depend on: the editor, or what the program is started for.

use std::ffi::OsString;
use std::path::Path;

use oso_platform::process::{self, Child, Sink, Source, Spawn};

use super::find;
use crate::git::TrustedRoot;

/// The variables a program of the SDK gets on top of the base set (ADR 0343, Safety).
const VARIABLES: [&str; 13] = [
    "FLUTTER_ROOT",
    "PUB_CACHE",
    "PUB_HOSTED_URL",
    "FLUTTER_STORAGE_BASE_URL",
    "ANDROID_HOME",
    "ANDROID_SDK_ROOT",
    "JAVA_HOME",
    "GRADLE_USER_HOME",
    "CHROME_EXECUTABLE",
    "DEVELOPER_DIR",
    "GEM_HOME",
    "GEM_PATH",
    "SSH_AUTH_SOCK",
];

/// Starts the program `found` with `args` in `cwd`, for the project `trust` stands for, whose trust
/// is checked just before. `env` names the variables it gets on top of [`VARIABLES`]. Its three
/// streams are pipes, and it leads a process group of its own.
///
/// # Errors
///
/// Why it did not start, for a person.
pub(super) fn spawn(
    found: &find::Program,
    args: &[OsString],
    cwd: &Path,
    trust: &TrustedRoot,
    env: &[String],
) -> Result<Child, String> {
    let inherit: Vec<&str> = (VARIABLES.into_iter())
        .chain(env.iter().map(String::as_str))
        .collect();
    // The last thing before the start.
    trust.check()?;
    process::spawn(&Spawn {
        executable: &found.executable,
        args,
        cwd: Some(cwd),
        project: Some(trust.path()),
        inherit: &inherit,
        stdin: Source::Piped,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: true,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: false,
    })
    .map_err(|e| format!("flutter could not be started: {e}"))
}
