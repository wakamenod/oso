//! Opening a web address with the system's opener (ADR 0127, step 5a, Q5; ADR 0120's rule for
//! links): `open` on macOS, `xdg-open` from `PATH` elsewhere on Unix, `explorer.exe` on Windows.
//!
//! Must not depend on: what the address is of; the caller decides which may open, and shows it
//! first.
//!
//! - Only an `https` address of plain characters opens: nothing a shell or the opener could
//!   take as an option, a quote or a second argument. The one `http` address that opens is a
//!   page on a loopback port, `http://127.0.0.1:PORT` and a plain path, written here from the
//!   two (ADR 0191).
//! - A web page opens in Brave only on macOS, through `open -b` with Brave's bundle ID, and only
//!   an `http` or `https` address of a URL's own characters but a quote, its address kept out
//!   of the spawn line (ADR 0206, B4f).
//! - A file opens as a PDF document (ADR 0249): its canonical path, of plain characters,
//!   must name a regular file whose name ends in `.pdf`, as the opener picks the app by the
//!   name. Its path stays out of the spawn line, and `xdg-open` is found without the PDF's
//!   project on `PATH`.
//! - A listing's `E` (ADR 0319) has a file or a directory judged ([`judge_external`]) and
//!   opened ([`open_external`]) by the same path rules, and on Linux none of `` $ ` \ " ' ``,
//!   which `xdg-open`, a shell script, could take apart. A program's or a launcher's name, an
//!   executable file and a directory that may be an app are refused; a document, picture,
//!   sound or video, and a directory, are listed; any other file is judged unlisted, which its
//!   one caller opens only after the person's yes. `BROWSER` is not passed on.
//! - The opener is spawned as every child is, with the variables a desktop's opener needs on
//!   top of the base set, its input closed and its output dropped. The caller waits for it off
//!   the UI thread.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::{Child, Executable, Sink, Source, Spawn, spawn};

/// The longest address opened.
const MAX_LINK: usize = 2048;

/// What `xdg-open` needs to find the person's desktop and browser.
#[cfg(all(unix, not(target_os = "macos")))]
const DESKTOP: [&str; 8] = [
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_CURRENT_DESKTOP",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_DIRS",
    "BROWSER",
];

/// What `xdg-open` needs to find the person's desktop for a listed file: [`DESKTOP`] but
/// `BROWSER`, which it puts a file's path into on a desktop it does not know (ADR 0319).
#[cfg(any(all(unix, not(target_os = "macos")), test))]
const FILE_DESKTOP: [&str; 7] = [
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_CURRENT_DESKTOP",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_DIRS",
];

/// Starts the system's opener on `url`, an `https` address, leaving `project` and what is
/// under it out of the `PATH` it is found on and starts its helpers from. The caller waits for
/// it, off the UI thread, and reaps it.
///
/// # Errors
///
/// If `url` is not one that may open, or the opener cannot be found or started.
pub fn open_link(url: &str, project: Option<&Path>) -> io::Result<Child> {
    if !may_open(url) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "only an https address of plain characters opens",
        ));
    }
    start(url, project, LINK_LOGGED)
}

/// As [`open_link`], with the address kept out of the spawn line, which says only that one
/// argument went: for a link that comes from a service's data, as a task's own address in
/// enghi, or from a buffer withheld from agents, as a native session's reply, which stays out
/// of the log (ADR 0191, ADR 0198).
///
/// # Errors
///
/// As [`open_link`]'s.
pub fn open_link_unlogged(url: &str, project: Option<&Path>) -> io::Result<Child> {
    if !may_open(url) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "only an https address of plain characters opens",
        ));
    }
    start(url, project, UNLOGGED_LINK_LOGGED)
}

/// Starts the system's opener on `http://127.0.0.1:PORT` and `path`, a page of a service on
/// this machine's loopback, as [`open_link`] does an `https` address (ADR 0191). The address is
/// written here from `port` and `path`, never taken whole. The caller builds `path` from the
/// service's routes; it must be `/`-led segments of letters, digits, `- . _ ~` and `%` with two
/// hexadecimal digits, none empty, `.` or `..`.
///
/// # Errors
///
/// If `port` is 0, `path` is not such a path, or the opener cannot be found or started.
pub fn open_loopback_link(port: u16, path: &str, project: Option<&Path>) -> io::Result<Child> {
    let Some(url) = loopback_address(port, path) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "only a plain path on a loopback port opens",
        ));
    };
    start(&url, project, LOOPBACK_LOGGED)
}

