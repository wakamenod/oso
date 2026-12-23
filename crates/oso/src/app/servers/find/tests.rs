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
        xcode: false,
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
        &plain(&["oso-no-such-server"], AlsoIn::LocalBin),
        &root,
        &mut passed,
    )
    .unwrap_err();
    assert!(
        Path::new(error.trim_end_matches(')')).ends_with(".local/bin"),
        "{error}"
    );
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
mod unix;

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
