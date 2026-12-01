//! The hosts the person let agents open from now on (ADR 0206, "The agent", as amended): each
//! a host an agent's `browser_open` asked about and the person said `y` to, kept in
//! `browser/agent-sites` under the state directory, mode `0600`, one host a line. They go with
//! `[browser] agent_sites` in `config.toml`, which oso never writes, as the author tangles it
//! from a file of their own; each is only itself, not its subdomains.
//!
//! Must not depend on: CEF, the channel or the pages; the agent's part of the browser asks.
//!
//! - A thread of its own reads the file once, then applies each change to what the file holds
//!   by then, and writes it whole through a `.part`, so that another instance's changes stay. A
//!   file it could not read is never replaced. The UI thread never waits.
//! - Only a host as `oso_browser::agent_host` gives one is kept: plain ASCII, lowercased, at
//!   most [`MOST_HOST`] bytes, each once, at most [`MOST_HOSTS`]; any other line is dropped.
//! - The agent channel never opens or saves the file (`is_remembered_file`).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use oso_platform::privacy::PrivateDir;

/// The file's name in `browser/`.
pub(in crate::app) const FILE: &str = "agent-sites";
/// Where a write goes first, so that the file is whole or not there.
const PART: &str = "agent-sites.part";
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
}

impl Remembered {
    /// Starts the thread that reads and writes the file in `directory`, the state directory's
    /// `browser/`. With none, as in tests, nothing is read or written.
    pub(super) fn start(directory: Option<PathBuf>) -> Self {
        let Some(directory) = directory else {
            return Self::default();
        };
        let (found, read) = mpsc::channel();
        let (jobs, waiting) = mpsc::channel();
        let spawned = thread::Builder::new()
            .name("oso-agent-sites".into())
            .spawn(move || run(&directory, &found, &waiting));
        match spawned {
            Ok(_) => Self {
                hosts: Vec::new(),
                read: Some(read),
                jobs: Some(jobs),
            },
            Err(e) => {
                log::warn!("the hosts agents may open will not be kept: {e}");
                Self::default()
            }
        }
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

    /// Whether agents may open `host`.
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
        let before = self.hosts.len();
        self.hosts.retain(|held| held != host);
        let removed = self.hosts.len() != before;
        if removed {
            self.send(Job::Remove(host.to_owned()));
        }
        removed
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs
            && jobs.send(job).is_err()
        {
            log::warn!("the hosts agents may open could not be written: their thread ended");
        }
    }
}

/// Whether `path` is the file, or its `.part`, in `browser/` under the state directory, which
/// the agent channel never opens or saves: an agent would let itself open any site. Read from
/// the path alone, with no I/O, on the UI thread.
pub(in crate::app) fn is_remembered_file(path: &Path) -> bool {
    let named = path
        .file_name()
        .is_some_and(|name| name == FILE || name == PART);
    let in_browser = (path.parent().and_then(Path::file_name)).is_some_and(|dir| dir == "browser");
    let state = oso_platform::privacy::state_dir().map(|state| state.join("browser").join(FILE));
    state.is_some_and(|file| file == path) || (named && in_browser)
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

/// The file's hosts, none if there is none.
fn read(directory: &Path) -> std::io::Result<Vec<String>> {
    let bytes = crate::sessions::record::read_file(directory, FILE, MOST_BYTES)?;
    Ok(bytes.map_or_else(Vec::new, |bytes| parse(&bytes)))
}

/// The thread: reads the file and says what it holds, then applies each change to what the file
/// holds by then. A file it could not read is never written.
fn run(directory: &Path, found: &Sender<Vec<String>>, jobs: &Receiver<Job>) {
    let writable = match read(directory) {
        Ok(hosts) => {
            let _ = found.send(hosts);
            true
        }
        Err(e) => {
            log::warn!("the hosts agents may open could not be read, so they are not written: {e}");
            let _ = found.send(Vec::new());
            false
        }
    };
    for job in jobs {
        if !writable {
            continue;
        }
        if let Err(e) = apply(directory, &job) {
            log::warn!("the hosts agents may open could not be written: {e}");
        }
    }
}

/// Applies `job` to the file as it is now.
fn apply(directory: &Path, job: &Job) -> std::io::Result<()> {
    let mut hosts = read(directory)?;
    match job {
        Job::Add(host) if !hosts.contains(host) && hosts.len() < MOST_HOSTS => {
            hosts.push(host.clone());
        }
        Job::Remove(host) => hosts.retain(|held| held != host),
        Job::Add(_) => return Ok(()),
    }
    let directory = PrivateDir::open(directory)?;
    crate::sessions::record::replace_file(&directory, FILE, PART, &text(&hosts))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::{FILE, Job, MOST_HOSTS, PART, Remembered, apply, kept, parse, read, text};

    #[test]
    fn each_change_goes_to_what_the_file_holds_by_then() {
        let test = std::thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-agent-sites-{}-{test}", std::process::id());
        let dir = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(read(&dir).unwrap().is_empty());
        apply(&dir, &Job::Add("docs.rs".into())).unwrap();
        // Another instance's host, written meanwhile, stays.
        fs::write(dir.join(FILE), "docs.rs\nlocalhost\n").unwrap();
        apply(&dir, &Job::Add("example.com".into())).unwrap();
        apply(&dir, &Job::Remove("docs.rs".into())).unwrap();
        assert_eq!(read(&dir).unwrap(), ["localhost", "example.com"]);
        let mode = fs::metadata(dir.join(FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(!dir.join(PART).exists());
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
        let mut remembered = Remembered::start(None);
        assert!(remembered.add("Example.COM"));
        assert!(remembered.add("example.com"));
        assert!(!remembered.add("bad host"));
        assert_eq!(remembered.hosts(), ["example.com"]);
        assert!(remembered.holds("example.com") && !remembered.holds("www.example.com"));
        assert!(remembered.remove("example.com"));
        assert!(!remembered.remove("example.com"));
        assert!(remembered.hosts().is_empty());
    }
}