/// Starts the system's opener on the PDF's file at `path`, followed through links to the file
/// it names, which must be a regular file whose name ends in `.pdf` in any case, its path of
/// plain characters (ADR 0249), leaving `project` and what is under it out of the `PATH` it is
/// found on (ADR 0319, Q8). Its path stays out of the spawn line. Reading the path is I/O: the
/// caller calls this off the UI thread, then waits for the opener and reaps it.
///
/// # Errors
///
/// If the file is not one that may open, or the opener cannot be found or started.
pub fn open_file_in_viewer(path: &Path, project: Option<&Path>) -> io::Result<Child> {
    let file = viewable(path)?;
    let (executable, inherit) = opener(project)?;
    let args = [file.into_os_string()];
    spawn(&request(&executable, inherit, &args, project, FILE_LOGGED))
}

/// The endings of the names a listing's `E` opens without a question (ADR 0319), ASCII case
/// aside: documents (the first [`DOCUMENTS`], which a directory may end in too, as a document
/// package does on macOS), pictures, and sound and video.
const LISTED: [&str; 41] = [
    "pdf", "txt", "md", "csv", "rtf", "epub", "odt", "ods", "odp", "doc", "docx", "xls", "xlsx",
    "ppt", "pptx", "pages", "numbers", "key", //
    "png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "tif", "tiff", "bmp", //
    "mp3", "m4a", "aac", "wav", "flac", "ogg", "opus", "mp4", "m4v", "mov", "mkv", "webm", "avi",
];

/// How many of [`LISTED`] are documents'.
const DOCUMENTS: usize = 18;

/// The endings of programs' and launchers' names on any system, ASCII case aside, which `E`
/// never opens, even after a yes (ADR 0319).
const PROGRAMS: [&str; 54] = [
    "app",
    "command",
    "tool",
    "terminal",
    "workflow",
    "action",
    "fileloc",
    "webloc",
    "inetloc",
    "pkg",
    "mpkg",
    "scpt",
    "scptd",
    "applescript",
    "prefpane",
    "kext",
    "desktop",
    "appimage",
    "run",
    "deb",
    "rpm",
    "jar",
    "exe",
    "com",
    "bat",
    "cmd",
    "scr",
    "pif",
    "lnk",
    "url",
    "hta",
    "js",
    "jse",
    "vbs",
    "vbe",
    "wsf",
    "wsh",
    "ps1",
    "msi",
    "msp",
    "msc",
    "msix",
    "appx",
    "cpl",
    "reg",
    "inf",
    "scf",
    "chm",
    "application",
    "appref-ms",
    "settingcontent-ms",
    "library-ms",
    "search-ms",
    "diagcab",
];

/// Why [`judge_external`] refuses a name of [`PROGRAMS`].
const PROGRAM: &str = "does not open a program or launcher";
/// Why it refuses an executable file.
const EXECUTABLE: &str = "does not open an executable file";
/// Why it refuses a directory that may be an app.
const APP: &str = "does not open what may be an app";
/// Why it refuses a pipe, a socket or a device.
const NOT_FILE: &str = "opens only files and directories";
/// Why it refuses a path the opener cannot be given safely.
const UNSAFE_PATH: &str = "cannot hand this path to the system's opener";
/// Why [`open_external`] refuses what is no longer as it was judged.
const CHANGED: &str = "opens nothing that changed since it was judged";

/// A file or a directory judged for the system's opener by a listing's `E` (ADR 0319): its
/// canonical path, whether it is a directory, and whether its type opens without a question.
/// Only [`judge_external`] makes one, and [`open_external`] judges it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct External {
    path: PathBuf,
    directory: bool,
    listed: bool,
}

impl External {
    /// Whether it is a directory, which opens in the system's file manager.
    pub fn is_directory(&self) -> bool {
        self.directory
    }

    /// Whether it opens without a question: a document, a picture, sound or video, or a
    /// directory.
    pub fn listed(&self) -> bool {
        self.listed
    }

    /// The name of what it is, where its links led, of plain characters; the whole path for a
    /// root.
    pub fn name(&self) -> &str {
        let whole = self.path.to_str().unwrap_or_default();
        self.path
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or(whole)
    }
}

