//! A listing's order (ADR 0134): `.` and `..` first, then, with `--group-directories-first`,
//! directories and the links that lead to one before the rest; in each, by what the switches
//! ask (`switches::Order`): by name ignoring ASCII case and then by bytes, by time, newest first,
//! by size, largest first, by extension, or by version, ties by name, and `-r` reversed.
//!
//! Must not depend on: `app`, `dispatch`, `commands` or the file system.

use std::cmp::Ordering;
use std::time::SystemTime;

use super::Row;
use super::build::Entry;
use super::switches::{Key, Order};

/// What an entry or a row is ordered by.
pub(super) trait Keyed {
    fn enters(&self) -> bool;
    fn modified(&self) -> Option<SystemTime>;
    fn len(&self) -> u64;
    fn name(&self) -> &[u8];
}

impl Keyed for Entry {
    fn enters(&self) -> bool {
        Entry::enters(self)
    }

    fn modified(&self) -> Option<SystemTime> {
        self.modified
    }

    fn len(&self) -> u64 {
        self.len
    }

    fn name(&self) -> &[u8] {
        self.name.as_encoded_bytes()
    }
}

impl Keyed for Row {
    fn enters(&self) -> bool {
        self.enters
    }

    fn modified(&self) -> Option<SystemTime> {
        self.modified
    }

    fn len(&self) -> u64 {
        self.len
    }

    fn name(&self) -> &[u8] {
        self.name.as_encoded_bytes()
    }
}

/// Orders `entries`, which hold neither `.` nor `..`.
pub(super) fn sort(entries: &mut [Entry], order: Order) {
    entries.sort_unstable_by(|a, b| compare(a, b, order));
}

/// Where `a` goes before `b`, by `order`. A total order.
pub(super) fn compare<K: Keyed>(a: &K, b: &K, order: Order) -> Ordering {
    let groups = if order.grouped {
        b.enters().cmp(&a.enters())
    } else {
        Ordering::Equal
    };
    let within = match order.key {
        Key::Name => Ordering::Equal,
        // Newest first, and an unknown time last.
        Key::Date => b.modified().cmp(&a.modified()),
        Key::Size => b.len().cmp(&a.len()),
        Key::Extension => extension(a.name()).cmp(extension(b.name())),
        Key::Version => by_version(a.name(), b.name()),
    }
    .then_with(|| by_name(a, b));
    groups.then(if order.reverse {
        within.reverse()
    } else {
        within
    })
}

/// By name ignoring ASCII case, then by bytes, so that the order is total.
fn by_name<K: Keyed>(a: &K, b: &K) -> Ordering {
    let (a, b) = (a.name(), b.name());
    let folded = a
        .iter()
        .map(u8::to_ascii_lowercase)
        .cmp(b.iter().map(u8::to_ascii_lowercase));
    folded.then_with(|| a.cmp(b))
}

/// A name's extension, from its last `.` on, as GNU `ls -X` takes it; none sorts first.
fn extension(name: &[u8]) -> &[u8] {
    name.iter()
        .rposition(|byte| *byte == b'.')
        .map_or(&[][..], |dot| &name[dot..])
}

/// Names with each run of digits compared as a number, as `ls -v` mostly does: `f2` before
/// `f10`. A run with more leading zeros goes first among equal numbers, so the order stays
/// total with [`by_name`] after it.
fn by_version(a: &[u8], b: &[u8]) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        match (a.first(), b.first()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (x_run, x_rest) = split_digits(a);
                let (y_run, y_rest) = split_digits(b);
                let (x_num, y_num) = (trim_zeros(x_run), trim_zeros(y_run));
                let by_number = x_num
                    .len()
                    .cmp(&y_num.len())
                    .then_with(|| x_num.cmp(y_num))
                    .then_with(|| y_run.len().cmp(&x_run.len()));
                if by_number != Ordering::Equal {
                    return by_number;
                }
                (a, b) = (x_rest, y_rest);
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(y);
                }
                (a, b) = (&a[1..], &b[1..]);
            }
        }
    }
}

