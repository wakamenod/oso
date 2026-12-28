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