/// Judges `path`, followed through links to where it leads, for a listing's `E` (ADR 0319):
/// refused, listed or unlisted. It reads the path's canonical form and metadata only, and
/// starts nothing: the caller calls it off the UI thread.
///
/// # Errors
///
/// [`io::ErrorKind::InvalidInput`] with why, for what is refused: a program's or a launcher's
/// name, an executable file, a directory that may be an app, a pipe, a socket or a device, or a
/// path the opener cannot be given safely; any other error reading the path.
pub fn judge_external(path: &Path) -> io::Result<External> {
    let refused = |why: &str| io::Error::new(io::ErrorKind::InvalidInput, why.to_owned());
    let file = plain_path(fs::canonicalize(path)?)
        .filter(|file| file.is_absolute() && shell_safe(file))
        .ok_or_else(|| refused(UNSAFE_PATH))?;
    let meta = fs::metadata(&file)?;
    let ending = (file.extension())
        .and_then(OsStr::to_str)
        .map(str::to_ascii_lowercase);
    let among = |list: &[&str]| (ending.as_deref()).is_some_and(|ending| list.contains(&ending));
    if among(&PROGRAMS) {
        return Err(refused(if meta.is_dir() { APP } else { PROGRAM }));
    }
    if meta.is_dir() {
        let plain_name = ending.is_none() || among(&LISTED[..DOCUMENTS]);
        if may_be_app(&file, plain_name) {
            return Err(refused(APP));
        }
        return Ok(External {
            path: file,
            directory: true,
            listed: true,
        });
    }
    if !meta.is_file() {
        return Err(refused(NOT_FILE));
    }
    let listed = among(&LISTED);
    if refused_executable(&meta, listed) {
        return Err(refused(EXECUTABLE));
    }
    Ok(External {
        path: file,
        directory: false,
        listed,
    })
}

/// Starts the system's opener on what `external` judged, once it is judged again the same,
/// leaving `project` and what is under it out of the `PATH` it is found on (ADR 0319). Its path
/// stays out of the spawn line. An unlisted file reaches it only after the person said yes to
/// a question that named it: its one caller keeps that. The caller calls it off the UI thread,
/// then waits for the opener and reaps it.
///
/// # Errors
///
/// What [`judge_external`] gives now, [`io::ErrorKind::InvalidInput`] if it is no longer what
/// was judged, or if the opener cannot be found or started.
pub fn open_external(external: &External, project: Option<&Path>) -> io::Result<Child> {
    unchanged(external, judge_external(&external.path))?;
    let (executable, inherit) = file_opener(project)?;
    let args = [external.path.clone().into_os_string()];
    spawn(&request(&executable, inherit, &args, project, FILE_LOGGED))
}

/// Whether `now`, the judgement made again, is `external`'s.
fn unchanged(external: &External, now: io::Result<External>) -> io::Result<()> {
    if now? == *external {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidInput, CHANGED))
    }
}

/// Whether the directory `directory` may be an app: on macOS, one whose name is not plain (it
/// has an ending that is not a document's) or that holds a `Contents` entry, as the system
/// may take either for a package it launches. A look that fails but for its absence says yes.
fn may_be_app(directory: &Path, plain_name: bool) -> bool {
    cfg!(target_os = "macos")
        && (!plain_name
            || (fs::symlink_metadata(directory.join("Contents")))
                .map_or_else(|error| error.kind() != io::ErrorKind::NotFound, |_| true))
}

/// Whether a file with `meta` is refused as executable: on macOS one with an execute bit whose
/// name is not `listed`, which the system opens in a terminal; on the other Unix systems any
/// with one, as `xdg-open` may go by the content.
fn refused_executable(meta: &fs::Metadata, listed: bool) -> bool {
    #[cfg(unix)]
    let executable = std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let executable = {
        let _ = meta;
        false
    };
    executable && !(listed && cfg!(target_os = "macos"))
}

/// Whether `path` holds nothing `xdg-open`, a shell script, could take apart: none of
/// `` $ ` \ " ' `` on the Unix systems but macOS.
fn shell_safe(path: &Path) -> bool {
    !cfg!(all(unix, not(target_os = "macos")))
        || (path.to_str()).is_some_and(|text| !text.contains(['$', '`', '\\', '"', '\'']))
}

/// The path the opener is given for `path`: canonical, as the opener should open the file its
/// name is checked on, and only a PDF's, of plain characters.
fn viewable(path: &Path) -> io::Result<PathBuf> {
    let refused = |why: &str| io::Error::new(io::ErrorKind::InvalidInput, why.to_owned());
    let file = plain_path(std::fs::canonicalize(path)?)
        .ok_or_else(|| refused("only a path of plain characters opens"))?;
    if !file.is_absolute() {
        return Err(refused("only an absolute path opens"));
    }
    let named_pdf = file
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.len() > 4
                && name
                    .get(name.len() - 4..)
                    .is_some_and(|end| end.eq_ignore_ascii_case(".pdf"))
        });
    if !named_pdf {
        return Err(refused("only a file named .pdf opens"));
    }
    if !std::fs::metadata(&file)?.is_file() {
        return Err(refused("only a regular file opens"));
    }
    Ok(file)
}

/// `path` as the opener may be given it: UTF-8 with no control character; on Windows also no
/// `"` or `,`, which `explorer.exe` takes apart, and a drive's path without the `\\?\` that
/// making it canonical put before it.
fn plain_path(path: PathBuf) -> Option<PathBuf> {
    let text = path.into_os_string().into_string().ok()?;
    if text.chars().any(char::is_control) {
        return None;
    }
    windows_path(text).map(PathBuf::from)
}

