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
//! - [`READ_SITES`]: `[browser] agent_read_sites` as the person last said `y` to it, or as it
//!   narrowed since (ADR 0293), each line as `config::read_site_entry` keeps it, replaced whole.
//!   A wider list in `config.toml` asks again. An agent that can write files as the person can
//!   write this file too: it saves the person a question at each start, and is no lock.
//! - [`OWN_EXTENSIONS`]: the person's own extensions they said `y` to (ADR 0311), each line an
//!   ID and an absolute package path apart by a tab, at most [`MOST_OWN_LINES`], replaced
//!   whole. It is no lock either, as [`READ_SITES`] is not.
//! - A thread of its own reads the file once, then applies each change to what the file holds
//!   by then, and writes it whole through a `.part`, so that another instance's changes stay. A
//!   file it could not read is never replaced. The UI thread never waits.
//! - Only a host as `oso_browser::agent_host` gives one is kept: plain ASCII, lowercased, at
//!   most [`MOST_HOST`] bytes, each once, at most [`MOST_HOSTS`] (a list may name fewer); any
//!   other line is dropped.
//! - The agent channel never opens, changes or saves either file, in any build, by any name a
//!   link gives it (`app::agent::sites`).

use std::path::{Path, PathBuf};

use crate::app::agent::sites;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use oso_platform::privacy::PrivateDir;

/// One list of hosts, and its file in `browser/`.
pub(in crate::app::browser) struct List {
    /// The file's name.
    file: &'static str,
    /// Where a write goes first, so that the file is whole or not there.
    part: &'static str,
    /// Its thread's name.
    thread: &'static str,
    /// What the hosts are, for the log.
    what: &'static str,
    /// A line as the file keeps it, if it keeps it.
    entry: fn(&str) -> Option<String>,
    /// The most lines kept.
    most: usize,
}

/// The hosts the person let agents open (`browser_open`).
pub(super) const AGENT_SITES: List = List {
    file: sites::AGENT_SITES.file,
    part: sites::AGENT_SITES.part,
    thread: "oso-agent-sites",
    what: "the hosts agents may open",
    entry: kept,
    most: MOST_HOSTS,
};

/// The hosts the person let agents show them (`browser_show`).
pub(super) const SHOW_SITES: List = List {
    file: sites::SHOW_SITES.file,
    part: sites::SHOW_SITES.part,
    thread: "oso-show-sites",
    what: "the hosts agents may show the person",
    entry: kept,
    most: MOST_HOSTS,
};

/// `[browser] agent_read_sites` as the person said `y` to it (ADR 0293).
pub(super) const READ_SITES: List = List {
    file: sites::READ_SITES.file,
    part: sites::READ_SITES.part,
    thread: "oso-read-sites",
    what: "the sites agents may read the person's pages on",
    entry: |line| crate::config::read_site_entry(line.trim()),
    most: MOST_HOSTS,
};

/// The person's own extensions they said `y` to (ADR 0311).
pub(in crate::app::browser) const OWN_EXTENSIONS: List = List {
    file: sites::OWN_EXTENSIONS.file,
    part: sites::OWN_EXTENSIONS.part,
    thread: "oso-own-extensions",
    what: "the person's own extensions they allowed",
    entry: own_entry,
    most: MOST_OWN_LINES,
};

/// The most lines of [`OWN_EXTENSIONS`] kept.
pub(in crate::app::browser) const MOST_OWN_LINES: usize = 64;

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
    /// The whole list, for [`READ_SITES`].
    Replace(Vec<String>),
}

/// The hosts, as the UI thread holds them.
#[derive(Default)]
pub(in crate::app::browser) struct Remembered {
    hosts: Vec<String>,
    /// What the thread read at its start, until taken.
    read: Option<Receiver<Vec<String>>>,
    jobs: Option<Sender<Job>>,
    /// What the hosts are, for the log.
    what: &'static str,
    /// A line as the file keeps it.
    entry: Option<fn(&str) -> Option<String>>,
    /// The most kept; none said, [`MOST_HOSTS`].
    most: Option<usize>,
}

