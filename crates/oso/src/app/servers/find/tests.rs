//! Tests of finding a server's program: where it is looked for and in what order, and each
//! check of a program inside the project, on files in a scratch directory.
//!
//! Must not depend on: the editor or a server; these look at files only.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::*;

fn plain(command: &[&str], also: AlsoIn) -> Where {
    Where {
        in_project: Vec::new(),
        when_there: None,
        command: command.iter().map(|word| (*word).to_owned()).collect(),
        also_in: also,
    }
}

#[test]
fn a_missing_program_says_where_it_was_looked_for() {
    let root = env::temp_dir();
    let mut passed = Vec::new();
    let error = program(
        &plain(&["oso-no-such-server"], AlsoIn::Nowhere),
        &root,
        &mut passed,
    )
    .unwrap_err();
    assert_eq!(
        error,
        "oso-no-such-server is not installed (looked on PATH)"
    );
    let error = program(
        &plain(&["oso-no-such-server"], AlsoIn::CargoBin),
        &root,
        &mut passed,
    )
    .unwrap_err();
    assert!(error.starts_with("oso-no-such-server is not installed (looked on PATH and in "));
    let error = program(
        &plain(&["oso-no-such-server"], AlsoIn::GoBin),
        &root,
        &mut passed,
    )
    .unwrap_err();
    assert!(
        error.contains("go") || env::var_os("GOBIN").is_some() || env::var_os("GOPATH").is_some(),
        "{error}"
    );
}

#[test]
fn go_s_bin_is_gobin_then_gopath_then_home() {
    // Absolute paths on this system: a drive starts one on Windows.
    let at = |path: &str| {
        if cfg!(windows) {
            PathBuf::from(format!("C:{path}"))
        } else {
            PathBuf::from(path)
        }
    };
    let home = Some(at("/home/p"));
    assert_eq!(
        go_bin_of(
            Some(at("/opt/gobin").into()),
            Some(env::join_paths([at("/g1"), at("/g2")]).unwrap()),
            home.clone()
        ),
        Some(at("/opt/gobin"))
    );
    let paths: OsString = env::join_paths([at("/g1"), at("/g2")]).unwrap();
    assert_eq!(
        go_bin_of(None, Some(paths), home.clone()),
        Some(at("/g1").join("bin"))
    );
    assert_eq!(
        go_bin_of(
            Some("relative".into()),
            Some("also/relative".into()),
            home.clone()
        ),
        Some(at("/home/p").join("go").join("bin")),
        "relative entries are not taken"
    );
    assert_eq!(go_bin_of(None, None, None), None);
}