#[cfg(windows)]
fn windows_path(text: String) -> Option<String> {
    let text = match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.get(1..3) == Some(r":\") => rest.to_owned(),
        Some(_) => return None,
        None => text,
    };
    (!text.contains(['"', ','])).then_some(text)
}

#[cfg(not(windows))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the same as on Windows, which refuses some"
)]
fn windows_path(text: String) -> Option<String> {
    Some(text)
}

/// Brave's bundle ID, which `open -b` finds it by on macOS (ADR 0206, B4f).
#[cfg(target_os = "macos")]
const BRAVE: &str = "com.brave.Browser";

/// Starts Brave on `url`, a web page's `http` or `https` address, through the system's opener
/// on macOS, its address kept out of the spawn line, as a page's address is the person's
/// browsing (ADR 0206, B4f). The caller waits for it, off the UI thread, and reaps it.
///
/// # Errors
///
/// If `url` is not one that may open in Brave, off macOS, or if the opener cannot be found or
/// started; the opener itself fails if Brave is not installed.
pub fn open_in_brave(url: &str) -> io::Result<Child> {
    if !may_open_page(url) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "only an http or https address of plain characters opens in Brave",
        ));
    }
    in_brave(url)
}

#[cfg(target_os = "macos")]
fn in_brave(url: &str) -> io::Result<Child> {
    let (executable, inherit) = opener(None)?;
    let args = [
        OsString::from("-b"),
        OsString::from(BRAVE),
        OsString::from(url),
    ];
    spawn(&request(&executable, inherit, &args, None, BRAVE_LOGGED))
}

#[cfg(not(target_os = "macos"))]
fn in_brave(_: &str) -> io::Result<Child> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "pages open in Brave on macOS only",
    ))
}

/// Whether `url` may open in Brave: `http://` or `https://`, a host that starts with a letter,
/// a digit or `[`, at most [`MAX_LINK`] bytes, and only what a URL holds unencoded but a quote:
/// letters, digits and `-._~:/?#[]@!$&()*+,;=%`. `open` is a program, with no shell behind it,
/// and the address is its last argument, after `-b` and the ID.
fn may_open_page(url: &str) -> bool {
    let Some(rest) = (url.strip_prefix("https://")).or_else(|| url.strip_prefix("http://")) else {
        return false;
    };
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&()*+,;=%".contains(&b);
    url.len() <= MAX_LINK
        && rest
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'[')
        && url.bytes().all(plain)
}

/// Whether the spawn line logs a link's address: an `https` address is the person's to see
/// there, as before.
const LINK_LOGGED: bool = true;
/// Whether it logs a loopback page's: no, as its path holds a service's ids and names, which
/// stay out of the log (ADR 0191).
const LOOPBACK_LOGGED: bool = false;
/// Whether it logs a link from a service's data: no, as for a loopback page.
const UNLOGGED_LINK_LOGGED: bool = false;
/// Whether it logs a file opened in the system's viewer: no, as a file's path is the
/// person's (ADR 0249).
const FILE_LOGGED: bool = false;
/// Whether it logs a page opened in Brave: no, as it is the person's browsing (B4f).
#[cfg(any(target_os = "macos", test))]
const BRAVE_LOGGED: bool = false;

/// `http://127.0.0.1:PORT` and `path`, if `port` is not 0 and `path` is one
/// [`open_loopback_link`] takes, all of it within [`MAX_LINK`] bytes.
fn loopback_address(port: u16, path: &str) -> Option<String> {
    let segments = path.strip_prefix('/')?;
    let plain = segments.split('/').all(|segment| {
        let bytes = segment.as_bytes();
        let mut at = 0;
        while let Some(&b) = bytes.get(at) {
            if b == b'%' {
                let Some(digits) = bytes.get(at + 1..at + 3) else {
                    return false;
                };
                if !digits.iter().all(u8::is_ascii_hexdigit) || digits.eq_ignore_ascii_case(b"2e") {
                    return false;
                }
                at += 3;
            } else if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                at += 1;
            } else {
                return false;
            }
        }
        !matches!(segment, "" | "." | "..")
    });
    let url = format!("http://127.0.0.1:{port}{path}");
    (port != 0 && plain && url.len() <= MAX_LINK).then_some(url)
}

/// Starts the system's opener on `url`, an address checked to be one that opens, logging it
/// in the spawn line only if `logged`.
fn start(url: &str, project: Option<&Path>, logged: bool) -> io::Result<Child> {
    let (executable, inherit) = opener(project)?;
    let args = [OsString::from(url)];
    spawn(&request(&executable, inherit, &args, project, logged))
}

