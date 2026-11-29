//! The tests of planning a test's run (ADR 0191): the placeholders, the programs found by oso,
//! and what `je` would split.
//!
//! Must not depend on: processes or the editor; programs are found by a stand-in.

use std::path::{Path, PathBuf};

use super::{Plan, plan};
use crate::config::RunCommand;

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// Finds `name` in `/usr/bin`, and an absolute path as it is; `missing` nowhere.
fn found(name: &str) -> Result<PathBuf, String> {
    match name {
        "missing" => Err("missing is not on PATH".to_owned()),
        "spaced" => Ok(PathBuf::from("/opt/my tools/spaced")),
        _ if Path::new(name).is_absolute() => Ok(PathBuf::from(name)),
        _ => Ok(Path::new("/usr/bin").join(name)),
    }
}

fn planned(command: &RunCommand, file: &str) -> Result<Plan, String> {
    plan(
        command,
        Path::new(file),
        Path::new("/cache/oso/jejeje/a-0f"),
        &found,
    )
}

#[cfg(unix)]
#[test]
fn a_compiled_language_builds_out_then_je_runs_it() {
    let command = RunCommand {
        compile: Some(words(&["g++", "-O2", "-o", "{out}", "{file}", "-I{dir}"])),
        run: words(&["{out}"]),
    };
    let plan = planned(&command, "/home/me/abc001/a/main.cpp").unwrap();
    let (program, args) = plan.compile.expect("compile");
    assert_eq!(program, PathBuf::from("/usr/bin/g++"));
    assert_eq!(
        args,
        words(&[
            "-O2",
            "-o",
            "/cache/oso/jejeje/a-0f",
            "/home/me/abc001/a/main.cpp",
            "-I/home/me/abc001/a"
        ])
    );
    assert_eq!(plan.command, "/cache/oso/jejeje/a-0f");
    assert!(plan.uses_out);
}

#[cfg(unix)]
#[test]
fn an_interpreted_language_runs_its_program_by_absolute_path() {
    let command = RunCommand {
        compile: None,
        run: words(&["python3", "{file}", "{stem}"]),
    };
    let plan = planned(&command, "/home/me/a/main.py").unwrap();
    assert!(plan.compile.is_none());
    assert_eq!(plan.command, "/usr/bin/python3 /home/me/a/main.py main");
    assert!(!plan.uses_out);
    let command = RunCommand {
        compile: None,
        run: words(&["/opt/pypy/bin/pypy3", "{file}"]),
    };
    let plan = planned(&command, "/home/me/a/main.py").unwrap();
    assert_eq!(plan.command, "/opt/pypy/bin/pypy3 /home/me/a/main.py");
}

#[cfg(unix)]
#[test]
fn what_je_would_split_is_refused_but_a_compile_takes_spaces() {
    let spaced = "/home/me/my contest/a/main.cpp";
    let compiled = RunCommand {
        compile: Some(words(&["g++", "-o", "{out}", "{file}"])),
        run: words(&["{out}"]),
    };
    let built = planned(&compiled, spaced).unwrap();
    assert_eq!(built.compile.unwrap().1[2], spaced);
    let interpreted = RunCommand {
        compile: None,
        run: words(&["python3", "{file}"]),
    };
    let refused = planned(&interpreted, spaced).unwrap_err();
    assert!(
        refused.contains("has a space, and je splits its command on spaces"),
        "{refused}"
    );
    let program = RunCommand {
        compile: None,
        run: words(&["spaced", "{file}"]),
    };
    let refused = planned(&program, "/a/main.py").unwrap_err();
    assert!(refused.contains("/opt/my tools/spaced"), "{refused}");
    let out = plan(
        &compiled,
        Path::new("/a/main.cpp"),
        Path::new("/my cache/a"),
        &found,
    )
    .unwrap_err();
    assert!(out.contains("has a space"), "{out}");
}

#[test]
fn a_program_not_found_is_said() {
    let command = RunCommand {
        compile: None,
        run: words(&["missing", "{file}"]),
    };
    assert_eq!(
        planned(&command, "/a/main.py").unwrap_err(),
        "missing is not on PATH"
    );
}

#[cfg(unix)]
#[test]
fn a_path_s_braces_are_never_filled_in_again() {
    let command = RunCommand {
        compile: None,
        run: words(&["python3", "{file}"]),
    };
    let refused = planned(&command, "/p/{dir}.py").unwrap_err();
    assert!(refused.contains("a brace"), "{refused}");
    let refused = planned(&command, "/p/{out}/main.py").unwrap_err();
    assert!(refused.contains("a brace"), "{refused}");
    // Each placeholder of a word is filled in once, from the word as written.
    let command = RunCommand {
        compile: None,
        run: words(&["python3", "{dir}/{stem}.py"]),
    };
    let plan = planned(&command, "/p/a/main.py").unwrap();
    assert_eq!(plan.command, "/usr/bin/python3 /p/a/main.py");
}
