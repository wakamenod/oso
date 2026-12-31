//! Where the Android SDK is whose emulator oso starts (ADR 0380): where `[device] android-sdk` says, else
//! where the SDK's own variables do, else at its usual place in the home directory.
//!
//! Must not depend on: a project, which never says it.
//!
//! - A setting that leads to no emulator is an error, and no other place is tried then.
//! - No test looks at the usual places or at oso's variables: a real emulator could be there.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use oso_platform::process::Executable;

use crate::config::expand;

/// The variables that name it, in this order.
const VARIABLES: [&str; 2] = ["ANDROID_HOME", "ANDROID_SDK_ROOT"];
/// Where it is on macOS, under the home directory.
const USUAL: &str = "Library/Android/sdk";
/// The emulator in it.
const EMULATOR: &str = "emulator/emulator";

/// Gives the value of a variable of oso's, by its name.
pub(super) type Var = Box<dyn Fn(&str) -> Option<OsString> + Send>;

/// What is asked where the SDK and the devices are.
pub(in crate::app::device) struct Places {
    pub(super) home: Option<PathBuf>,
    pub(super) var: Var,
}

impl Places {
    /// The person's.
    pub(in crate::app::device) fn new() -> Self {
        if let Some(sdk) = stand_in() {
            return Self {
                home: None,
                var: Box::new(move |name| match name {
                    "ANDROID_HOME" => sdk.clone(),
                    "ANDROID_AVD_HOME" => std::env::var_os(name),
                    _ => None,
                }),
            };
        }
        Self {
            home: std::env::home_dir(),
            var: Box::new(|name| std::env::var_os(name)),
        }
    }

    /// An absolute path that the variable `name` holds.
    pub(super) fn path(&self, name: &str) -> Option<PathBuf> {
        let path = PathBuf::from((self.var)(name)?);
        path.is_absolute().then_some(path)
    }
}

/// The SDK of a test, if there is one: no other is looked for then.
#[cfg(test)]
#[expect(
    clippy::unnecessary_wraps,
    clippy::option_option,
    reason = "as a dev build's"
)]
fn stand_in() -> Option<Option<OsString>> {
    Some(None)
}

/// The same of a dev build's end-to-end flow, at the path `OSO_DEV_ANDROID_SDK` names. A flow with a
/// stand-in for `simctl` has none but that.
#[cfg(all(feature = "dev", not(test)))]
#[expect(
    clippy::option_option,
    reason = "a flow may have no SDK, and look for none"
)]
fn stand_in() -> Option<Option<OsString>> {
    let sdk = std::env::var_os("OSO_DEV_ANDROID_SDK");
    (sdk.is_some() || std::env::var_os("OSO_DEV_SIMCTL").is_some()).then_some(sdk)
}

#[cfg(not(any(feature = "dev", test)))]
#[expect(clippy::option_option, reason = "as a dev build's")]
fn stand_in() -> Option<Option<OsString>> {
    None
}

/// An SDK with an emulator.
#[derive(Debug, Clone)]
pub(super) struct Sdk {
    pub(super) directory: PathBuf,
    pub(super) emulator: Executable,
}

impl Sdk {
    fn at(directory: &Path) -> Option<Self> {
        let emulator = Executable::absolute(directory.join(EMULATOR)).ok()?;
        Some(Self {
            directory: directory.to_owned(),
            emulator,
        })
    }
}

/// The SDK that `written`, the setting, or else `places` lead to; `None` if there is none.
///
/// # Errors
///
/// That the setting leads to no emulator.
pub(super) fn find(written: Option<&str>, places: &Places) -> Result<Option<Sdk>, String> {
    if let Some(written) = written {
        let sdk = expand(written, places.home.as_deref()).and_then(|at| Sdk::at(&at));
        return sdk
            .map(Some)
            .ok_or_else(|| format!("[device] android-sdk: there is no {EMULATOR} in {written}"));
    }
    let named = VARIABLES.iter().filter_map(|name| places.path(name));
    let usual = places.home.iter().map(|home| home.join(USUAL));
    Ok(named.chain(usual).find_map(|at| Sdk::at(&at)))
}