/// The opener's spawn with `args`, from `inherit` and `project`; `logged` says whether the log
/// line gives the arguments or only their count.
fn request<'a>(
    executable: &'a Executable,
    inherit: &'a [&'a str],
    args: &'a [OsString],
    project: Option<&'a Path>,
    logged: bool,
) -> Spawn<'a> {
    Spawn {
        executable,
        args,
        cwd: None,
        project,
        inherit,
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: logged,
    }
}

/// Whether `url` may open: `https://`, a host, at most [`MAX_LINK`] bytes, and only letters,
/// digits and `-._~:/?#=%&`: no quote, space, backslash, comma, semicolon, `$`, `(` or `!`,
/// which an opener or the shell behind one could take apart.
fn may_open(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~:/?#=%&".contains(&b);
    url.len() <= MAX_LINK
        && rest
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && url.bytes().all(plain)
}

#[cfg(target_os = "macos")]
fn opener(_: Option<&Path>) -> io::Result<(Executable, &'static [&'static str])> {
    Ok((Executable::absolute("/usr/bin/open")?, &[]))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn opener(project: Option<&Path>) -> io::Result<(Executable, &'static [&'static str])> {
    Ok((Executable::from_path("xdg-open", project)?, &DESKTOP))
}

/// The opener for a listed file or directory: [`opener`]'s, without `BROWSER` on the Unix
/// systems but macOS.
#[cfg(all(unix, not(target_os = "macos")))]
fn file_opener(project: Option<&Path>) -> io::Result<(Executable, &'static [&'static str])> {
    Ok((Executable::from_path("xdg-open", project)?, &FILE_DESKTOP))
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn file_opener(project: Option<&Path>) -> io::Result<(Executable, &'static [&'static str])> {
    opener(project)
}