/// The leading run of ASCII digits of `bytes`, and what follows it.
fn split_digits(bytes: &[u8]) -> (&[u8], &[u8]) {
    let end = bytes
        .iter()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(bytes.len());
    bytes.split_at(end)
}

/// `digits` without its leading zeros.
fn trim_zeros(digits: &[u8]) -> &[u8] {
    let start = digits
        .iter()
        .position(|byte| *byte != b'0')
        .unwrap_or(digits.len());
    &digits[start..]
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use oso_platform::file_meta::EntryKind;

    use super::super::build::{Entry, Leads};
    use super::super::switches::{Key, Order};
    use super::sort;

    fn entry(name: &str, kind: EntryKind, age: u64) -> Entry {
        Entry {
            name: name.into(),
            kind,
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age)),
            ..Entry::default()
        }
    }

    fn by(key: Key) -> Order {
        Order {
            key,
            ..Order::default()
        }
    }

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.to_str().unwrap()).collect()
    }

    #[test]
    fn directories_come_first_then_names_ignoring_case() {
        let mut entries = vec![
            entry("b.md", EntryKind::File, 0),
            entry("Zeta", EntryKind::Directory, 0),
            entry("A.md", EntryKind::File, 0),
            entry("a.md", EntryKind::File, 0),
            entry(".env", EntryKind::File, 0),
            entry("alpha", EntryKind::Directory, 0),
        ];
        let mut to_dir = entry("link", EntryKind::Link, 0);
        to_dir.leads = Leads::Directory;
        entries.push(to_dir);
        sort(&mut entries, Order::default());
        assert_eq!(
            names(&entries),
            ["alpha", "link", "Zeta", ".env", "A.md", "a.md", "b.md"]
        );
    }

    #[test]
    fn by_time_the_newest_comes_first() {
        let mut entries = vec![
            entry("old", EntryKind::File, 300),
            entry("new", EntryKind::File, 1),
            entry("dir", EntryKind::Directory, 500),
            entry("mid", EntryKind::File, 100),
        ];
        entries[3].modified = None;
        sort(&mut entries, by(Key::Date));
        assert_eq!(names(&entries), ["dir", "new", "old", "mid"]);
    }

    #[test]
    fn by_size_by_extension_and_by_version_ties_go_by_name() {
        let sized = |name: &str, len: u64| Entry {
            len,
            ..entry(name, EntryKind::File, 0)
        };
        let mut entries = vec![
            sized("b", 10),
            sized("a", 10),
            sized("big", 99),
            sized("c", 1),
        ];
        sort(&mut entries, by(Key::Size));
        assert_eq!(names(&entries), ["big", "a", "b", "c"]);
        let mut entries: Vec<Entry> = ["b.rs", "a.md", "none", "c.md", ".env", "x.tar.gz"]
            .into_iter()
            .map(|name| sized(name, 0))
            .collect();
        sort(&mut entries, by(Key::Extension));
        assert_eq!(
            names(&entries),
            ["none", ".env", "x.tar.gz", "a.md", "c.md", "b.rs"]
        );
        let mut entries: Vec<Entry> = ["f10", "f2", "f02", "f1a", "g", "f"]
            .into_iter()
            .map(|name| sized(name, 0))
            .collect();
        sort(&mut entries, by(Key::Version));
        assert_eq!(names(&entries), ["f", "f1a", "f02", "f2", "f10", "g"]);
    }

    #[test]
    fn r_reverses_each_group_and_no_grouping_mixes_directories_in() {
        let mut entries = vec![
            entry("b", EntryKind::File, 0),
            entry("a", EntryKind::Directory, 0),
            entry("c", EntryKind::Directory, 0),
        ];
        let reversed = Order {
            reverse: true,
            ..Order::default()
        };
        sort(&mut entries, reversed);
        assert_eq!(names(&entries), ["c", "a", "b"]);
        let mixed = Order {
            grouped: false,
            ..Order::default()
        };
        sort(&mut entries, mixed);
        assert_eq!(names(&entries), ["a", "b", "c"]);
    }
}
