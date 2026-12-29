//! Finding what shows Rust's values, with scripts for `rustc` and directories made here for toolchains.
//!
//! Must not depend on: a real `rustc`, toolchain or debugger.

use std::os::unix::fs::{PermissionsExt, symlink};

use oso_platform::process::Executable;

use super::*;

/// A fresh directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("oso-debug-rust-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir(&dir).unwrap();
    dir
}

fn toolchain(at: &Path) -> PathBuf {
    let etc = at.join(ETC);
    fs::create_dir_all(&etc).unwrap();
    for file in FILES {
        fs::write(etc.join(file), "").unwrap();
    }
    etc
}

/// What a shell that runs `script` in the place of `rustc` is taken to say, within `limit`.
fn says(script: &str, limit: Duration) -> Result<Vec<u8>, String> {
    let child = process::spawn(&Spawn {
        executable: &Executable::absolute("/bin/sh").unwrap(),
        args: &["-c".into(), script.into()],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Null,
        own_process_group: true,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    });
    said(Long::adopt(child.unwrap(), None).unwrap(), limit)
}

#[test]
fn rustc_is_heard_within_bounds() {
    const LONG: Duration = Duration::from_secs(60);
    assert_eq!(says("echo /tool; echo no >&2", LONG), Ok(b"/tool\n".into()));
    let failed = says("echo /tool; exit 1", LONG).unwrap_err();
    assert!(failed.contains("no toolchain"), "{failed}");
    let much = says("while :; do echo /tool/tool/tool; done", LONG).unwrap_err();
    assert!(much.contains("more than a path"), "{much}");
    let late = says("exec /bin/sleep 60", Duration::from_millis(50)).unwrap_err();
    assert!(late.contains("too long"), "{late}");
}

#[test]
fn an_answer_is_one_absolute_path() {
    let path = Some(PathBuf::from("/a b/tool"));
    assert_eq!(path_in(b"/a b/tool\n"), path);
    assert_eq!(path_in(b"/a b/tool\r\n"), path);
    for other in ["", "\n", "tool\n", "/a\n/b\n", "/a\u{1b}[31m\n"] {
        assert_eq!(path_in(other.as_bytes()), None, "{other:?}");
    }
    assert_eq!(path_in(b"/\xff\n"), None);
}

#[test]
fn a_toolchain_is_used_whole_and_never_from_the_project() {
    let dir = scratch("usable");
    let root = dir.join("proj");
    fs::create_dir(&root).unwrap();
    let etc = toolchain(&dir.join("tool"));
    assert_eq!(usable(&dir.join("tool"), &root), Ok(etc.clone()));
    // By a link, it is known by where it is.
    symlink(dir.join("tool"), root.join("link")).unwrap();
    assert_eq!(usable(&root.join("link"), &root), Ok(etc.clone()));

    toolchain(&root.join("own"));
    let why = usable(&root.join("own"), &root).unwrap_err();
    assert!(why.contains("in the project"), "{why}");
    // One file of it that leads into the project.
    fs::remove_file(etc.join(FILES[1])).unwrap();
    symlink(
        root.join("own").join(ETC).join(FILES[1]),
        etc.join(FILES[1]),
    )
    .unwrap();
    assert!(usable(&dir.join("tool"), &root).is_err());
    fs::remove_file(etc.join(FILES[1])).unwrap();
    let why = usable(&dir.join("tool"), &root).unwrap_err();
    assert!(why.contains("has no formatters"), "{why}");
    assert!(usable(&dir.join("none"), &root).is_err());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn osos_own_formatter_is_written_privately_and_put_right() {
    let state = scratch("enums");
    let path = enums(&state).unwrap();
    assert_eq!(path, state.join("debug/rust").join(ENUMS_FILE));
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&state.join("debug/rust")), 0o700);
    assert_eq!(mode(&path), 0o600);
    assert_eq!(fs::read_to_string(&path).unwrap(), ENUMS);
    let written = fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(enums(&state), Ok(path.clone()));
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), written);

    fs::write(&path, "print('another')").unwrap();
    enums(&state).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), ENUMS);
    // A link is replaced, and what it leads to is left as it was.
    let other = state.join("other.py");
    fs::write(&other, ENUMS).unwrap();
    fs::remove_file(&path).unwrap();
    symlink(&other, &path).unwrap();
    enums(&state).unwrap();
    assert!(!fs::symlink_metadata(&path).unwrap().is_symlink());
    assert!(other.exists());
    fs::remove_dir_all(&state).unwrap();
}

#[test]
fn a_rust_program_is_one_that_cargo_built_or_below_a_package() {
    let root = scratch("place");
    let program = root.join("tools/x/target/debug/x");
    assert_eq!(place(&root, None, &program), None);
    let runs_in = root.join("sub");
    assert_eq!(place(&root, Some(&runs_in), &program), Some(runs_in));
    fs::create_dir_all(root.join("tools/x/target/debug")).unwrap();
    fs::write(root.join("Cargo.toml"), "").unwrap();
    assert_eq!(place(&root, None, &program), Some(root.clone()));
    fs::write(root.join("tools/x/Cargo.toml"), "").unwrap();
    assert_eq!(place(&root, None, &program), Some(root.join("tools/x")));
    // Not one above the root.
    let inner = root.join("tools/x/target");
    assert_eq!(place(&inner, None, &program), None);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn no_rustc_is_asked_once_the_project_is_trusted_no_more() {
    let root = scratch("trust");
    let trust = TrustedRoot::for_tests(root.clone());
    trust.revoke();
    let why = formatters(&trust, &root, &[], Some(&root)).unwrap_err();
    assert!(why.contains("no longer trusted"), "{why}");
    fs::remove_dir_all(&root).unwrap();
}
