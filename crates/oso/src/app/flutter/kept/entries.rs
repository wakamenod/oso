//! What is kept for each package (ADR 0343, What is kept for each project), as the file keeps it:
//! the device last chosen and the extra arguments last given, each with a stamp, and when they
//! were cleared.
//!
//! Must not depend on: threads, the UI or the disk; `file` reads and writes it.
//!
//! - A package goes by its repository's root and its path in it, so that worktrees share it.
//! - A stamp is in milliseconds since the epoch, but always later than every one this instance
//!   knows, so that the newest of two is told whatever the clock does.
//! - Two instances' entries merge field by field, the newest stamp first; what was chosen up to
//!   a clear, the package's or everyone's, is gone, whichever instance has it.
//! - Arguments that may hold a secret stay in this instance's memory: the file gets a stamp with
//!   none, so that older ones do not come back.
//! - `Debug` gives counts and stamps, never a path, a device or an argument.

use std::cmp::Reverse;
use std::fmt;

use super::super::wire::{MAX_NAME, is_id};
use crate::sessions::spaces::stored::is_plain;

/// The most packages kept, the least recently used dropped first.
pub(super) const MAX_PACKAGES: usize = 200;
/// The most bytes of a package's arguments, in all.
pub(super) const MAX_ARGUMENTS: usize = 4096;
/// The most bytes of a root or of a package's path.
const MAX_PATH: usize = 4096;
/// The latest stamp there may be: the end of the year 9999. A file's later one is corrupt.
const MAX_STAMP: u64 = 253_402_300_799_999;

/// A package: its repository's root, and its directory in it, empty for the root's own.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Package {
    pub(in crate::app) root: String,
    pub(in crate::app) path: String,
}

impl Package {
    /// Whether a file may hold it: an absolute root, and a path that stays in it.
    pub(super) fn may_be_kept(&self) -> bool {
        use std::path::{Component, Path};
        let plain = |text: &str| text.len() <= MAX_PATH && text.chars().all(is_plain);
        plain(&self.root)
            && plain(&self.path)
            && Path::new(&self.root).is_absolute()
            && (Path::new(&self.path).components()).all(|part| matches!(part, Component::Normal(_)))
    }
}

impl fmt::Debug for Package {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Package(..)")
    }
}

/// The device chosen for a package.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::app) struct Chosen {
    pub(in crate::app) id: String,
    pub(in crate::app) name: String,
}

impl Chosen {
    /// Whether it may be kept: its id is given to the tool.
    pub(super) fn may_be_kept(&self) -> bool {
        // A name is at most so many characters, and the mark that it was cut.
        is_id(&self.id) && self.name.len() <= 4 * (MAX_NAME + 1) && self.name.chars().all(is_plain)
    }
}

impl fmt::Debug for Chosen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Chosen(..)")
    }
}

/// What was chosen, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct At<T> {
    pub(super) value: T,
    pub(super) at: u64,
}

/// The extra arguments given: the words, or none after they were emptied.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Arguments {
    pub(super) words: Vec<String>,
    /// They stay out of the file: they may hold a secret.
    pub(super) memory_only: bool,
}

impl fmt::Debug for Arguments {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Arguments({} words)", self.words.len())
    }
}

/// The options that give a value which may be a key or a token: what starts as one counts, as an
/// older tool's `--dart-defines` does.
const GIVE_VALUES: [&str; 3] = ["--dart-define", "--web-define", "--web-header"];
/// The one that starts so and holds only a path.
const FROM_FILE: &str = "--dart-define-from-file";

/// Whether `words` may be written to the file: none is an option that gives a value which may be
/// a secret.
pub(super) fn may_be_written(words: &[String]) -> bool {
    !words.iter().any(|word| {
        let name = word.split('=').next().unwrap_or(word);
        name != FROM_FILE && GIVE_VALUES.iter().any(|option| name.starts_with(option))
    })
}

/// Whether `words` may be kept at all: short enough, and none holding a control character.
pub(super) fn are_arguments(words: &[String]) -> bool {
    // Each with its separator, so that no number of empty words fits.
    words.iter().map(|word| word.len() + 1).sum::<usize>() <= MAX_ARGUMENTS
        && words.iter().all(|word| !word.contains(char::is_control))
}

