//! The tests of `jejeje-test`'s and `jejeje-info`'s jobs (ADR 0191), against stand-in `je`
//! and compiler scripts in a scratch directory: no real `je` or compiler runs, and no judge is
//! asked anything.
//!
//! Must not depend on: a window or the UI thread; these run on the test's thread.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::{InfoJob, Stop, TestJob, info, limit, test};
use crate::app::jejeje::Done;
use crate::app::jejeje::stream::tests::{LIMITS, PATIENCE};
use crate::config::RunCommand;

/// An empty directory of this test's own.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oso-jejeje-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // As a run's `pwd` says it, through macOS's `/var` link.
    dir.canonicalize().unwrap()
}

/// A stand-in program `name` in `dir` that runs `body` with `sh`.
fn stand_in(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    crate::loopback::script::write_linked(&path, &format!("#!/bin/sh\n{body}\n"));
    path
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// A job testing `file` with `command`, `je` at `je`, `{out}` in `dir`'s `out`.
fn job(dir: &Path, je: &Path, file: &Path, command: RunCommand) -> TestJob {
    TestJob {
        run: 7,
        configured: Some(je.to_path_buf()),
        project: None,
        file: file.to_path_buf(),
        modified: false,
        command,
        tle_ms: 1500,
        out_dir: dir.join("out"),
        base_limit: PATIENCE,
        stop: Arc::new(Stop::default()),
    }
}

/// What the run showed, and what the echo area said at its end.
fn ran(done: Vec<Done>) -> (String, String) {
    let (mut shown, mut said) = (String::new(), None);
    for done in done {
        match done {
            Done::Output { run: 7, chunk } => shown.push_str(&chunk.text),
            Done::Ended { run: 7, said: end } => said = Some(end),
            other => panic!("{other:?}"),
        }
    }
    (shown, said.expect("an end"))
}

fn tested(job: &TestJob) -> (String, String) {
    let mut done = Vec::new();
    test(job, &mut |one| done.push(one));
    assert!(job.stop.is_done());
    ran(done)
}

#[test]
fn the_time_limit_grows_with_the_samples() {
    let base = Duration::from_secs(10);
    assert_eq!(limit(base, 0, 2000), Duration::from_secs(10));
    assert_eq!(limit(base, 4, 2000), Duration::from_secs(22));
    // At most 1000 samples count.
    assert_eq!(limit(base, 5000, 100), limit(base, 1000, 100));
}

#[test]
fn a_compiled_solution_is_built_then_je_runs_it_in_its_directory() {
    let dir = scratch("compiled");
    let problem = dir.join("abc001/a");
    fs::create_dir_all(problem.join("test")).unwrap();
    fs::write(problem.join("test/sample-1.in"), "").unwrap();
    let file = problem.join("main.cpp");
    fs::write(&file, "int main() {}\n").unwrap();
    let cc = stand_in(
        &dir,
        "cc",
        "echo building >&2; printf '#!/bin/sh\\necho 3\\n' > \"$2\"; chmod 755 \"$2\"",
    );
    let je = stand_in(
        &dir,
        "je",
        "echo \"cwd=$(pwd) NO_COLOR=$NO_COLOR $*\"; \
         printf 'sample-1: \\033[32mAC\\033[0m (1ms)\\n\\nAll 1 tests passed!\\n'",
    );
    let command = RunCommand {
        compile: Some(words(&[cc.to_str().unwrap(), "-o", "{out}", "{file}"])),
        run: words(&["{out}"]),
    };
    let (shown, said) = tested(&job(&dir, &je, &file, command));
    assert_eq!(said, "✓ All 1 tests passed!");
    let out = (fs::read_dir(dir.join("out")).unwrap().next())
        .unwrap()
        .unwrap()
        .path();
    assert!(
        out.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("main-")
    );
    assert_eq!(
        shown,
        format!(
            "compile: {cc} -o {out} {file}\nbuilding\n\
             je test --command {out} --tle 1.5\n\
             cwd={problem} NO_COLOR=1 test --command {out} --tle 1.5\n\
             sample-1: AC (1ms)\n\nAll 1 tests passed!\n[✓ All 1 tests passed!]\n",
            cc = cc.display(),
            out = out.display(),
            file = file.display(),
            problem = problem.display(),
        )
    );
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(dir.join("out")).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_failed_compile_runs_no_test() {
    let dir = scratch("compile-fails");
    let file = dir.join("main.c");
    fs::write(&file, "int main( {}\n").unwrap();
    let cc = stand_in(&dir, "cc", "echo 'main.c:1: error: expected )' >&2; exit 1");
    let ran_je = dir.join("ran-je");
    let je = stand_in(&dir, "je", &format!("touch {}", ran_je.display()));
    let command = RunCommand {
        compile: Some(words(&[cc.to_str().unwrap(), "{file}"])),
        run: words(&["{out}"]),
    };
    let (shown, said) = tested(&job(&dir, &je, &file, command));
    assert_eq!(
        said,
        "The compile failed (exit status 1): main.c:1: error: expected )"
    );
    assert!(
        shown.contains("main.c:1: error: expected )\n[the compile failed: exit status 1]\n"),
        "{shown}"
    );
    assert!(!ran_je.exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_failed_or_slow_je_is_said() {
    let dir = scratch("je-fails");
    let file = dir.join("main.py");
    fs::write(&file, "print(1)\n").unwrap();
    let command = RunCommand {
        compile: None,
        run: words(&["/bin/sh", "{file}"]),
    };
    let je = stand_in(
        &dir,
        "je",
        "echo \"Error: Test directory 'test' not found.\" >&2; exit 1",
    );
    let (shown, said) = tested(&job(&dir, &je, &file, command.clone()));
    assert_eq!(
        said,
        "je test failed (exit status 1): Error: Test directory 'test' not found."
    );
    assert!(
        shown.ends_with(
            "Error: Test directory 'test' not found.\n[je test failed: exit status 1]\n"
        ),
        "{shown}"
    );
    let je = stand_in(&dir, "je", "echo started; sleep 30");
    let mut slow = job(&dir, &je, &file, command);
    let mut started = false;
    for (limit, seconds) in LIMITS {
        slow.base_limit = limit;
        let (shown, said) = tested(&slow);
        let stopped = format!("je test took more than {seconds} s and was stopped");
        assert_eq!(said, stopped);
        started = shown.ends_with(&format!("started\n[{stopped}]\n"));
        if started {
            break;
        }
    }
    assert!(started, "what it wrote before its limit shows");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_cannot_run_is_said_before_anything_runs() {
    let dir = scratch("refused");
    let ran_je = dir.join("ran-je");
    let je = stand_in(&dir, "je", &format!("touch {}", ran_je.display()));
    let spaced = dir.join("my contest");
    fs::create_dir_all(&spaced).unwrap();
    let file = spaced.join("main.py");
    fs::write(&file, "print(1)\n").unwrap();
    let command = RunCommand {
        compile: None,
        run: words(&["/bin/sh", "{file}"]),
    };
    let (shown, said) = tested(&job(&dir, &je, &file, command.clone()));
    assert!(
        said.contains("has a space, and je splits its command on spaces"),
        "{said}"
    );
    assert_eq!(shown, "");
    // No je.
    let mut missing = job(&dir, &dir.join("no-je"), &dir.join("main.py"), command);
    missing.modified = true;
    let (_, said) = tested(&missing);
    assert!(said.contains("is not an executable file"), "{said}");
    assert!(!ran_je.exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_modified_buffer_is_said_to_be_tested_as_saved() {
    let dir = scratch("modified");
    let file = dir.join("main.py");
    fs::write(&file, "print(1)\n").unwrap();
    let je = stand_in(&dir, "je", "echo 'a: AC (1ms)'");
    let command = RunCommand {
        compile: None,
        run: words(&["/bin/sh", "{file}"]),
    };
    let mut changed = job(&dir, &je, &file, command);
    changed.modified = true;
    let (shown, _) = tested(&changed);
    assert!(
        shown.starts_with("main.py has changes not saved: the file as saved is tested\n"),
        "{shown}"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn info_is_je_info_in_the_buffer_s_directory() {
    let dir = scratch("info");
    let je = stand_in(&dir, "je", "echo \"Contest:  ABC 001 ($1 in $(pwd))\"");
    let job = InfoJob {
        run: 7,
        configured: Some(je),
        project: None,
        directory: dir.clone(),
        stop: Arc::new(Stop::default()),
    };
    let mut done = Vec::new();
    info(&job, &mut |one| done.push(one));
    let (shown, said) = ran(done);
    assert_eq!(
        shown,
        format!("Contest:  ABC 001 (info in {})\n", dir.display())
    );
    assert_eq!(said, "", "nothing to say once it shows");
    fs::remove_dir_all(&dir).unwrap();
}