impl Remembered {
    /// Starts the thread that reads and writes `list`'s file in `directory`, the state
    /// directory's `browser/`. With none, as in tests, nothing is read or written.
    pub(in crate::app::browser) fn start(directory: Option<PathBuf>, list: &'static List) -> Self {
        let unkept = Self {
            what: list.what,
            entry: Some(list.entry),
            most: Some(list.most),
            ..Self::default()
        };
        let Some(directory) = directory else {
            return unkept;
        };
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
                entry: Some(list.entry),
                most: Some(list.most),
            },
            Err(e) => {
                log::warn!("{} will not be kept: {e}", list.what);
                unkept
            }
        }
    }

    /// Takes what the thread read, once it has: true if the hosts changed.
    pub(in crate::app::browser) fn take_read(&mut self) -> bool {
        let Some(read) = &self.read else {
            return false;
        };
        let Ok(found) = read.try_recv() else {
            return false;
        };
        self.read = None;
        let before = self.hosts.len();
        let most = self.most();
        for host in found {
            if !self.hosts.contains(&host) && self.hosts.len() < most {
                self.hosts.push(host);
            }
        }
        self.hosts.len() != before
    }

    /// Whether the file was read, or there is none to read: until then the hosts are not all
    /// known.
    pub(in crate::app::browser) fn is_read(&self) -> bool {
        self.read.is_none()
    }

    /// Replaces every host, here and in the file, with those of `hosts` the file keeps, each
    /// once, at most [`MOST_HOSTS`].
    pub(in crate::app::browser) fn replace(&mut self, hosts: &[String]) {
        let entry = self.entry.unwrap_or(kept);
        let most = self.most();
        let mut wanted: Vec<String> = Vec::new();
        for host in hosts.iter().filter_map(|host| entry(host)) {
            if !wanted.contains(&host) && wanted.len() < most {
                wanted.push(host);
            }
        }
        if wanted != self.hosts {
            self.hosts.clone_from(&wanted);
            self.send(Job::Replace(wanted));
        }
    }

    /// The hosts, in the order they were let.
    pub(in crate::app::browser) fn hosts(&self) -> &[String] {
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
        if self.hosts.len() >= self.most() {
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

    /// The most kept.
    fn most(&self) -> usize {
        self.most.unwrap_or(MOST_HOSTS)
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs
            && jobs.send(job).is_err()
        {
            log::warn!("{} could not be written: their thread ended", self.what);
        }
    }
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

/// A line of [`OWN_EXTENSIONS`] as the file keeps it, if it keeps it: an ID, a tab, and an
/// absolute path with no control character.
fn own_entry(line: &str) -> Option<String> {
    let (id, path) = line.split_once('\t')?;
    let kept = crate::config::is_id(id) && path.starts_with('/') && crate::config::is_package(path);
    kept.then(|| line.to_owned())
}

/// The hosts the file's bytes hold, each once, in order, at most `most`, each line as `entry`
/// keeps it.
fn parse(bytes: &[u8], entry: fn(&str) -> Option<String>, most: usize) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for line in bytes.split(|&b| b == b'\n') {
        let Some(host) = std::str::from_utf8(line).ok().and_then(entry) else {
            continue;
        };
        if !hosts.contains(&host) && hosts.len() < most {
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
    Ok(bytes.map_or_else(Vec::new, |bytes| parse(&bytes, list.entry, list.most)))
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
        Job::Add(host) if !hosts.contains(host) && hosts.len() < list.most => {
            hosts.push(host.clone());
        }
        Job::Remove(host) => hosts.retain(|held| held != host),
        Job::Replace(all) => hosts.clone_from(all),
        Job::Add(_) => return Ok(()),
    }
    let directory = PrivateDir::open(directory)?;
    crate::sessions::record::replace_file(&directory, list.file, list.part, &text(&hosts))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::{
        AGENT_SITES, Job, MOST_HOSTS, MOST_OWN_LINES, OWN_EXTENSIONS, READ_SITES, Remembered,
        SHOW_SITES, apply, kept, parse, read, text,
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
        // What the person said `y` to of `agent_read_sites` is replaced whole, in a file of
        // its own, each line as the setting takes it.
        let all = vec!["*".to_owned()];
        apply(&dir, &READ_SITES, &Job::Replace(all.clone())).unwrap();
        assert_eq!(read(&dir, &READ_SITES).unwrap(), all);
        fs::write(
            dir.join(READ_SITES.file),
            "GitHub.com\n127.0.0.1:8765\nhttps://x/\na:0\n",
        )
        .unwrap();
        assert_eq!(
            read(&dir, &READ_SITES).unwrap(),
            ["github.com", "127.0.0.1:8765"]
        );
        assert_eq!(read(&dir, list).unwrap(), ["localhost", "example.com"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn own_extensions_keep_an_id_a_tab_and_an_absolute_path_at_most_sixty_four() {
        let id = "mkloblkloejdobchdalfekajpjeopmab";
        let bytes = format!(
            "{id}\t/a b/t.crx\n{id}\t/a b/t.crx\n{id} /x.crx\n{id}\tx.crx\n{id}\t~/x.crx\n\
             ABC\t/x.crx\n{id}\t/a\tb\n{id}\t/c.crx\n"
        );
        assert_eq!(
            parse(bytes.as_bytes(), OWN_EXTENSIONS.entry, MOST_OWN_LINES),
            [format!("{id}\t/a b/t.crx"), format!("{id}\t/c.crx")]
        );
        let many: String = (0..MOST_OWN_LINES + 5)
            .map(|i| format!("{id}\t/{i}.crx\n"))
            .collect();
        assert_eq!(
            parse(many.as_bytes(), OWN_EXTENSIONS.entry, OWN_EXTENSIONS.most).len(),
            MOST_OWN_LINES
        );
    }

    #[test]
    fn only_plain_hosts_are_kept_each_once() {
        let bytes = b"docs.rs\nDOCS.rs\n  example.com  \n\nb\xc3\xbccher.example\nevil test\n[::1]\n../x/y\n";
        assert_eq!(
            parse(bytes, kept, MOST_HOSTS),
            ["docs.rs", "example.com", "[::1]"]
        );
        assert_eq!(kept(&"a".repeat(254)), None);
        assert_eq!(
            text(&parse(b"a.example\nb.example", kept, MOST_HOSTS)),
            "a.example\nb.example\n"
        );
        let many: String = (0..MOST_HOSTS + 5)
            .map(|n| format!("h{n}.example\n"))
            .collect();
        assert_eq!(parse(many.as_bytes(), kept, MOST_HOSTS).len(), MOST_HOSTS);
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
        let mut read_sites = Remembered::start(None, &READ_SITES);
        assert!(read_sites.is_read());
        read_sites.replace(&[
            "Docs.RS".to_owned(),
            "bad host".to_owned(),
            "docs.rs".to_owned(),
        ]);
        assert_eq!(read_sites.hosts(), ["docs.rs"]);
    }
}