/// What is kept for one package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) package: Package,
    /// When it was last chosen for or run with.
    pub(super) used: u64,
    /// What was chosen up to then is gone.
    pub(super) cleared: u64,
    pub(super) device: Option<At<Chosen>>,
    pub(super) arguments: Option<At<Arguments>>,
}

impl Entry {
    fn new(package: Package) -> Self {
        Self {
            package,
            used: 0,
            cleared: 0,
            device: None,
            arguments: None,
        }
    }

    /// The newest stamp in it.
    fn newest(&self) -> u64 {
        let device = self.device.as_ref().map_or(0, |device| device.at);
        let arguments = self.arguments.as_ref().map_or(0, |arguments| arguments.at);
        self.used.max(self.cleared).max(device).max(arguments)
    }

    /// Whether the file may hold it.
    pub(super) fn may_be_kept(&self) -> bool {
        self.package.may_be_kept()
            && self.newest() <= MAX_STAMP
            && (self.device.as_ref()).is_none_or(|device| device.value.may_be_kept())
            && (self.arguments.as_ref()).is_none_or(|arguments| {
                let words = &arguments.value.words;
                are_arguments(words) && (arguments.value.memory_only || may_be_written(words))
            })
    }

    /// Takes in another instance's entry of the same package.
    fn merge(&mut self, other: Self) {
        self.used = self.used.max(other.used);
        self.cleared = self.cleared.max(other.cleared);
        newer(&mut self.device, other.device);
        newer(&mut self.arguments, other.arguments);
    }

    /// Drops what was chosen up to its clear, or up to `cleared`, everyone's.
    fn settle(&mut self, cleared: u64) {
        let cleared = self.cleared.max(cleared);
        self.device.take_if(|device| device.at <= cleared);
        self.arguments.take_if(|arguments| arguments.at <= cleared);
    }
}

/// Keeps the newer of two in `ours`; ours, of two at once.
fn newer<T>(ours: &mut Option<At<T>>, theirs: Option<At<T>>) {
    if let Some(theirs) = theirs
        && ours.as_ref().is_none_or(|ours| ours.at < theirs.at)
    {
        *ours = Some(theirs);
    }
}

/// Every package's, the last used first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Entries {
    pub(super) entries: Vec<Entry>,
    /// What was chosen up to then, for any package, is gone.
    pub(super) cleared: u64,
    /// The newest stamp given here.
    last: u64,
}

impl Entries {
    /// What a file holds, settled; a clear that no clock gives is none.
    pub(super) fn read(cleared: u64, entries: Vec<Entry>) -> Self {
        let mut read = Self {
            entries: Vec::new(),
            cleared: if cleared <= MAX_STAMP { cleared } else { 0 },
            last: 0,
        };
        for entry in entries {
            read.take(entry);
        }
        read.settle();
        read
    }

    /// A stamp for `now`, later than every one known.
    fn stamp(&mut self, now: u64) -> u64 {
        let known =
            (self.entries.iter().map(Entry::newest)).fold(self.cleared.max(self.last), u64::max);
        self.last = now.max(known.saturating_add(1)).min(MAX_STAMP);
        self.last
    }

    fn entry(&mut self, package: &Package) -> &mut Entry {
        let at = (self.entries.iter()).position(|entry| entry.package == *package);
        let at = at.unwrap_or_else(|| {
            self.entries.push(Entry::new(package.clone()));
            self.entries.len() - 1
        });
        &mut self.entries[at]
    }

