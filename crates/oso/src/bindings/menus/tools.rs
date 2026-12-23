//! The menus of the tools that oso drives once it finds them: jejeje's (ADR 0191) and Flutter's
//! (ADR 0343). Until then they are hidden.
//!
//! Must not depend on: `dispatch`, `app` or winit; menus are data.

use super::{BuiltInMenu, exit};

/// jejeje's (ADR 0191), on `C-c j` once `je` is found: preparing a contest, the test, the
/// contest's info, the problem's page, filling its submit page, the template and the version.
pub(super) const JEJEJE: BuiltInMenu = BuiltInMenu {
    name: "jejeje",
    title: "jejeje",
    groups: &[
        (
            "Problem",
            &[
                exit("p", "jejeje-prepare", "prepare"),
                exit("t", "jejeje-test", "test"),
                exit("i", "jejeje-info", "info"),
                exit("w", "jejeje-browse-problem", "problem's page"),
                exit("s", "jejeje-submit", "submit"),
            ],
        ),
        (
            "je",
            &[
                exit("T", "jejeje-template", "template"),
                exit("V", "jejeje-version", "version"),
            ],
        ),
    ],
    describe: None,
};

/// Flutter's (ADR 0343), on `C-c f` once a package was visited in a trusted project: its app run,
/// reloaded and ended, and what it needs.
pub(super) const FLUTTER: BuiltInMenu = BuiltInMenu {
    name: "flutter",
    title: "Flutter",
    groups: &[
        (
            "App",
            &[
                exit("f", "flutter-run", "run"),
                exit("r", "flutter-hot-reload", "reload"),
                exit("R", "flutter-hot-restart", "restart"),
                exit("k", "flutter-quit", "quit"),
                exit("l", "flutter-show-log", "log"),
            ],
        ),
        (
            "Package",
            &[
                exit("d", "flutter-select-device", "device"),
                exit("g", "flutter-pub-get", "pub get"),
            ],
        ),
    ],
    describe: None,
};