#[test]
fn only_an_exe_is_one() {
    for exe in ["C:/ra/rust-analyzer.exe", "C:/ra/RA.EXE", "ra.Exe"] {
        assert!(is_exe(Path::new(exe)), "{exe}");
    }
    for other in [
        "C:/n/tsserver.cmd",
        "C:/n/a.bat",
        "C:/n/a.BAT",
        "C:/n/a",
        "a.exe.cmd",
    ] {
        assert!(!is_exe(Path::new(other)), "{other}");
    }
    assert_eq!(exe("rust-analyzer.EXE"), "rust-analyzer.EXE");
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    /// A fresh project for one test, with `node_modules/.bin`.
    fn project(name: &str) -> PathBuf {
        let dir = fs::canonicalize(env::temp_dir())
            .unwrap()
            .join(format!("oso-find-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("node_modules/.bin")).unwrap();
        dir
    }

    /// A program file at `path`, executable, with `mode`.
    fn program_at(path: &Path, mode: u32) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    /// The built-in entry's shape, with `server` for typescript-language-server and `tsc` for
    /// the compiler, as looked for on `PATH`, which no test may set: `sh` stands in for one
    /// installed there.
    fn typescript_with(server: &'static str, tsc: &str) -> Where {
        Where {
            in_project: vec![InProject {
                program: "tsc",
                args: &["--lsp", "--stdio"],
            }],
            when_there: Some(WhenThere {
                file: "node_modules/typescript/lib/tsserver.js",
                program: server,
                args: &["--stdio"],
                means: "the project's TypeScript is older than 7, whose tsc has no --lsp",
            }),
            command: vec![tsc.into(), "--lsp".into(), "--stdio".into()],
            also_in: AlsoIn::Nowhere,
        }
    }

    fn typescript() -> Where {
        typescript_with("typescript-language-server", "oso-no-such-tsc")
    }

    /// `sh` as `PATH` gives it, standing in for a program installed there.
    fn sh_on_path(root: &Path) -> PathBuf {
        Executable::from_path("sh", Some(root))
            .unwrap()
            .path()
            .to_owned()
    }

    #[test]
    fn the_projects_server_comes_first_when_its_typescript_is_there() {
        let root = project("first");
        let server = root.join("node_modules/typescript-language-server/lib/cli.mjs");
        program_at(&server, 0o755);
        symlink(
            &server,
            root.join("node_modules/.bin/typescript-language-server"),
        )
        .unwrap();
        program_at(&root.join("node_modules/typescript/lib/tsserver.js"), 0o644);
        program_at(&root.join("node_modules/.bin/tsc"), 0o755);
        let mut passed = Vec::new();
        let (found, args) = program(&typescript(), &root, &mut passed).unwrap();
        assert_eq!(found.path(), server, "the link is followed");
        assert_eq!(args, ["--stdio"]);
        assert!(passed.is_empty());

        // Without tsserver.js, a TypeScript 7, the project's tsc.
        fs::remove_file(root.join("node_modules/typescript/lib/tsserver.js")).unwrap();
        let (found, args) = program(&typescript(), &root, &mut passed).unwrap();
        assert_eq!(found.path(), root.join("node_modules/.bin/tsc"));
        assert_eq!(args, ["--lsp", "--stdio"]);
        assert!(passed.is_empty(), "{passed:?}");
        fs::remove_dir_all(root).unwrap();
    }

    /// A TypeScript before 7 (6.0.3's layout: tsserver.js and a tsc that knows no `--lsp`) with
    /// no typescript-language-server of its own gets the one on `PATH`, never a tsc.
    #[test]
    fn a_typescript_before_7_gets_the_server_on_path_never_its_tsc() {
        let root = project("six");
        program_at(&root.join("node_modules/typescript/lib/tsserver.js"), 0o644);
        program_at(&root.join("node_modules/.bin/tsc"), 0o755);
        let mut passed = Vec::new();
        let (found, args) = program(&typescript_with("sh", "sh"), &root, &mut passed).unwrap();
        assert_eq!(found.path(), sh_on_path(&root));
        assert_eq!(args, ["--stdio"], "the server's, not tsc's");
        assert!(
            passed[0].contains("node_modules/.bin/sh is not used: it is not there"),
            "{passed:?}"
        );

        // With none on `PATH` either, no server, and why; tsc is never tried.
        let mut passed = Vec::new();
        let error = program(
            &typescript_with("oso-no-such-server", "sh"),
            &root,
            &mut passed,
        )
        .unwrap_err();
        assert_eq!(
            error,
            "the project's TypeScript is older than 7, whose tsc has no --lsp, and \
             oso-no-such-server is not installed (looked in node_modules/.bin and on PATH)"
        );
        assert!(passed.iter().all(|why| !why.contains("tsc")), "{passed:?}");
        fs::remove_dir_all(root).unwrap();
    }

    /// TypeScript 7, the native compiler, has no tsserver.js: its own tsc runs as the server,
    /// before the one on `PATH`, and typescript-language-server is not looked for.
    #[test]
    fn a_typescript_7_gets_its_own_tsc() {
        let root = project("seven");
        program_at(&root.join("node_modules/typescript/lib/tsc.js"), 0o644);
        program_at(&root.join("node_modules/.bin/tsc"), 0o755);
        program_at(
            &root.join("node_modules/.bin/typescript-language-server"),
            0o755,
        );
        let mut passed = Vec::new();
        let (found, args) = program(&typescript_with("sh", "sh"), &root, &mut passed).unwrap();
        assert_eq!(found.path(), root.join("node_modules/.bin/tsc"));
        assert_eq!(args, ["--lsp", "--stdio"]);
        assert!(passed.is_empty(), "{passed:?}");

        // Without its own tsc, the one on `PATH`.
        fs::remove_file(root.join("node_modules/.bin/tsc")).unwrap();
        let (found, args) = program(&typescript_with("sh", "sh"), &root, &mut passed).unwrap();
        assert_eq!(found.path(), sh_on_path(&root));
        assert_eq!(args, ["--lsp", "--stdio"]);
        fs::remove_dir_all(root).unwrap();
    }

    /// A project with no `node_modules` at all gets `tsc --lsp` on `PATH`, as before.
    #[test]
    fn a_project_without_node_modules_gets_tsc_on_path() {
        let root = project("neither");
        fs::remove_dir_all(root.join("node_modules")).unwrap();
        let mut passed = Vec::new();
        let (found, args) = program(&typescript_with("sh", "sh"), &root, &mut passed).unwrap();
        assert_eq!(found.path(), sh_on_path(&root));
        assert_eq!(args, ["--lsp", "--stdio"]);
        assert!(
            passed
                .iter()
                .all(|why| why.contains("node_modules/.bin/tsc")),
            "{passed:?}"
        );
        let error = program(&typescript(), &root, &mut passed).unwrap_err();
        assert_eq!(error, "oso-no-such-tsc is not installed (looked on PATH)");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_program_that_leads_out_or_that_others_can_change_is_passed_over() {
        let root = project("checks");
        let outside = root
            .parent()
            .unwrap()
            .join(format!("oso-find-outside-{}", std::process::id()));
        program_at(&outside, 0o755);
        symlink(&outside, root.join("node_modules/.bin/tsc")).unwrap();
        let mut passed = Vec::new();
        let error = program(&typescript(), &root, &mut passed).unwrap_err();
        assert!(
            passed
                .iter()
                .any(|why| why.contains("leads outside the project")),
            "{passed:?}"
        );
        assert!(
            error.contains("oso-no-such-tsc is not installed"),
            "{error}"
        );

        fs::remove_file(root.join("node_modules/.bin/tsc")).unwrap();
        program_at(&root.join("node_modules/.bin/tsc"), 0o775);
        let mut passed = Vec::new();
        assert!(program(&typescript(), &root, &mut passed).is_err());
        assert!(
            passed
                .iter()
                .any(|why| why.contains("others can change it")),
            "{passed:?}"
        );

        fs::remove_file(root.join("node_modules/.bin/tsc")).unwrap();
        fs::create_dir(root.join("node_modules/.bin/tsc")).unwrap();
        let mut passed = Vec::new();
        assert!(program(&typescript(), &root, &mut passed).is_err());
        assert!(
            passed.iter().any(|why| why.contains("not a regular file")),
            "{passed:?}"
        );
        fs::remove_dir_all(root).unwrap();
        fs::remove_file(outside).unwrap();
    }

    #[test]
    fn a_directory_others_can_change_on_the_way_is_refused_too() {
        let root = project("way");
        program_at(&root.join("node_modules/.bin/tsc"), 0o755);
        fs::set_permissions(
            root.join("node_modules/.bin"),
            fs::Permissions::from_mode(0o775),
        )
        .unwrap();
        let mut passed = Vec::new();
        assert!(program(&typescript(), &root, &mut passed).is_err());
        assert!(
            passed.iter().any(|why| why.contains("or the way to it")),
            "{passed:?}"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_file_the_projects_server_needs_must_be_the_projects_too() {
        let root = project("needs");
        let server = root.join("node_modules/typescript-language-server/lib/cli.mjs");
        program_at(&server, 0o755);
        symlink(
            &server,
            root.join("node_modules/.bin/typescript-language-server"),
        )
        .unwrap();
        // node_modules/typescript leads to another place than the project.
        let elsewhere = root
            .parent()
            .unwrap()
            .join(format!("oso-find-typescript-{}", std::process::id()));
        program_at(&elsewhere.join("lib/tsserver.js"), 0o644);
        symlink(&elsewhere, root.join("node_modules/typescript")).unwrap();
        // Neither the project's server nor `PATH`'s, which would read it, nor any tsc.
        let mut passed = Vec::new();
        let error = program(&typescript_with("sh", "sh"), &root, &mut passed).unwrap_err();
        assert!(
            error.ends_with("tsserver.js is not used: it leads outside the project"),
            "{error}"
        );
        assert!(passed.is_empty(), "{passed:?}");
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(elsewhere).unwrap();
    }

    #[test]
    fn an_absolute_path_or_a_name_on_path_is_found() {
        let root = env::temp_dir();
        let mut passed = Vec::new();
        let (found, args) = program(
            &plain(&["/bin/sh", "-x"], AlsoIn::Nowhere),
            &root,
            &mut passed,
        )
        .unwrap();
        assert_eq!(found.path(), Path::new("/bin/sh"));
        assert_eq!(args, ["-x"]);
        assert!(program(&plain(&["sh"], AlsoIn::Nowhere), &root, &mut passed).is_ok());
        assert!(
            program(
                &plain(&["/no/such/server"], AlsoIn::Nowhere),
                &root,
                &mut passed
            )
            .is_err()
        );
    }
}

/// bash-language-server's helpers (ADR 0192, step 3).
fn bash_helpers() -> &'static [Helper] {
    &[
        Helper {
            program: "shellcheck",
            setting: "/shellcheckPath",
            without: "lint",
        },
        Helper {
            program: "shfmt",
            setting: "/shfmt/path",
            without: "formatting",
        },
    ]
}

/// An absolute path on this system.
fn at(path: &str) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(format!("C:{path}"))
    } else {
        PathBuf::from(path)
    }
}

#[test]
fn a_found_helper_s_absolute_path_goes_in_the_settings() {
    let options = serde_json::json!({"explainshellEndpoint": ""});
    let asked = std::cell::RefCell::new(Vec::new());
    let (settings, missing) = helpers(bash_helpers(), Some(&options), |name| {
        asked.borrow_mut().push(name.to_owned());
        Some(at(&format!("/opt/bin/{name}")))
    });
    assert_eq!(*asked.borrow(), ["shellcheck", "shfmt"]);
    assert!(missing.is_empty(), "{missing:?}");
    let sc = at("/opt/bin/shellcheck");
    let fmt = at("/opt/bin/shfmt");
    assert_eq!(
        settings,
        Some(serde_json::json!({
            "explainshellEndpoint": "",
            "shellcheckPath": sc.to_str().unwrap(),
            "shfmt": {"path": fmt.to_str().unwrap()},
        }))
    );
}

#[test]
fn a_missing_helper_is_turned_off_and_said() {
    let (settings, missing) = helpers(bash_helpers(), None, |name| {
        (name == "shfmt").then(|| at("/opt/bin/shfmt"))
    });
    assert_eq!(missing, ["shellcheck is not installed: no lint"]);
    let fmt = at("/opt/bin/shfmt");
    assert_eq!(
        settings,
        Some(serde_json::json!({
            "shellcheckPath": "",
            "shfmt": {"path": fmt.to_str().unwrap()},
        }))
    );
    let (settings, missing) = helpers(bash_helpers(), None, |_| None);
    assert_eq!(
        missing,
        [
            "shellcheck is not installed: no lint",
            "shfmt is not installed: no formatting"
        ]
    );
    assert_eq!(
        settings,
        Some(serde_json::json!({"shellcheckPath": "", "shfmt": {"path": ""}}))
    );
}

#[test]
fn the_persons_helper_path_wins_and_is_not_looked_for() {
    // Theirs, even an empty one, which turns it off, or one of another shape.
    let options = serde_json::json!({
        "shellcheckPath": "",
        "shfmt": {"path": "/mine/shfmt", "indent": 2},
    });
    let (settings, missing) = helpers(bash_helpers(), Some(&options), |name| {
        panic!("{name} looked for")
    });
    assert!(missing.is_empty());
    assert_eq!(settings, Some(options));
    let options = serde_json::json!({"shfmt": "odd"});
    let (settings, missing) = helpers(bash_helpers(), Some(&options), |name| {
        assert_eq!(name, "shellcheck");
        None
    });
    assert_eq!(missing, ["shellcheck is not installed: no lint"]);
    assert_eq!(
        settings,
        Some(serde_json::json!({"shfmt": "odd", "shellcheckPath": ""}))
    );
}

#[test]
fn an_entry_with_no_helpers_keeps_its_settings() {
    let options = serde_json::json!({"a": 1});
    let (settings, missing) = helpers(&[], Some(&options), |name| panic!("{name}"));
    assert_eq!(settings, None, "the start's own settings");
    assert!(missing.is_empty());
}

#[test]
fn a_helper_is_looked_for_on_path_without_the_project() {
    // The real finder: a name nowhere is not found.
    assert_eq!(on_path("oso-no-such-helper", &env::temp_dir()), None);
}

/// The project's own copy of a helper is never found, even on `PATH`: with a directory of
/// this process's `PATH` that holds `sh` taken as the project, what is found is not under it.
/// No test may set `PATH`, so this takes the one it has.
#[cfg(unix)]
#[test]
fn a_helper_inside_the_project_is_left_out_of_path() {
    let real = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let Some(dir) = env::var_os("PATH").and_then(|path| {
        env::split_paths(&path).find(|dir| dir.is_absolute() && dir.join("sh").is_file())
    }) else {
        return;
    };
    let project = real(&dir);
    if let Some(found) = on_path("sh", &dir) {
        assert!(
            !real(found.parent().unwrap()).starts_with(&project),
            "{} is the project's",
            found.display()
        );
    }
}

#[cfg(unix)]
mod flags {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    const CLANGD: &[&str] = &[
        "compile_commands.json",
        "build/compile_commands.json",
        "compile_flags.txt",
    ];

    fn project(name: &str) -> PathBuf {
        let dir = fs::canonicalize(env::temp_dir())
            .unwrap()
            .join(format!("oso-flags-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn no_database_under_the_root_is_said() {
        let root = project("none");
        assert_eq!(
            no_flags(CLANGD, &root),
            Some(format!(
                "no compile_commands.json under {}; it guesses the flags",
                root.display()
            ))
        );
        // A directory of the name is no database.
        fs::create_dir_all(root.join("compile_commands.json")).unwrap();
        assert!(no_flags(CLANGD, &root).is_some());
        // Nor is a database deeper than `build/`.
        fs::create_dir_all(root.join("out/build")).unwrap();
        fs::write(root.join("out/build/compile_commands.json"), "[]").unwrap();
        assert!(no_flags(CLANGD, &root).is_some());
        assert_eq!(no_flags(&[], &root), None, "an entry that needs none");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_database_or_flags_file_is_found() {
        for (name, file) in [
            ("top", "compile_commands.json"),
            ("build", "build/compile_commands.json"),
            ("txt", "compile_flags.txt"),
        ] {
            let root = project(name);
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "[]").unwrap();
            assert_eq!(no_flags(CLANGD, &root), None, "{file}");
            fs::remove_dir_all(&root).unwrap();
        }
        // A link to a build's database, as CMake's users make, counts.
        let root = project("link");
        fs::create_dir_all(root.join("out")).unwrap();
        fs::write(root.join("out/compile_commands.json"), "[]").unwrap();
        symlink(
            "out/compile_commands.json",
            root.join("compile_commands.json"),
        )
        .unwrap();
        assert_eq!(no_flags(CLANGD, &root), None);
        fs::remove_dir_all(&root).unwrap();
    }
}