    /// The device chosen for `package`.
    pub(in crate::app) fn device(&self, package: &Package) -> Option<&Chosen> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.package == *package)?;
        entry.device.as_ref().map(|device| &device.value)
    }

    /// The extra arguments last given for `package`, none after they were emptied.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the commands that take arguments, ADR 0343 step 7"
        )
    )]
    pub(in crate::app) fn arguments(&self, package: &Package) -> &[String] {
        (self.entries.iter())
            .find(|entry| entry.package == *package)
            .and_then(|entry| entry.arguments.as_ref())
            .map_or(&[], |arguments| &arguments.value.words)
    }

    /// Notes that the person chose `device` for `package` at `now`; whether it may be kept.
    pub(in crate::app) fn choose(&mut self, package: &Package, device: Chosen, now: u64) -> bool {
        if !(package.may_be_kept() && device.may_be_kept()) {
            return false;
        }
        let at = self.stamp(now);
        let entry = self.entry(package);
        entry.used = at;
        entry.device = Some(At { value: device, at });
        self.settle();
        true
    }

    /// Notes that the person gave `words` for `package` at `now`, `secret` if one was yanked into
    /// them; what became of them.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the commands that take arguments, ADR 0343 step 7"
        )
    )]
    pub(in crate::app) fn give(
        &mut self,
        package: &Package,
        words: Vec<String>,
        secret: bool,
        now: u64,
    ) -> Given {
        if !(package.may_be_kept() && are_arguments(&words)) {
            return Given::Refused;
        }
        let memory_only = secret || !may_be_written(&words);
        let at = self.stamp(now);
        let entry = self.entry(package);
        entry.used = at;
        entry.arguments = Some(At {
            value: Arguments { words, memory_only },
            at,
        });
        self.settle();
        if memory_only {
            Given::MemoryOnly
        } else {
            Given::Kept
        }
    }

    /// Takes out what is kept for `package`, as of `now`; whether anything was.
    pub(in crate::app) fn clear(&mut self, package: &Package, now: u64) -> bool {
        let at = self.stamp(now);
        let entry = self.entry(package);
        let kept = entry.device.is_some() || entry.arguments.is_some();
        entry.cleared = at;
        self.settle();
        kept
    }

    /// Takes out what is kept for every package, as of `now`, and gives how many had anything.
    pub(in crate::app) fn clear_all(&mut self, now: u64) -> usize {
        self.cleared = self.stamp(now);
        let kept = |entry: &&Entry| entry.device.is_some() || entry.arguments.is_some();
        let count = self.entries.iter().filter(kept).count();
        self.entries.clear();
        count
    }

    fn take(&mut self, entry: Entry) {
        if !entry.may_be_kept() {
            return;
        }
        match (self.entries.iter_mut()).find(|ours| ours.package == entry.package) {
            Some(ours) => ours.merge(entry),
            None => self.entries.push(entry),
        }
    }

    /// Takes in what another instance, or the file, has.
    pub(in crate::app) fn merge(&mut self, other: &Self) {
        self.cleared = self.cleared.max(other.cleared);
        self.last = self.last.max(other.last);
        for entry in &other.entries {
            self.take(entry.clone());
        }
        self.settle();
    }

    /// Clears what `other` has for `package`, or for every one with none, whatever its stamps: a
    /// clear takes out what a clock ahead stamped too.
    pub(super) fn clear_of(&mut self, other: &Self, package: Option<&Package>) {
        let newest = |entries: &mut dyn Iterator<Item = &Entry>| {
            entries.map(Entry::newest).max().unwrap_or(0)
        };
        match package {
            None => {
                let theirs = newest(&mut other.entries.iter());
                self.cleared = self.cleared.max(other.cleared).max(theirs);
            }
            Some(package) => {
                let mut of = other
                    .entries
                    .iter()
                    .filter(|entry| entry.package == *package);
                let theirs = newest(&mut of);
                let entry = self.entry(package);
                entry.cleared = entry.cleared.max(theirs);
            }
        }
        self.settle();
    }

    /// Drops what may not stay, as the module says.
    fn settle(&mut self) {
        let cleared = self.cleared;
        for entry in &mut self.entries {
            entry.settle(cleared);
        }
        // One with nothing left but a clear older than everyone's says nothing more.
        self.entries.retain(|entry| {
            entry.device.is_some() || entry.arguments.is_some() || entry.cleared > cleared
        });
        self.entries.sort_by_key(|entry| Reverse(entry.newest()));
        self.entries.truncate(MAX_PACKAGES);
    }
}

/// What became of the arguments given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Given {
    /// They go to the file.
    Kept,
    /// They last until oso quits: they may hold a secret.
    MemoryOnly,
    /// They are too long, or hold a control character, or the package cannot be written.
    Refused,
}

#[cfg(test)]
pub(super) mod tests;
