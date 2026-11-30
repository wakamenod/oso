//! Cloning a directory tree and swapping two names in one step, for installing a CEF build
//! into a copy of `oso.app` and putting it in place at a restart (ADR 0206, step B7b): an APFS
//! clone costs nothing until written, and `renamex_np` with `RENAME_SWAP` exchanges two names
//! at once, so neither name is ever missing.
//!
//! Must not depend on: `control`, `privacy`, `process` or `text`.

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

/// `CLONE_NOFOLLOW`: a link at `from` is cloned as the link, never followed.
const CLONE_NOFOLLOW: u32 = 0x0001;
/// `CLONE_NOOWNERCOPY`: the clone is owned by the caller, not by the source's owner.
const CLONE_NOOWNERCOPY: u32 = 0x0002;

/// `path` as a C string, refusing one with a NUL byte.
fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a path with a NUL byte"))
}

/// Clones the file or directory tree at `from` to the new name `to`, on the same volume, by
/// `clonefile`: links are cloned as links, and the clone is the caller's. It refuses a `to`
/// that is there, a `from` on a file system that cannot clone (`ENOTSUP`) and another volume
/// (`EXDEV`). Each file's blocks are shared until written, but the call walks the whole tree,
/// so never on the UI thread.
///
/// # Errors
///
/// What the system said.
pub fn clone_tree(from: &Path, to: &Path) -> io::Result<()> {
    let from = c_path(from)?;
    let to = c_path(to)?;
    // SAFETY: both strings are NUL-terminated and outlive the call.
    let cloned = unsafe {
        libc::clonefile(
            from.as_ptr(),
            to.as_ptr(),
            CLONE_NOFOLLOW | CLONE_NOOWNERCOPY,
        )
    };
    if cloned == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Exchanges the names `a` and `b` in one step, by `renamex_np` with `RENAME_SWAP`: both must
/// be there, on the same volume. A link at either name is swapped as the link.
///
/// # Errors
///
/// What the system said; then neither name has changed.
pub fn swap(a: &Path, b: &Path) -> io::Result<()> {
    let a = c_path(a)?;
    let b = c_path(b)?;
    // SAFETY: both strings are NUL-terminated and outlive the call.
    let swapped = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) };
    if swapped == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{MetadataExt as _, symlink};

    use super::{clone_tree, swap};

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("oso-bundle-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_tree_clones_with_its_links_as_links_and_refuses_a_name_there() {
        let dir = scratch("clone");
        let from = dir.join("a.app");
        fs::create_dir_all(from.join("Contents/MacOS")).unwrap();
        fs::write(from.join("Contents/MacOS/oso"), b"binary").unwrap();
        symlink("MacOS/oso", from.join("Contents/link")).unwrap();
        let to = dir.join("a.app.new");
        let cloned = clone_tree(&from, &to);
        let again = clone_tree(&from, &to);
        let file = fs::read(to.join("Contents/MacOS/oso"));
        let link = fs::read_link(to.join("Contents/link"));
        fs::remove_dir_all(&dir).unwrap();
        cloned.unwrap();
        assert_eq!(file.unwrap(), b"binary");
        assert_eq!(link.unwrap(), std::path::Path::new("MacOS/oso"));
        assert_eq!(again.unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
    }

    #[test]
    fn two_names_swap_and_a_missing_one_changes_nothing() {
        let dir = scratch("swap");
        let a = dir.join("a");
        let b = dir.join("b");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        let (ino_a, ino_b) = (
            fs::metadata(&a).unwrap().ino(),
            fs::metadata(&b).unwrap().ino(),
        );
        let swapped = swap(&a, &b);
        let after = (
            fs::metadata(&a).unwrap().ino(),
            fs::metadata(&b).unwrap().ino(),
        );
        let missing = swap(&a, &dir.join("none"));
        let still = fs::metadata(&a).unwrap().ino();
        fs::remove_dir_all(&dir).unwrap();
        swapped.unwrap();
        assert_eq!(after, (ino_b, ino_a));
        assert!(missing.is_err());
        assert_eq!(still, ino_b);
    }
}
