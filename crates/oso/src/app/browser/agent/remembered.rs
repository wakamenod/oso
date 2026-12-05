//! The hosts the person let agents open, or show them, from now on (ADR 0206, "The agent" and
//! "An agent shows the person a page", as amended), each list in a file of its own under the
//! state directory's `browser/`, mode `0600`, one host a line, each host only itself, not its
//! subdomains.
//!
//! Must not depend on: CEF, the channel or the pages; the agent's part of the browser asks.
//!
//! - [`AGENT_SITES`]: each a host an agent's `browser_open` asked about and the person said `y`
//!   to. They go with `[browser] agent_sites` in `config.toml`, which oso never writes, as the
//!   author tangles it from a file of their own.
//! - [`SHOW_SITES`]: each a host an agent's `browser_show` asked about and the person said `y`
//!   to, which later shows open in the person's own signed-in profile unasked. Neither list
//!   lets what the other does: an agent's own pages carry none of the person's sign-ins.
//! - A thread of its own reads the file once, then applies each change to what the file holds
//!   by then, and writes it whole through a `.part`, so that another instance's changes stay. A
//!   file it could not read is never replaced. The UI thread never waits.
//! - Only a host as `oso_browser::agent_host` gives one is kept: plain ASCII, lowercased, at
//!   most [`MOST_HOST`] bytes, each once, at most [`MOST_HOSTS`]; any other line is dropped.
//! - The agent channel never opens or saves either file (`is_remembered_file`), by any name a
//!   link gives it: a buffer is judged again where its path led, and the channel's saves are
//!   checked against `Remembered::files` on their thread (`saver::kept`).

use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use oso_platform::privacy::PrivateDir;

/// One list of hosts, and its file in `browser/`.
pub(super) struct List {
    /// The file's name.
    file: &'static str,
    /// Where a write goes first, so that the file is whole or not there.
    part: &'static str,
    /// Its thread's name.
    thread: &'static str,
    /// What the hosts are, for the log.
    what: &'static str,
}

/// The hosts the person let agents open (`browser_open`).
pub(super) const AGENT_SITES: List = List {
    file: "agent-sites",
    part: "agent-sites.part",
    thread: "oso-agent-sites",
    what: "the hosts agents may open",
};

/// The hosts the person let agents show them (`browser_show`).
pub(super) const SHOW_SITES: List = List {
    file: "show-sites",
    part: "show-sites.part",
    thread: "oso-show-sites",
    what: "the hosts agents may show the person",
};

/// Both lists, whose files the agent channel never opens or saves.
const LISTS: [&List; 2] = [&AGENT_SITES, &SHOW_SITES];

/// `list`'s file and its part in `directory`, the state directory's `browser/`.
fn files_in(directory: &Path, list: &List) -> [PathBuf; 2] {
    [directory.join(list.file), directory.join(list.part)]
}
/// The most bytes of the file read.
const MOST_BYTES: u64 = 256 << 10;
/// The most hosts kept.
pub(super) const MOST_HOSTS: usize = 1_000;
/// The longest host kept, as DNS has it.
const MOST_HOST: usize = 253;

/// A change to the file.
enum Job {
    Add(String),
    Remove(String),
}

/// The hosts, as the UI thread holds them.
#[derive(Default)]
pub(super) struct Remembered {
    hosts: Vec<String>,
    /// What the thread read at its start, until taken.
    read: Option<Receiver<Vec<String>>>,
    jobs: Option<Sender<Job>>,
    /// What the hosts are, for the log.
    what: &'static str,
    /// The list's file and its part, if it is kept in one: the agent channel never saves them.
    files: Vec<PathBuf>,
}

impl Remembered {
    /// Starts the thread that reads and writes `list`'s file in `directory`, the state
    /// directory's `browser/`. With none, as in tests, nothing is read or written.
    pub(super) fn start(directory: Option<PathBuf>, list: &'static List) -> Self {
        let unkept = Self {
            what: list.what,
            ..Self::default()
        };
        let Some(directory) = directory else {
            return unkept;
        };
        let files = files_in(&directory, list).to_vec();
        let (found, read) = mpsc::channel();
        let (jobs, waiting) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name(list.thread.into())
            .spawn(move || run(&directory, list, &found, &waiting));
        match spawned {
            Ok(_) => Self {
                hosts: Vec::new(),
                read: Some(read),
                jobs: Some(jobs),
                what: list.what,
                files,
            },
            Err(e) => {
                log::warn!("{} will not be kept: {e}", list.what);
                // The file is still there to keep agents from.
                Self { files, ..unkept }
            }
        }
    }

    /// The list's file and its part, which the agent channel never saves (ADR 0206).
    pub(super) fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// Takes what the thread read, once it has: true if the hosts changed.
    pub(super) fn take_read(&mut self) -> bool {
        let Some(read) = &self.read else {
            return false;
        };
        let Ok(found) = read.try_recv() else {
            return false;
        };
        self.read = None;
        let before = self.hosts.len();
        for host in found {
            if !self.hosts.contains(&host) && self.hosts.len() < MOST_HOSTS {
                self.hosts.push(host);
            }
        }
        self.hosts.len() != before
    }