/// `explorer.exe` in the system's directory, never one found on `PATH`.
#[cfg(not(unix))]
fn opener(_: Option<&Path>) -> io::Result<(Executable, &'static [&'static str])> {
    let root = std::env::var_os("SYSTEMROOT")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "SYSTEMROOT is not set"))?;
    let explorer = std::path::PathBuf::from(root).join("explorer.exe");
    Ok((Executable::absolute(explorer)?, &[]))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::super::{Executable, LoggedArgs};
    use super::{
        BRAVE_LOGGED, DOCUMENTS, External, FILE_DESKTOP, FILE_LOGGED, LINK_LOGGED, LISTED,
        LOOPBACK_LOGGED, PROGRAMS, UNLOGGED_LINK_LOGGED, judge_external, loopback_address,
        may_open, may_open_page, open_file_in_viewer, open_in_brave, open_link_unlogged, request,
        unchanged, viewable,
    };

    /// A new directory of its own under the canonical temporary directory, without the `\\?\`
    /// that making it canonical puts before a drive's path on Windows.
    fn scratch(name: &str) -> std::path::PathBuf {
        let canonical = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let canonical = canonical
            .to_str()
            .and_then(|text| text.strip_prefix(r"\\?\"))
            .map_or_else(|| canonical.clone(), std::path::PathBuf::from);
        let root = canonical.join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    /// What `judge_external` makes of `path`: listed, unlisted, or why it refuses.
    fn judged(path: &std::path::Path) -> String {
        match judge_external(path) {
            Ok(external) if external.listed() => "listed".into(),
            Ok(_) => "unlisted".into(),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn e_lists_documents_pictures_sound_and_video_and_asks_about_other_files() {
        // These tests judge only: none of them starts an opener.
        let root = scratch("osoext-files");
        for ending in LISTED {
            for name in [
                format!("a.{ending}"),
                format!("B.{}", ending.to_uppercase()),
            ] {
                std::fs::write(root.join(&name), b"x").unwrap();
                let external = judge_external(&root.join(&name)).unwrap();
                assert!(external.listed() && !external.is_directory(), "{name}");
                assert_eq!(external.name(), name);
            }
        }
        for name in [
            "a.zip", "a.html", "a.svg", "a.docm", "a.psd", "notes", ".pdf", "a.",
        ] {
            std::fs::write(root.join(name), b"x").unwrap();
            assert_eq!(judged(&root.join(name)), "unlisted", "{name}");
        }
        assert_eq!(
            judge_external(&root.join("none.pdf")).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn e_never_opens_a_program_or_a_launcher_by_its_name_or_where_a_link_leads() {
        let root = scratch("osoext-programs");
        for ending in PROGRAMS {
            for name in [
                format!("a.{ending}"),
                format!("report.pdf.{}", ending.to_uppercase()),
            ] {
                std::fs::write(root.join(&name), b"x").unwrap();
                assert_eq!(
                    judged(&root.join(&name)),
                    "does not open a program or launcher",
                    "{name}"
                );
            }
        }
        #[cfg(unix)]
        {
            // A link is judged by where it leads: one named as a document to a program is
            // refused, and one named as a program to a document opens the document.
            std::fs::write(root.join("t.txt"), b"x").unwrap();
            std::os::unix::fs::symlink(root.join("a.command"), root.join("l.pdf")).unwrap();
            std::os::unix::fs::symlink(root.join("t.txt"), root.join("l.command")).unwrap();
            assert_eq!(
                judged(&root.join("l.pdf")),
                "does not open a program or launcher"
            );
            let external = judge_external(&root.join("l.command")).unwrap();
            assert_eq!((external.listed(), external.name()), (true, "t.txt"));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn e_opens_a_plain_directory_and_refuses_one_that_may_be_an_app() {
        let root = scratch("osoext-dirs");
        for name in ["plain", "deck.key", "doc.PAGES"] {
            std::fs::create_dir(root.join(name)).unwrap();
            let external = judge_external(&root.join(name)).unwrap();
            assert!(external.listed() && external.is_directory(), "{name}");
        }
        for name in ["Tool.app", "x.prefPane", "node.js"] {
            std::fs::create_dir(root.join(name)).unwrap();
            assert_eq!(
                judged(&root.join(name)),
                "does not open what may be an app",
                "{name}"
            );
        }
        std::fs::create_dir_all(root.join("bundle/Contents")).unwrap();
        std::fs::create_dir(root.join("lib.d")).unwrap();
        // On macOS another ending, or a `Contents` entry, may make a package the system
        // launches; elsewhere a directory has no such thing.
        let (bundle, ending) = (judged(&root.join("bundle")), judged(&root.join("lib.d")));
        if cfg!(target_os = "macos") {
            assert_eq!(bundle, "does not open what may be an app");
            assert_eq!(ending, "does not open what may be an app");
        } else {
            assert_eq!((bundle.as_str(), ending.as_str()), ("listed", "listed"));
        }
        let top = std::path::Path::new(if cfg!(windows) { r"C:\" } else { "/" });
        if !cfg!(target_os = "macos") || std::fs::symlink_metadata(top.join("Contents")).is_err() {
            let external = judge_external(top);
            assert!(external.is_ok_and(|external| !external.name().is_empty()));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn e_refuses_an_executable_file_and_on_linux_a_path_a_shell_takes_apart() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = scratch("osoext-exec");
        for name in ["run-me", "tool.xyz", "slides.pdf"] {
            std::fs::write(root.join(name), b"#!/bin/sh\n").unwrap();
            let executable = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(root.join(name), executable).unwrap();
        }
        assert_eq!(
            judged(&root.join("run-me")),
            "does not open an executable file"
        );
        assert_eq!(
            judged(&root.join("tool.xyz")),
            "does not open an executable file"
        );
        // On macOS the system goes by a listed name; elsewhere `xdg-open` may go by content.
        let listed = judged(&root.join("slides.pdf"));
        if cfg!(target_os = "macos") {
            assert_eq!(listed, "listed");
        } else {
            assert_eq!(listed, "does not open an executable file");
        }
        for name in ["a$b.pdf", "a`b.pdf", "a\\b.pdf", "a\"b.pdf", "a'b.pdf"] {
            std::fs::write(root.join(name), b"x").unwrap();
            let shell = judged(&root.join(name));
            if cfg!(target_os = "macos") {
                assert_eq!(shell, "listed", "{name}");
            } else {
                assert_eq!(
                    shell, "cannot hand this path to the system's opener",
                    "{name}"
                );
            }
        }
        std::fs::write(root.join("g\nh.pdf"), b"x").unwrap();
        assert_eq!(
            judged(&root.join("g\nh.pdf")),
            "cannot hand this path to the system's opener"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn what_changed_since_it_was_judged_is_not_opened_and_browser_stays_behind() {
        let root = scratch("osoext-changed");
        std::fs::write(root.join("a.txt"), b"x").unwrap();
        let judged: External = judge_external(&root.join("a.txt")).unwrap();
        assert!(unchanged(&judged, judge_external(&root.join("a.txt"))).is_ok());
        std::fs::remove_file(root.join("a.txt")).unwrap();
        std::fs::create_dir(root.join("a.txt")).unwrap();
        let swapped = unchanged(&judged, judge_external(&root.join("a.txt"))).unwrap_err();
        assert_eq!(swapped.kind(), std::io::ErrorKind::InvalidInput);
        std::fs::remove_dir_all(&root).unwrap();
        let gone = unchanged(&judged, judge_external(&root.join("a.txt"))).unwrap_err();
        assert_eq!(gone.kind(), std::io::ErrorKind::NotFound);
        assert!(!FILE_DESKTOP.contains(&"BROWSER"));
        assert_eq!(&LISTED[DOCUMENTS - 1..=DOCUMENTS], ["key", "png"]);
    }

    #[test]
    fn only_a_regular_file_named_pdf_opens_through_its_links_its_path_unlogged() {
        // The opener is given the canonical path, which on Windows loses the `\\?\` that making
        // it canonical puts before a drive's path, as explorer.exe does not take it.
        let canonical = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let canonical = canonical
            .to_str()
            .and_then(|text| text.strip_prefix(r"\\?\"))
            .map_or_else(|| canonical.clone(), std::path::PathBuf::from);
        let root = canonical.join(format!("osopdf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("dir.pdf")).unwrap();
        for name in ["a.pdf", "b.PDF", "c.txt", "d.pdf.command", ".pdf"] {
            std::fs::write(root.join(name), b"%PDF-1.4").unwrap();
        }
        assert_eq!(viewable(&root.join("a.pdf")).unwrap(), root.join("a.pdf"));
        assert_eq!(viewable(&root.join("b.PDF")).unwrap(), root.join("b.PDF"));
        let invalid = |path: &std::path::Path| viewable(path).unwrap_err().kind();
        for name in ["c.txt", "d.pdf.command", ".pdf", "dir.pdf"] {
            assert_eq!(
                invalid(&root.join(name)),
                std::io::ErrorKind::InvalidInput,
                "{name}"
            );
        }
        assert_eq!(
            invalid(&root.join("none.pdf")),
            std::io::ErrorKind::NotFound
        );
        #[cfg(unix)]
        {
            // A link named .pdf to a file that is not is refused; one to a PDF opens the PDF.
            std::os::unix::fs::symlink(root.join("c.txt"), root.join("e.pdf")).unwrap();
            std::os::unix::fs::symlink(root.join("a.pdf"), root.join("f.txt")).unwrap();
            assert_eq!(
                invalid(&root.join("e.pdf")),
                std::io::ErrorKind::InvalidInput
            );
            assert_eq!(viewable(&root.join("f.txt")).unwrap(), root.join("a.pdf"));
            // So is one with a control character in its name.
            std::fs::write(root.join("g\nh.pdf"), b"%PDF").unwrap();
            assert_eq!(
                invalid(&root.join("g\nh.pdf")),
                std::io::ErrorKind::InvalidInput
            );
        }
        let refused = open_file_in_viewer(&root.join("c.txt"), None)
            .map(|_| ())
            .unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput);
        std::fs::remove_dir_all(&root).unwrap();
        let executable = Executable::absolute(std::env::current_exe().unwrap()).unwrap();
        // The marker is a word no checkout path holds: the line logs the
        // test executable's path.
        let file = [OsString::from("/home/someone/zqsecretzq/report.pdf")];
        let opened = request(&executable, &[], &file, None, FILE_LOGGED);
        let shown = format!("{opened:?} {:?}", LoggedArgs(&opened));
        assert!(!shown.contains("zqsecretzq"), "{shown}");
        assert!(shown.contains("[1 arguments not logged]"), "{shown}");
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_path_loses_its_verbatim_prefix_and_refuses_what_explorer_takes_apart() {
        use super::windows_path;
        assert_eq!(
            windows_path(r"\\?\C:\a\b.pdf".into()).as_deref(),
            Some(r"C:\a\b.pdf")
        );
        assert_eq!(windows_path(r"\\?\UNC\host\b.pdf".into()), None);
        assert_eq!(windows_path(r"C:\a,b.pdf".into()), None);
        assert_eq!(windows_path(r#"C:\a"b.pdf"#.into()), None);
    }

    #[test]
    fn a_page_opens_in_brave_only_with_a_web_address_of_plain_characters_unlogged() {
        for url in [
            "https://example.com/",
            "http://localhost:8765/a.html",
            "https://www.google.com/search?q=a+b&hl=en",
            "https://example.com/wiki/A_(b),c;d=e!f*g$h@i",
            "https://[::1]:8443/x",
            "http://127.0.0.1/%E6%97%A5",
        ] {
            assert!(may_open_page(url), "{url}");
        }
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,x",
            "about:blank",
            "chrome://flags",
            "ftp://example.com/",
            "https://",
            "http://-a",
            "https://example.com/a'b",
            "https://example.com/a\"b",
            "https://example.com/a b",
            "https://example.com/a\\b",
            "https://example.com/a`b",
            "https://example.com/a<b>",
            "https://example.com/a{b}|^",
            "https://example.com/\n",
            "https://例え.jp/",
            " https://example.com/",
            "HTTPS://example.com/",
        ] {
            assert!(!may_open_page(url), "{url:?}");
            let refused = open_in_brave(url).map(|_| ()).unwrap_err();
            assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput, "{url:?}");
        }
        assert!(may_open_page(&format!(
            "https://x/{}",
            "a".repeat(2048 - 10)
        )));
        assert!(!may_open_page(&format!("https://x/{}", "a".repeat(2048))));
        let executable = Executable::absolute(std::env::current_exe().unwrap()).unwrap();
        let args = [
            OsString::from("-b"),
            OsString::from("com.brave.Browser"),
            OsString::from("https://example.com/zqsecretzq/12"),
        ];
        let brave = request(&executable, &[], &args, None, BRAVE_LOGGED);
        let shown = format!("{brave:?} {:?}", LoggedArgs(&brave));
        assert!(!shown.contains("zqsecretzq"), "{shown}");
        assert!(shown.contains("[3 arguments not logged]"), "{shown}");
    }

    #[test]
    fn a_link_from_a_service_s_data_stays_out_of_the_spawn_line() {
        let executable = Executable::absolute(std::env::current_exe().unwrap()).unwrap();
        let link = [OsString::from("https://example.com/zqsecretzq/doc/12")];
        let unlogged = request(&executable, &[], &link, None, UNLOGGED_LINK_LOGGED);
        let shown = format!("{unlogged:?} {:?}", LoggedArgs(&unlogged));
        assert!(!shown.contains("zqsecretzq"), "{shown}");
        assert!(shown.contains("[1 arguments not logged]"), "{shown}");
        // It takes only what `open_link` takes, and starts nothing else.
        for url in ["http://example.com/a", "https://x y", "file:///etc/passwd"] {
            let refused = open_link_unlogged(url, None).map(|_| ()).unwrap_err();
            assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput, "{url}");
        }
    }

    #[test]
    fn a_loopback_page_stays_out_of_the_spawn_line_and_a_link_does_not() {
        let executable = Executable::absolute(std::env::current_exe().unwrap()).unwrap();
        let page = [OsString::from("http://127.0.0.1:7777/gtd/clarify/12")];
        let loopback = request(&executable, &[], &page, None, LOOPBACK_LOGGED);
        let shown = format!("{loopback:?} {:?}", LoggedArgs(&loopback));
        assert!(!shown.contains("clarify"), "{shown}");
        assert!(shown.contains("[1 arguments not logged]"), "{shown}");
        let link = [OsString::from("https://github.com/o/r/pull/12")];
        let link = request(&executable, &[], &link, None, LINK_LOGGED);
        assert!(format!("{:?}", LoggedArgs(&link)).contains("pull/12"));
    }

    #[test]
    fn a_loopback_page_is_the_port_and_a_plain_path() {
        assert_eq!(
            loopback_address(7777, "/gtd").as_deref(),
            Some("http://127.0.0.1:7777/gtd")
        );
        assert_eq!(
            loopback_address(1, "/gtd/clarify/12").as_deref(),
            Some("http://127.0.0.1:1/gtd/clarify/12")
        );
        assert_eq!(
            loopback_address(65535, "/wiki/a%2Fb%E6%97%A5-._~").as_deref(),
            Some("http://127.0.0.1:65535/wiki/a%2Fb%E6%97%A5-._~")
        );
        assert_eq!(loopback_address(0, "/gtd"), None);
        for path in [
            "",
            "/",
            "gtd",
            "//gtd",
            "/gtd/",
            "/gtd//x",
            "/gtd/./x",
            "/gtd/../x",
            "/..",
            "/%2e%2E",
            "/%2e",
            "/gtd?x=1",
            "/gtd#x",
            "/gtd x",
            "/gtd\"x",
            "/gtd'x",
            "/gtd;x",
            "/gtd&x",
            "/gtd=x",
            "/gtd:x",
            "/@x",
            "/gtd\\x",
            "/gtd\nx",
            "/%",
            "/%2",
            "/%zz",
            "/gtd/ö",
        ] {
            assert_eq!(loopback_address(7777, path), None, "{path:?}");
        }
        let long = format!("/{}", "a".repeat(2048 - "http://127.0.0.1:65535/".len()));
        assert!(loopback_address(65535, &long).is_some());
        assert_eq!(loopback_address(65535, &format!("{long}a")), None);
    }

    #[test]
    fn only_a_plain_https_address_may_open() {
        assert!(may_open("https://github.com/o/r/pull/12"));
        assert!(may_open("https://ghe.example.com/o/r/pull/3#discussion_r1"));
        assert!(may_open("https://github.com/o/r/pull/3?a=1&b=2"));
        for url in [
            "http://github.com/o/r/pull/12",
            "https://",
            "https://-x",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://github.com/o/r pull",
            "https://github.com/o/r\"pull",
            "https://github.com/o/r'pull",
            "https://github.com/o/r,pull",
            "https://github.com/$(x)",
            "https://github.com/o;r",
            "https://github.com/!x",
            "https://github.com/o/r\\pull",
            "https://github.com/\no",
            "https://github.com/ö",
            " https://github.com",
        ] {
            assert!(!may_open(url), "{url:?}");
        }
        assert!(!may_open(&format!("https://x/{}", "a".repeat(2048))));
    }
}
