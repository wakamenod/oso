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
//! - A file opens only as a PDF document (ADR 0249): its canonical path, of plain characters,
//!   must name a regular file whose name ends in `.pdf`, as the opener picks the app by the
//!   name. Its path stays out of the spawn line.
//! - The opener is spawned as every child is, with the variables a desktop's opener needs on
//!   top of the base set, its input closed and its output dropped. The caller waits for it off
//!   the UI thread.

use std::ffi::OsString;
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
/// plain characters (ADR 0249). Its path stays out of the spawn line. Reading the path is I/O:
/// the caller calls this off the UI thread, then waits for the opener and reaps it.
///
/// # Errors
///
/// If the file is not one that may open, or the opener cannot be found or started.
pub fn open_file_in_viewer(path: &Path) -> io::Result<Child> {
    let file = viewable(path)?;
    let (executable, inherit) = opener(None)?;
    let args = [file.into_os_string()];
    spawn(&request(&executable, inherit, &args, None, FILE_LOGGED))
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
        BRAVE_LOGGED, FILE_LOGGED, LINK_LOGGED, LOOPBACK_LOGGED, UNLOGGED_LINK_LOGGED,
        loopback_address, may_open, may_open_page, open_file_in_viewer, open_in_brave,
        open_link_unlogged, request, viewable,
    };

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
        let refused = open_file_in_viewer(&root.join("c.txt"))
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