    /// The hosts, in the order they were let.
    pub(super) fn hosts(&self) -> &[String] {
        &self.hosts
    }

    /// Whether `host` is kept.
    pub(super) fn holds(&self, host: &str) -> bool {
        self.hosts.iter().any(|held| held == host)
    }

    /// Keeps `host`, here and in the file: false if it is no host to keep, or past
    /// [`MOST_HOSTS`].
    pub(super) fn add(&mut self, host: &str) -> bool {
        let Some(host) = kept(host) else {
            return false;
        };
        if self.holds(&host) {
            return true;
        }
        if self.hosts.len() >= MOST_HOSTS {
            return false;
        }
        self.hosts.push(host.clone());
        self.send(Job::Add(host));
        true
    }

    /// Forgets `host`, here and in the file: false if it was not kept.
    pub(super) fn remove(&mut self, host: &str) -> bool {
        // As the person typed it, perhaps in capitals.
        let Some(host) = kept(host) else {
            return false;
        };
        let before = self.hosts.len();
        self.hosts.retain(|held| *held != host);
        let removed = self.hosts.len() != before;
        if removed {
            self.send(Job::Remove(host));
        }
        removed
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs
            && jobs.send(job).is_err()
        {
            log::warn!("{} could not be written: their thread ended", self.what);
        }
    }
}

/// Whether `path` is either list's file, or its `.part`, in a directory named `browser`, as
/// under the state directory, which the agent channel never opens or saves: an agent would let
/// itself open, or show the person, any site. Read from the path alone, with no I/O, on the UI
/// thread, its name matched after normalising the path, as a disk that ignores case would.
pub(in crate::app) fn is_remembered_file(path: &Path) -> bool {
    let mut parts: Vec<&std::ffi::OsStr> = Vec::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => parts.push(name),
            Component::ParentDir => {
                parts.pop();
            }
            Component::CurDir | Component::RootDir | Component::Prefix(_) => {}
        }
    }
    let [.., dir, name] = parts.as_slice() else {
        return false;
    };
    let is = |name: &std::ffi::OsStr, want: &str| folded(name) == want;
    let named = (LISTS.iter()).any(|list| is(name, list.file) || is(name, list.part));
    named && is(dir, "browser")
}

