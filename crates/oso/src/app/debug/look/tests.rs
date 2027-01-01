//! The empty directory that an adapter runs in.
//!
//! Must not depend on: oso's own state directory; it is made in a directory of the test's.

use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;

#[test]
fn the_adapter_s_directory_is_private_empty_and_never_emptied() {
    let state = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("oso-debug-empty-{}", std::process::id()));
    let _ = fs::remove_dir_all(&state);
    fs::create_dir(&state).unwrap();
    let dir = directory(&state).unwrap();
    assert_eq!(dir, state.join("debug/empty"));
    assert_eq!(
        fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(directory(&state), Ok(dir.clone()), "taken again");
    fs::write(dir.join("lldbinit"), "").unwrap();
    assert!(directory(&state).unwrap_err().contains("should be empty"));
    assert!(dir.join("lldbinit").exists());
    fs::remove_file(dir.join("lldbinit")).unwrap();
    fs::remove_dir(&dir).unwrap();
    fs::create_dir(state.join("other")).unwrap();
    symlink(state.join("other"), &dir).unwrap();
    assert!(directory(&state).is_err(), "a link");
    fs::remove_dir_all(&state).unwrap();
}

#[test]
fn a_program_gets_the_environment_of_the_python_that_a_tool_said() {
    let at = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("oso-debug-tool-{}", std::process::id()));
    let _ = fs::remove_dir_all(&at);
    let (bin, root) = (at.join("env/bin"), at.join("shop"));
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir(&root).unwrap();
    let python = bin.join("python");
    // One in no environment, as a system's.
    assert_eq!(environment_of(&python, &root), None);
    fs::write(at.join("env/pyvenv.cfg"), "").unwrap();
    let (environment, path) = environment_of(&python, &root).unwrap();
    assert_eq!(Path::new(&environment), at.join("env"));
    assert_eq!(std::env::split_paths(&path).next(), Some(bin));

    fs::write(root.join("a.py"), "#!/x\n# /// script\n# ///\n").unwrap();
    fs::write(root.join("b.py"), "print(1)\n").unwrap();
    let listed = |line: &str| {
        let run = PythonRun::of(line).unwrap().unwrap();
        Kind::Python(run, None).is_listed(&root)
    };
    assert!(listed("python a.py"));
    for not in ["python b.py", "python gone.py", "python -m a"] {
        assert!(!listed(not), "{not}");
    }
    fs::remove_dir_all(&at).unwrap();
}
