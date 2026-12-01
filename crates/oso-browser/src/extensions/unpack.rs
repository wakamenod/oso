//! Taking a verified package's archive out (ADR 0206, step B5): its ZIP, which verifying copied
//! into a file of its own; then `/usr/bin/tar` (bsdtar, which reads ZIP), started through
//! `oso-platform::process`, extracts it, or only its `manifest.json`, bounded in time and size;
//! then a walk refuses anything but directories and files with one name, past bounds on the
//! count, the size and the depth. An extension has no links: one refuses it. tar's own messages
//! are not kept, as they would quote the archive's names.
//!
//! Must not depend on: `answer`, `store` or `manifest`; callers give the paths.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::time::Duration;

use crate::fetching::{Ended, TAR, run, tar_arguments};

/// A ZIP's first local header.
const ZIP: &[u8; 4] = b"PK\x03\x04";
/// At most this many entries: uBlock Origin Lite has about 1,000, 1Password about 1,050.
const MOST_ENTRIES: usize = 20_000;
/// At most this many bytes unpacked: they hold 35 MB and 46 MB.
const MOST_BYTES: u64 = 512 << 20;
/// At most this deep.
const MOST_DEPTH: usize = 32;
/// How long tar may take.
const MOST_TIME: Duration = Duration::from_secs(120);

/// Extracts the ZIP `zip` into `into`, a new empty directory: all of it, or only `member`.
/// Then checks what it wrote.
///
/// # Errors
///
/// Why not, in words for the person.
pub(super) fn extract(zip: &Path, into: &Path, member: Option<&str>) -> Result<(), String> {
    // tar reads other formats too, which may hold links; Chromium reads only ZIP.
    let mut start = [0_u8; 4];
    let read = fs::File::open(zip).and_then(|mut file| io::Read::read_exact(&mut file, &mut start));
    if read.is_err() || &start != ZIP {
        return Err("its archive is not a ZIP".to_owned());
    }
    let args = tar_arguments(zip, into, false, member);
    match run(TAR, &args, into, into, MOST_BYTES, MOST_TIME)? {
        Ended::Exited(0) => check(into),
        Ended::Exited(code) => Err(format!(
            "tar could not extract its archive safely (tar {code})"
        )),
        Ended::Signalled => Err("tar was ended by a signal".to_owned()),
        Ended::TooLong => Err("tar took too long".to_owned()),
        Ended::TooLarge => Err("its archive is too large".to_owned()),
    }
}

/// Checks the tree at `root`: only directories and files with one name, within the bounds.
fn check(root: &Path) -> Result<(), String> {
    let unreadable = |e: io::Error| format!("what was unpacked could not be read: {e}");
    let mut entries = 0;
    let mut bytes = 0_u64;
    let mut pending = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = pending.pop() {
        if depth > MOST_DEPTH {
            return Err("its archive is nested too deep".to_owned());
        }
        for item in fs::read_dir(&dir).map_err(unreadable)? {
            let path = item.map_err(unreadable)?.path();
            entries += 1;
            if entries > MOST_ENTRIES {
                return Err("its archive holds too many files".to_owned());
            }
            let meta = fs::symlink_metadata(&path).map_err(unreadable)?;
            // The archive's names, as text that cannot move or hide what is shown after it.
            let shown = || {
                let name = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                name.escape_debug().to_string()
            };
            if meta.is_dir() {
                pending.push((path, depth + 1));
            } else if meta.is_file() {
                if meta.nlink() != 1 {
                    return Err(format!("{} in its archive has another name", shown()));
                }
                bytes = bytes.saturating_add(meta.len());
                if bytes > MOST_BYTES {
                    return Err("its archive is too large".to_owned());
                }
            } else {
                return Err(format!("{} in its archive is not a file", shown()));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use std::ffi::OsString;

    use oso_platform::process::{self, Executable, Sink, Source, Spawn};

    use super::{check, extract};
    use crate::extensions::testing::Scratch;

    /// A ZIP of what is in `from`, its names changed by bsdtar's `-s` substitution `rename`.
    fn zip(from: &std::path::Path, to: &std::path::Path, rename: Option<&str>) {
        let mut args: Vec<OsString> = ["-c", "--format", "zip", "-f"].map(OsString::from).to_vec();
        args.extend([to.into(), "-C".into(), from.into()]);
        if let Some(rename) = rename {
            args.extend(["-P".into(), "-s".into(), rename.into()]);
        }
        args.push("a".into());
        let tar = Executable::absolute("/usr/bin/tar").unwrap();
        let output = process::spawn(&Spawn {
            executable: &tar,
            args: &args,
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Piped,
            own_process_group: false,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap()
        .wait_with_output()
        .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    #[test]
    fn an_archive_that_climbs_out_or_holds_a_link_writes_nothing_outside() {
        let scratch = Scratch::new("extzip");
        let from = scratch.path().join("from");
        fs::create_dir(&from).unwrap();
        fs::write(from.join("a"), "1").unwrap();
        let outside = scratch.path().join("x");
        for (name, rename) in [
            ("climbs", Some(",^a,../x,")),
            ("absolute", Some(&*format!(",^a,{},", outside.display()))),
        ] {
            let archive = scratch.path().join(format!("{name}.zip"));
            zip(&from, &archive, rename);
            let into = scratch.path().join(format!("{name}-into"));
            fs::create_dir(&into).unwrap();
            let unpacked = extract(&archive, &into, None);
            assert!(!outside.exists(), "{name}");
            // bsdtar either refuses it or strips it into `into`.
            if unpacked.is_ok() {
                assert!(fs::read_dir(&into).unwrap().count() <= 1, "{name}");
            }
        }
        // A link, even to a file inside, is refused by the walk.
        fs::remove_file(from.join("a")).unwrap();
        symlink("/etc/hosts", from.join("a")).unwrap();
        let archive = scratch.path().join("link.zip");
        zip(&from, &archive, None);
        let into = scratch.path().join("link-into");
        fs::create_dir(&into).unwrap();
        assert!(
            extract(&archive, &into, None)
                .unwrap_err()
                .contains("is not a file")
        );
        // Another format than ZIP is not handed to tar.
        let tarball = scratch.path().join("a.tar");
        fs::write(&tarball, vec![0; 1024]).unwrap();
        assert_eq!(
            extract(&tarball, &into, None),
            Err("its archive is not a ZIP".to_owned())
        );
    }

    #[test]
    fn only_directories_and_plain_files_pass() {
        let scratch = Scratch::new("extunpack");
        let root = scratch.path();
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/b/c.js"), "1").unwrap();
        assert_eq!(check(root), Ok(()));
        symlink("c.js", root.join("a/b/d.js")).unwrap();
        let why = check(root).unwrap_err();
        assert!(why.contains("is not a file"), "{why}");
        fs::remove_file(root.join("a/b/d.js")).unwrap();
        fs::hard_link(root.join("a/b/c.js"), root.join("a/e.js")).unwrap();
        assert!(check(root).unwrap_err().contains("another name"));
    }
}