/// `name` as a disk that ignores case compares it, for names of plain ASCII: ASCII lowercased,
/// and the two other letters that fold into one (U+017F to `s`, U+212A to `k`).
fn folded(name: &std::ffi::OsStr) -> String {
    (name.to_string_lossy().chars())
        .map(|c| match c {
            '\u{17f}' => 's',
            '\u{212a}' => 'k',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

/// `host` as the file keeps it, if it keeps it: what `oso_browser::agent_host` gives.
fn kept(host: &str) -> Option<String> {
    let host = host.trim().to_ascii_lowercase();
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let ipv6 = |c: char| c.is_ascii_hexdigit() || matches!(c, '[' | ']' | ':' | '.');
    let fits = !host.is_empty()
        && host.len() <= MOST_HOST
        && (host.chars().all(plain) || (host.starts_with('[') && host.chars().all(ipv6)));
    fits.then_some(host)
}

/// The hosts the file's bytes hold, each once, in order, at most [`MOST_HOSTS`].
fn parse(bytes: &[u8]) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for line in bytes.split(|&b| b == b'\n') {
        let Some(host) = std::str::from_utf8(line).ok().and_then(kept) else {
            continue;
        };
        if !hosts.contains(&host) && hosts.len() < MOST_HOSTS {
            hosts.push(host);
        }
    }
    hosts
}

/// The file's text for `hosts`.
fn text(hosts: &[String]) -> String {
    hosts.iter().map(|host| format!("{host}\n")).collect()
}

/// `list`'s file's hosts, none if there is none.
fn read(directory: &Path, list: &List) -> std::io::Result<Vec<String>> {
    let bytes = crate::sessions::record::read_file(directory, list.file, MOST_BYTES)?;
    Ok(bytes.map_or_else(Vec::new, |bytes| parse(&bytes)))
}

/// The thread: reads the file and says what it holds, then applies each change to what the file
/// holds by then. A file it could not read is never written.
fn run(directory: &Path, list: &List, found: &Sender<Vec<String>>, jobs: &Receiver<Job>) {
    let writable = match read(directory, list) {
        Ok(hosts) => {
            let _ = found.send(hosts);
            true
        }
        Err(e) => {
            log::warn!(
                "{} could not be read, so they are not written: {e}",
                list.what
            );
            let _ = found.send(Vec::new());
            false
        }
    };
    for job in jobs {
        if !writable {
            continue;
        }
        if let Err(e) = apply(directory, list, &job) {
            log::warn!("{} could not be written: {e}", list.what);
        }
    }
}

/// Applies `job` to `list`'s file as it is now.
fn apply(directory: &Path, list: &List, job: &Job) -> std::io::Result<()> {
    let mut hosts = read(directory, list)?;
    match job {
        Job::Add(host) if !hosts.contains(host) && hosts.len() < MOST_HOSTS => {
            hosts.push(host.clone());
        }
        Job::Remove(host) => hosts.retain(|held| held != host),
        Job::Add(_) => return Ok(()),
    }
    let directory = PrivateDir::open(directory)?;
    crate::sessions::record::replace_file(&directory, list.file, list.part, &text(&hosts))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use super::{
        AGENT_SITES, Job, MOST_HOSTS, Remembered, SHOW_SITES, apply, files_in, is_remembered_file,
        kept, parse, read, text,
    };

    #[test]
    fn each_change_goes_to_what_the_file_holds_by_then() {
        let test = std::thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-agent-sites-{}-{test}", std::process::id());
        let dir = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let list = &AGENT_SITES;
        assert!(read(&dir, list).unwrap().is_empty());
        apply(&dir, list, &Job::Add("docs.rs".into())).unwrap();
        // Another instance's host, written meanwhile, stays.
        fs::write(dir.join(list.file), "docs.rs\nlocalhost\n").unwrap();
        apply(&dir, list, &Job::Add("example.com".into())).unwrap();
        apply(&dir, list, &Job::Remove("docs.rs".into())).unwrap();
        assert_eq!(read(&dir, list).unwrap(), ["localhost", "example.com"]);
        let mode = fs::metadata(dir.join(list.file))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(!dir.join(list.part).exists());
        // The hosts shown to the person are a file of their own: neither list lets the other.
        assert!(read(&dir, &SHOW_SITES).unwrap().is_empty());
        apply(&dir, &SHOW_SITES, &Job::Add("github.com".into())).unwrap();
        assert_eq!(read(&dir, &SHOW_SITES).unwrap(), ["github.com"]);
        assert_eq!(read(&dir, list).unwrap(), ["localhost", "example.com"]);
        let mode = fs::metadata(dir.join(SHOW_SITES.file))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(!dir.join(SHOW_SITES.part).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_plain_hosts_are_kept_each_once() {
        let bytes = b"docs.rs\nDOCS.rs\n  example.com  \n\nb\xc3\xbccher.example\nevil test\n[::1]\n../x/y\n";
        assert_eq!(parse(bytes), ["docs.rs", "example.com", "[::1]"]);
        assert_eq!(kept(&"a".repeat(254)), None);
        assert_eq!(
            text(&parse(b"a.example\nb.example")),
            "a.example\nb.example\n"
        );
        let many: String = (0..MOST_HOSTS + 5)
            .map(|n| format!("h{n}.example\n"))
            .collect();
        assert_eq!(parse(many.as_bytes()).len(), MOST_HOSTS);
    }

    #[test]
    fn a_host_is_added_and_forgotten_here_without_a_file() {
        for list in [&AGENT_SITES, &SHOW_SITES] {
            let mut remembered = Remembered::start(None, list);
            assert!(remembered.add("Example.COM"));
            assert!(remembered.add("example.com"));
            assert!(!remembered.add("bad host"));
            assert!(!remembered.remove("bad host"));
            assert_eq!(remembered.hosts(), ["example.com"]);
            assert!(remembered.holds("example.com") && !remembered.holds("www.example.com"));
            // As the person typed it.
            assert!(remembered.remove(" Example.COM "));
            assert!(!remembered.remove("example.com"));
            assert!(remembered.hosts().is_empty());
        }
    }

    #[test]
    fn both_files_and_their_parts_are_never_saved_for_agents() {
        for list in [&AGENT_SITES, &SHOW_SITES] {
            let files = files_in(Path::new("/x/browser"), list);
            assert!(
                files.iter().all(|file| is_remembered_file(file)),
                "{files:?}"
            );
            assert!(Remembered::start(None, list).files().is_empty());
        }
    }

    #[test]
    fn both_files_and_their_parts_are_the_persons() {
        for name in [
            "agent-sites",
            "agent-sites.part",
            "show-sites",
            "show-sites.part",
        ] {
            assert!(
                is_remembered_file(&Path::new("/x/browser").join(name)),
                "{name}"
            );
            assert!(
                !is_remembered_file(&Path::new("/x/other").join(name)),
                "{name}"
            );
        }
        assert!(!is_remembered_file(Path::new("/x/browser/history")));
        // Neither a way out and back in, nor other letters on a disk that ignores case.
        for path in [
            "/x/browser/profile/../show-sites",
            "/x/browser/./show-sites",
            "/x/other/../browser/agent-sites",
            "/x/Browser/Show-Sites",
            "/x/BROWSER/AGENT-SITES.PART",
            "/x/browser/\u{17f}how-\u{17f}ites",
        ] {
            assert!(is_remembered_file(Path::new(path)), "{path}");
        }
        for path in [
            "/x/browser/show-sites/..",
            "show-sites",
            "/x/browser/show-sites2",
        ] {
            assert!(!is_remembered_file(Path::new(path)), "{path}");
        }
    }
}
