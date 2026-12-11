//! The PNG a TIFF on the clipboard becomes: macOS's `sips` converts it in a child process with a
//! time limit, so that no decoder runs in oso's process (ADR 0142), and the PNG is stripped as
//! any PNG is, as `sips` carries the TIFF's EXIF and XMP over (ADR 0264).
//!
//! Must not depend on: the UI thread or `app`: it runs on the keeper's thread, and waits on a
//! child process.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::clipboard::{ImageKind, MAX_IMAGE};
use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};

use super::{Failed, create_new, fill, strip, write_new};

/// How long `sips` may take to convert a TIFF: it takes a few hundredths of a second for a
/// screenshot.
const CONVERT_TIMEOUT: Duration = Duration::from_secs(10);

/// How often a conversion is looked at while it runs.
const CONVERT_POLL: Duration = Duration::from_millis(10);

/// macOS's image tool, at the one path it ships at.
const SIPS: &str = "/usr/bin/sips";

/// The largest PNG `sips` may make of a TIFF that is read back to be stripped: a compressed TIFF
/// can hold more pixels than its size says.
const MAX_CONVERTED: usize = 2 * MAX_IMAGE;

/// The TIFF `bytes` as `name.png` in `directory`, stripped as any PNG is. The PNG's name is
/// taken first, as an empty file of this process's own; `sips` writes `name-sips.png`, taken
/// the same way so that it writes over nothing else, from `name.tiff`. Both are removed
/// whatever happens, and `name.png` too if it was not kept.
pub(super) fn keep_converted(
    directory: &Path,
    name: &str,
    bytes: &[u8],
) -> Result<(PathBuf, bool), Failed> {
    let png = directory.join(format!("{name}.png"));
    let file = create_new(&png)?;
    let made = directory.join(format!("{name}-sips.png"));
    let converted = match write_new(&made, []) {
        Ok(()) => {
            let converted = convert_tiff(directory, name, bytes, &made);
            let _ = fs::remove_file(&made);
            converted
        }
        Err(failed) => Err(failed),
    };
    let kept = converted.and_then(|converted| {
        let stripped = strip::strip(ImageKind::Png, &converted).map_err(|_| {
            Failed::Said(
                "The PNG made from the clipboard's TIFF cannot be checked for metadata; nothing is attached"
                    .to_owned(),
            )
        })?;
        fill(file, &png, stripped.pieces())
    });
    match kept {
        Ok(()) => Ok((png, true)),
        Err(failed) => {
            let _ = fs::remove_file(&png);
            Err(failed)
        }
    }
}

/// The PNG `sips` makes at `made` of the TIFF `bytes`, written as `name.tiff` in `directory`,
/// which is removed whatever happens.
fn convert_tiff(
    directory: &Path,
    name: &str,
    bytes: &[u8],
    made: &Path,
) -> Result<Vec<u8>, Failed> {
    let tiff = directory.join(format!("{name}.tiff"));
    write_new(&tiff, [bytes])?;
    let converted = convert(&tiff, made);
    let _ = fs::remove_file(&tiff);
    converted.map_err(Failed::Said)?;
    read_converted(made)
}

/// The PNG `sips` wrote at `path`, a regular file of at most [`MAX_CONVERTED`].
fn read_converted(path: &Path) -> Result<Vec<u8>, Failed> {
    let said = |e: io::Error| Failed::Said(format!("Cannot keep the image: {e}"));
    if !fs::symlink_metadata(path).map_err(said)?.is_file() {
        return Err(Failed::Said(
            "Cannot keep the image: sips did not make a file".to_owned(),
        ));
    }
    let mut png = Vec::new();
    File::open(path)
        .map_err(said)?
        .take(MAX_CONVERTED as u64 + 1)
        .read_to_end(&mut png)
        .map_err(said)?;
    if png.len() > MAX_CONVERTED {
        return Err(Failed::Said(format!(
            "The PNG made from the clipboard's TIFF is over {} MiB; nothing is attached",
            MAX_CONVERTED >> 20
        )));
    }
    Ok(png)
}

/// Converts the TIFF at `tiff` to the PNG at `png` with `sips`, in a child process that is
/// killed after [`CONVERT_TIMEOUT`]. The PNG is made `0600` once it is there.
pub(super) fn convert(tiff: &Path, png: &Path) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err(
            "The clipboard holds only a TIFF, and nothing here converts it to PNG".to_owned(),
        );
    }
    let sips = Executable::absolute(SIPS)
        .map_err(|e| format!("Cannot convert the TIFF to PNG: {SIPS}: {e}"))?;
    let args: [OsString; 6] = [
        "-s".into(),
        "format".into(),
        "png".into(),
        tiff.into(),
        "--out".into(),
        png.into(),
    ];
    let mut child = spawn(&Spawn {
        executable: &sips,
        args: &args,
        cwd: tiff.parent(),
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .map_err(|e| format!("Cannot convert the TIFF to PNG: {e}"))?;
    let deadline = Instant::now() + CONVERT_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(CONVERT_POLL),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Converting the TIFF to PNG took too long".to_owned());
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Cannot convert the TIFF to PNG: {e}"));
            }
        }
    };
    // sips exits 0 having written nothing when it cannot read its input: the file tells.
    let written =
        fs::symlink_metadata(png).is_ok_and(|meta| meta.file_type().is_file() && meta.len() > 0);
    if !status.success() || !written {
        return Err("Could not convert the TIFF to PNG: sips found no image in it".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(png, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("Cannot keep the image: {e}"))?;
    }
    Ok(())
}
