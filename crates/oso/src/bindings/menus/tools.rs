//! The menu of runs of a project's builds and tests (ADR 0361), and those of the tools that oso
//! drives once it finds them: jejeje's (ADR 0191) and Flutter's (ADR 0343), hidden until then.
//!
//! Must not depend on: `dispatch`, `app` or winit; menus are data.

use super::{BuiltInMenu, exit, stay};

/// Runs (ADR 0361), on `C-c c`: running a command, and going to its errors.
pub(super) const RUN: BuiltInMenu = BuiltInMenu {
    name: "run",
    title: "Run",
    groups: &[
        (
            "Run",
            &[
                exit("c", "compile", "command\u{2026}"),
                exit("r", "recompile", "again"),
                exit("k", "kill-compilation", "stop"),
                exit("v", "run-show", "show"),
                exit("m", "run-send", "send\u{2026}"),
            ],
        ),
        (
            "Tests",
            &[
                exit("t", "run-test-at-point", "at point"),
                exit("f", "run-test-file", "file"),
                exit("a", "run-test-all", "all"),
                exit("s", "run-on-save-mode", "on save"),
            ],
        ),
        (
            "Errors",
            &[
                exit("n", "next-error", "next"),
                exit("p", "previous-error", "previous"),
                exit("1", "first-error", "first"),
                exit("l", "run-list-errors", "list\u{2026}"),
            ],
        ),
    ],
    describe: None,
};

/// The debugger's (ADR 0371), on `C-c b`: a program's steps, its start and end, and its
/// breakpoints.
pub(super) const DEBUG: BuiltInMenu = BuiltInMenu {
    name: "debug",
    title: "Debug",
    groups: &[
        (
            "Step",
            &[
                stay("n", "debug-next", "next line"),
                stay("s", "debug-step", "into the call"),
                stay("f", "debug-finish", "out of it"),
                stay("c", "debug-continue", "continue"),
                stay("z", "debug-pause", "pause"),
            ],
        ),
        (
            "Calls",
            &[
                exit("v", "debug-show-window", "window"),
                stay("u", "debug-up", "caller"),
                stay("j", "debug-down", "back"),
            ],
        ),
        (
            "Values",
            &[
                exit("e", "debug-look", "look here"),
                exit("x", "debug-work-out", "work out\u{2026}"),
                exit("h", "debug-toggle-line-values", "at lines"),
            ],
        ),
        (
            "Program",
            &[
                exit("d", "debug", "start\u{2026}"),
                exit("D", "debug-in-terminal", "in terminal\u{2026}"),
                exit("t", "debug-test-at-point", "test here"),
                exit("k", "debug-quit", "quit"),
                exit("o", "debug-show-output", "output"),
            ],
        ),
        (
            "Breakpoints",
            &[
                exit("b", "debug-toggle-breakpoint", "toggle here"),
                exit("i", "debug-set-condition", "only if\u{2026}"),
                exit("p", "debug-stop-at", "stop at\u{2026}"),
                exit("l", "debug-list-breakpoints", "list"),
            ],
        ),
    ],
    describe: None,
};

/// The debugger's menu as one line, while one steps.
pub(super) const DEBUG_STRIP: &[(&str, &str)] = &[
    ("n", "next"),
    ("s", "into"),
    ("f", "out"),
    ("c", "continue"),
    ("z", "pause"),
    ("k", "quit"),
];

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
                exit("s", "flutter-toggle-reload-on-save", "reload on save"),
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
