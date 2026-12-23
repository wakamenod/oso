//! What Flutter's tool is started to do (ADR 0343): run a package's app, or get its packages.
//!
//! Must not depend on: processes, threads or the editor.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::app::flutter::daemon::Project;

/// What a run is started with.
pub(in crate::app::flutter) struct Start {
    pub(in crate::app::flutter) project: Project,
    /// The package's directory.
    pub(in crate::app::flutter) directory: PathBuf,
    pub(in crate::app::flutter) what: What,
}

pub(in crate::app::flutter) enum What {
    /// `flutter run` on the device of this id, with what the person gave besides.
    App {
        device: String,
        arguments: Vec<String>,
    },
    /// `flutter pub get`.
    PubGet,
}

impl What {
    pub(super) fn arguments(&self) -> Vec<OsString> {
        let mut words = vec!["--suppress-analytics", "--no-version-check"];
        match self {
            Self::App { device, arguments } => {
                words.extend(["run", "--machine", "-d", device]);
                words.extend(arguments.iter().map(String::as_str));
            }
            Self::PubGet => words.extend(["pub", "get"]),
        }
        words.into_iter().map(OsString::from).collect()
    }

    /// Whether the tool takes requests and writes messages, as `--machine` has it do.
    pub(super) fn talks(&self) -> bool {
        matches!(self, Self::App { .. })
    }
}
