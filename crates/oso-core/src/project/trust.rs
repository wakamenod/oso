//! The record of trusted projects (ADR 0114): the text of `trusted-projects`, read and written
//! as plain data. Each line is a root's absolute path, a tab, and the root directory's identity:
//! its volume's UUID and inode on macOS, `vol=<uuid> ino=<n>`; its device, inode and birth
//! time on Linux, `dev=<n> ino=<n> born=<n>` (ADR 0285); else its device and inode,
//! `dev=<n> ino=<n>`, as every line was before ADR 0204. Windows, where `std` keeps no stable
//! identity, records the path alone. A line of the other form trusts nothing on this system, so
//! it is skipped and counted.
//!
//! Must not depend on: `buffer`, `editor` or file I/O. The host reads and writes the file on a
//! thread of its own, and this says what its text means.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

use super::{DirIdentity, RootIdentity, parse_uuid, uuid_text};

/// What the file says first, for whoever opens it.
const HEADER: &str =
    "# Projects oso trusts to run their code. Written by oso; delete a line to stop trusting.\n";

/// The roots trusted, each by its path and, where the system has one, its identity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrustList {
    roots: Vec<RootIdentity>,
}

/// A change to the record, a person's or ADR 0204's migration, which the host applies to the
/// file as it is when it writes, so that what was changed there since it was read stays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrustChange {
    /// Trust this root, in place of any line for its path.
    Trust(RootIdentity),
    /// Take out any line for this path.
    Untrust(PathBuf),
    /// Write the line of `root`, of a device and inode, as `root`'s path and `to`, a volume's
    /// identity or one with a birth time: the one migration of ADR 0204 and ADR 0285. Nothing
    /// changes if the record no longer has that very line, so a line taken out meanwhile stays
    /// out, nor if `to` is neither.
    Migrate { root: RootIdentity, to: DirIdentity },
}

/// Why a root cannot be written in the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotRecordable {
    /// Its path is not UTF-8 text.
    NotUtf8,
    /// Its path holds a control character, which a line could not keep, or an invisible one,
    /// which would make a line read as another where it is not boxed.
    Control,
    /// Its path is not absolute, holds `..`, or is not spelled as its components are.
    NotPlain,
}

impl std::fmt::Display for NotRecordable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotUtf8 => "its path is not UTF-8",
            Self::Control => "its path holds a control or invisible character",
            Self::NotPlain => "its path is not a plain absolute one",
        })
    }
}

impl TrustList {
    /// The roots `text` records, and how many lines that are neither blank nor a comment it
    /// could not read, which are skipped.
    pub fn parse(text: &str) -> (Self, usize) {
        let mut list = Self::default();
        let mut seen = HashSet::new();
        let mut skipped = 0;
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            match parse_line(line) {
                Some(root) if seen.insert(root.clone()) => list.roots.push(root),
                Some(_) => {}
                None => skipped += 1,
            }
        }
        (list, skipped)
    }

    /// The file's text: the header, then a line for each root.
    pub fn format(&self) -> String {
        let mut text = HEADER.to_owned();
        for root in &self.roots {
            // A root is recorded only once checked, so its path is UTF-8.
            text.push_str(&root.path.to_string_lossy());
            match root.identity {
                Some(DirIdentity::Device { device, inode }) => {
                    let _ = write!(text, "\tdev={device} ino={inode}");
                }
                Some(DirIdentity::Born {
                    device,
                    inode,
                    born,
                }) => {
                    let _ = write!(text, "\tdev={device} ino={inode} born={born}");
                }
                Some(DirIdentity::Volume { volume, inode }) => {
                    let _ = write!(text, "\tvol={} ino={inode}", uuid_text(volume));
                }
                None => {}
            }
            text.push('\n');
        }
        text
    }

    /// This list with `root` trusted too, in place of any line for its path.
    ///
    /// # Errors
    ///
    /// If its path cannot be written as a line.
    pub(crate) fn with(&self, root: RootIdentity) -> Result<Self, NotRecordable> {
        recordable(&root.path)?;
        let mut list = self.without(&root.path);
        list.roots.push(root);
        Ok(list)
    }

    /// This list with `change` made.
    ///
    /// # Errors
    ///
    /// If a root to trust cannot be written as a line.
    pub fn apply(&self, change: &TrustChange) -> Result<Self, NotRecordable> {
        match change {
            TrustChange::Trust(root) => self.with(root.clone()),
            TrustChange::Untrust(path) => Ok(self.without(path)),
            TrustChange::Migrate { root, to } => Ok(self.migrated(root, *to)),
        }
    }

    /// This list with the line of `root`, of a device and inode, kept as `to`, a volume's
    /// identity or one with a birth time, in its place; unchanged if it has no such line or `to`
    /// is neither.
    fn migrated(&self, root: &RootIdentity, to: DirIdentity) -> Self {
        let from_device = matches!(root.identity, Some(DirIdentity::Device { .. }));
        let to_kept = matches!(to, DirIdentity::Volume { .. } | DirIdentity::Born { .. });
        let mut list = self.clone();
        if !(from_device && to_kept) {
            return list;
        }
        let migrated = RootIdentity {
            path: root.path.clone(),
            identity: Some(to),
        };
        let already = list.roots.contains(&migrated);
        if let Some(at) = list.roots.iter().position(|kept| kept == root) {
            if already {
                list.roots.remove(at);
            } else {
                list.roots[at] = migrated;
            }
        }
        list
    }

    /// This list with no line for `path`, whatever identity it recorded.
    pub(crate) fn without(&self, path: &Path) -> Self {
        let roots = self
            .roots
            .iter()
            .filter(|root| root.path != path)
            .cloned()
            .collect();
        Self { roots }
    }

    /// Whether `root` is trusted: its path and its identity are both recorded, so a directory
    /// made again at the same path is not.
    pub fn trusts(&self, root: &RootIdentity) -> bool {
        self.roots.contains(root)
    }

    /// The paths of the roots trusted, for a claim to be matched against by its words.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.roots.iter().map(|root| root.path.as_path())
    }

    /// The roots trusted, each as its line keeps it, for the host to find the lines ADR 0204
    /// migrates.
    pub fn roots(&self) -> &[RootIdentity] {
        &self.roots
    }

    /// Whether any line records `path`, whatever its identity.
    pub(crate) fn records(&self, path: &Path) -> bool {
        self.paths().any(|known| known == path)
    }
}

/// Whether this system records a root's device and inode, or its path alone.
const RECORDS_IDENTITY: bool = cfg!(unix);

/// A line's root: an absolute path that [`recordable`] passes, then, where the system records
/// them, a tab and `dev=<n> ino=<n>`, `dev=<n> ino=<n> born=<n>` or `vol=<uuid> ino=<n>`. A
/// line of the other form is none.
fn parse_line(line: &str) -> Option<RootIdentity> {
    let (path, identity) = match line.split_once('\t') {
        Some((path, rest)) => (path, Some(parse_identity(rest)?)),
        None => (line, None),
    };
    if identity.is_some() != RECORDS_IDENTITY {
        return None;
    }
    let path = PathBuf::from(path);
    recordable(&path).ok()?;
    Some(RootIdentity { path, identity })
}

fn parse_identity(text: &str) -> Option<DirIdentity> {
    let (first, rest) = text.split_once(' ')?;
    let (ino, born) = match rest.split_once(' ') {
        Some((ino, born)) => (ino, Some(born)),
        None => (rest, None),
    };
    let number = |text: &str, key: &str| {
        let digits = text.strip_prefix(key)?;
        // Digits alone: `parse` would take a sign.
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.parse().ok()
    };
    let inode = number(ino, "ino=")?;
    if let Some(uuid) = first.strip_prefix("vol=") {
        return born.is_none().then_some(DirIdentity::Volume {
            volume: parse_uuid(uuid)?,
            inode,
        });
    }
    let device = number(first, "dev=")?;
    Some(match born {
        Some(born) => DirIdentity::Born {
            device,
            inode,
            born: number(born, "born=")?,
        },
        None => DirIdentity::Device { device, inode },
    })
}

/// Whether `c` is invisible where the file is read outside oso: a bidi control, a zero-width
/// or default-ignorable character, or a line or paragraph separator. The ranges are those
/// `display_map::cell::is_invisible` boxes, which this layer cannot use.
fn is_invisible(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00ad
            | 0x034f
            | 0x061c
            | 0x17b4..=0x17b5
            | 0x180b..=0x180f
            | 0x200b..=0x200f
            | 0x2028..=0x202e
            | 0x2060..=0x206f
            | 0x3164
            | 0xfe00..=0xfe0f
            | 0xfeff
            | 0xffa0
            | 0xfff0..=0xfffb
            | 0x1bca0..=0x1bca3
            | 0x1d173..=0x1d17a
            | 0xe0000..=0xe0fff
    )
}

/// Whether `path` can be a line: UTF-8 with no control character, absolute, with no `..`, and
/// spelled as its components are, with no `.`, doubled separator or final one, so that it
/// reads one way only.
fn recordable(path: &Path) -> Result<(), NotRecordable> {
    let text = path.to_str().ok_or(NotRecordable::NotUtf8)?;
    if text.chars().any(|c| c.is_control() || is_invisible(c)) {
        return Err(NotRecordable::Control);
    }
    let components: PathBuf = path.components().collect();
    let plain = components.as_os_str() == path.as_os_str()
        && path
            .components()
            .all(|component| component != Component::ParentDir);
    if !path.is_absolute() || !plain {
        return Err(NotRecordable::NotPlain);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A root of a device and inode, as every line was before ADR 0204.
    fn root(path: &str, identity: Option<(u64, u64)>) -> RootIdentity {
        RootIdentity {
            path: PathBuf::from(path),
            identity: identity.map(|(device, inode)| DirIdentity::Device { device, inode }),
        }
    }

    /// A UUID with its sixteen bytes counting up from `first`.
    #[cfg(unix)]
    fn uuid(first: u8) -> [u8; 16] {
        std::array::from_fn(|at| first.wrapping_add(u8::try_from(at).unwrap()))
    }

    /// A root of a volume and inode (ADR 0204).
    #[cfg(unix)]
    fn on_volume(path: &str, volume: [u8; 16], inode: u64) -> RootIdentity {
        RootIdentity {
            path: PathBuf::from(path),
            identity: Some(DirIdentity::Volume { volume, inode }),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_volume_line_reads_back_in_one_spelling_only() {
        let volume = [
            0x96, 0xd0, 0xce, 0xc6, 0xe8, 0x63, 0x4c, 0x0b, 0x8b, 0xff, 0x3f, 0x50, 0xf6, 0x73,
            0x17, 0x56,
        ];
        let list = TrustList::default()
            .with(on_volume("/w/oso", volume, 48_211_907))
            .unwrap()
            .with(root("/w/old", Some((1, 2))))
            .unwrap();
        let text = list.format();
        assert_eq!(
            text,
            format!(
                "{HEADER}/w/oso\tvol=96d0cec6-e863-4c0b-8bff-3f50f6731756 ino=48211907\n\
                 /w/old\tdev=1 ino=2\n"
            )
        );
        assert_eq!(TrustList::parse(&text), (list, 0));
        let unread = "/w/a\tvol=96D0CEC6-E863-4C0B-8BFF-3F50F6731756 ino=1\n\
                      /w/a\tvol=96d0cec6e8634c0b8bff3f50f6731756 ino=1\n\
                      /w/a\tvol={96d0cec6-e863-4c0b-8bff-3f50f6731756} ino=1\n\
                      /w/a\tvol=96d0cec6-e863-4c0b-8bff-3f50f673175 ino=1\n\
                      /w/a\tvol=96d0cec6-e863-4c0b-8bff-3f50f67317566 ino=1\n\
                      /w/a\tvol=96d0cec6+e863-4c0b-8bff-3f50f6731756 ino=1\n\
                      /w/a\tvol=96d0cec6-e863-4c0b-8bff-3f50f673175g ino=1\n\
                      /w/a\tvol=96d0cec6-e863-4c0b-8bff-3f50f6731756\n\
                      /w/a\tvol=96d0cec6-e863-4c0b-8bff-3f50f6731756 ino=-1\n\
                      /w/a\tino=1 vol=96d0cec6-e863-4c0b-8bff-3f50f6731756\n";
        let (list, skipped) = TrustList::parse(unread);
        assert_eq!((list.roots().len(), skipped), (0, 10));
    }

    /// A root of a device, inode and birth time (ADR 0285).
    #[cfg(unix)]
    fn born(path: &str, device: u64, inode: u64, born: u64) -> RootIdentity {
        RootIdentity {
            path: PathBuf::from(path),
            identity: Some(DirIdentity::Born {
                device,
                inode,
                born,
            }),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_birth_time_line_reads_back_and_trusts_only_that_birth() {
        let list = TrustList::default()
            .with(born("/w/oso", 2049, 7, 1_765_512_000_123_456_789))
            .unwrap();
        let text = list.format();
        assert_eq!(
            text,
            format!("{HEADER}/w/oso\tdev=2049 ino=7 born=1765512000123456789\n")
        );
        assert_eq!(TrustList::parse(&text), (list.clone(), 0));
        assert!(list.trusts(&born("/w/oso", 2049, 7, 1_765_512_000_123_456_789)));
        assert!(
            !list.trusts(&born("/w/oso", 2049, 7, 1_765_512_000_123_456_790)),
            "made again with the same inode"
        );
        assert!(
            !list.trusts(&root("/w/oso", Some((2049, 7)))),
            "a device alone is not a birth"
        );
        let unread = "/w/a\tdev=1 ino=2 born=\n\
                      /w/a\tdev=1 ino=2 born=-3\n\
                      /w/a\tdev=1 ino=2 born=3 x=4\n\
                      /w/a\tdev=1 ino=2 made=3\n\
                      /w/a\tdev=1 born=3 ino=2\n\
                      /w/a\tdev=1 ino=2 born=18446744073709551616\n";
        let (list, skipped) = TrustList::parse(&format!(
            "{unread}/w/a\tvol={} ino=1 born=3\n",
            uuid_text(uuid(1))
        ));
        assert_eq!((list.roots().len(), skipped), (0, 7));
    }

    #[cfg(unix)]
    #[test]
    fn a_device_line_migrates_to_its_birth_time() {
        let old = root("/w/oso", Some((2049, 7)));
        let to = DirIdentity::Born {
            device: 2049,
            inode: 7,
            born: 5,
        };
        let list = TrustList::default().with(old.clone()).unwrap();
        let migrate = TrustChange::Migrate {
            root: old.clone(),
            to,
        };
        let migrated = list.apply(&migrate).unwrap();
        assert_eq!(migrated.roots(), [born("/w/oso", 2049, 7, 5)]);
        assert_eq!(migrated.apply(&migrate).unwrap(), migrated, "once only");
        let from_born = TrustChange::Migrate {
            root: born("/w/oso", 2049, 7, 5),
            to: DirIdentity::Born {
                device: 2049,
                inode: 7,
                born: 6,
            },
        };
        assert_eq!(
            migrated.apply(&from_born).unwrap(),
            migrated,
            "a birth time is never replaced"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_root_is_trusted_by_the_kind_of_identity_its_line_keeps() {
        let (list, _) = TrustList::parse(&format!(
            "/w/oso\tvol={} ino=7\n/w/old\tdev=1 ino=7\n",
            uuid_text(uuid(1))
        ));
        assert!(list.trusts(&on_volume("/w/oso", uuid(1), 7)));
        assert!(
            !list.trusts(&on_volume("/w/oso", uuid(2), 7)),
            "another volume"
        );
        assert!(!list.trusts(&on_volume("/w/oso", uuid(1), 8)), "made again");
        assert!(
            !list.trusts(&root("/w/oso", Some((1, 7)))),
            "a device is no volume"
        );
        assert!(list.trusts(&root("/w/old", Some((1, 7)))));
        assert!(
            !list.trusts(&on_volume("/w/old", uuid(1), 7)),
            "not migrated yet"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_migration_rewrites_only_the_very_line_it_was_given() {
        let old = root("/w/oso", Some((16_777_234, 7)));
        let to = DirIdentity::Volume {
            volume: uuid(1),
            inode: 7,
        };
        let list = TrustList::default()
            .with(root("/w/x", Some((1, 1))))
            .unwrap()
            .with(old.clone())
            .unwrap();
        let migrate = TrustChange::Migrate {
            root: old.clone(),
            to,
        };
        let migrated = list.apply(&migrate).unwrap();
        assert!(migrated.trusts(&on_volume("/w/oso", uuid(1), 7)));
        assert!(!migrated.trusts(&old));
        assert_eq!(
            migrated.roots()[0],
            root("/w/x", Some((1, 1))),
            "in its place"
        );
        assert_eq!(migrated.apply(&migrate).unwrap(), migrated, "once only");
        // Taken out, or trusted again as another directory, meanwhile: it stays so.
        let untrusted = list.without(Path::new("/w/oso"));
        assert_eq!(untrusted.apply(&migrate).unwrap(), untrusted);
        let again = list.with(root("/w/oso", Some((16_777_232, 9)))).unwrap();
        assert_eq!(again.apply(&migrate).unwrap(), again);
        // A volume line is never migrated, nor a line to a device.
        let volume = TrustList::default()
            .with(on_volume("/w/oso", uuid(3), 7))
            .unwrap();
        let from_volume = TrustChange::Migrate {
            root: on_volume("/w/oso", uuid(3), 7),
            to,
        };
        assert_eq!(volume.apply(&from_volume).unwrap(), volume);
        let to_device = TrustChange::Migrate {
            root: old,
            to: DirIdentity::Device {
                device: 16_777_232,
                inode: 7,
            },
        };
        assert_eq!(list.apply(&to_device).unwrap(), list);
    }

    #[cfg(unix)]
    #[test]
    fn a_migration_onto_a_line_already_there_leaves_one() {
        let old = root("/w/oso", Some((1, 7)));
        let to = DirIdentity::Volume {
            volume: uuid(1),
            inode: 7,
        };
        let text = format!(
            "/w/oso\tdev=1 ino=7\n/w/oso\tvol={} ino=7\n",
            uuid_text(uuid(1))
        );
        let (list, _) = TrustList::parse(&text);
        let migrated = list.apply(&TrustChange::Migrate { root: old, to }).unwrap();
        assert_eq!(migrated.roots(), [on_volume("/w/oso", uuid(1), 7)]);
    }

    #[cfg(unix)]
    #[test]
    fn what_is_written_reads_back() {
        let list = TrustList::default()
            .with(root("/w/oso", Some((16_777_230, 48_211_907))))
            .unwrap()
            .with(root("/w/other", Some((1, 2))))
            .unwrap();
        let text = list.format();
        assert_eq!(
            text,
            format!("{HEADER}/w/oso\tdev=16777230 ino=48211907\n/w/other\tdev=1 ino=2\n")
        );
        assert_eq!(TrustList::parse(&text), (list, 0));
        let (_, skipped) = TrustList::parse("/w/no-identity\n");
        assert_eq!(skipped, 1, "a path alone trusts nothing here");
    }

    #[cfg(unix)]
    #[test]
    fn a_root_is_trusted_only_by_its_path_and_identity_both() {
        let (list, _) = TrustList::parse("/w/oso\tdev=1 ino=7\n");
        assert!(list.trusts(&root("/w/oso", Some((1, 7)))));
        assert!(!list.trusts(&root("/w/oso", Some((1, 8)))), "made again");
        assert!(!list.trusts(&root("/w/oso", None)));
        assert!(!list.trusts(&root("/w/oso/sub", Some((1, 7)))));
        assert!(list.records(Path::new("/w/oso")));
    }

    #[cfg(unix)]
    #[test]
    fn a_line_it_cannot_read_is_skipped_and_counted() {
        let text = "# a comment\n\
                    \n\
                    /w/a\tdev=1 ino=2\n\
                    relative\tdev=1 ino=2\n\
                    /w/../etc\tdev=1 ino=2\n\
                    /w/b\tdev=1\n\
                    /w/b\tdev=-1 ino=2\n\
                    /w/b\tdev=+1 ino=2\n\
                    /w/b\tdev=1 ino=2 more\n\
                    /w/b\tino=2 dev=1\n\
                    /w/b\tdev=1 ino=99999999999999999999\n\
                    /w/c\tdev=1 ino=3\r\n\
                    /w/a\tdev=1 ino=2\n";
        let (list, skipped) = TrustList::parse(text);
        assert_eq!(skipped, 8);
        let paths: Vec<&Path> = list.paths().collect();
        assert_eq!(paths, [Path::new("/w/a"), Path::new("/w/c")]);
    }

    #[cfg(unix)]
    #[test]
    fn a_path_a_line_cannot_keep_is_refused() {
        use std::os::unix::ffi::OsStrExt;
        let list = TrustList::default();
        let not_utf8 = PathBuf::from(std::ffi::OsStr::from_bytes(b"/w/\xFF"));
        let refused = |path: PathBuf| {
            list.with(RootIdentity {
                path,
                identity: None,
            })
        };
        assert_eq!(refused(not_utf8), Err(NotRecordable::NotUtf8));
        for path in [
            "/w/a\tdev=1 ino=2",
            "/w/a\nb",
            "/w/\u{85}",
            "/w/\u{202e}oso",
            "/w/o\u{200b}so",
            "/w/a\u{2028}b",
        ] {
            assert_eq!(
                refused(PathBuf::from(path)),
                Err(NotRecordable::Control),
                "{path:?}"
            );
        }
        for path in ["w/a", "/w/../a", "/w/./a", "/w//a", "/w/a/"] {
            assert_eq!(
                refused(PathBuf::from(path)),
                Err(NotRecordable::NotPlain),
                "{path}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn trusting_again_replaces_and_untrusting_removes_any_identity() {
        let list = TrustList::default()
            .with(root("/w/oso", Some((1, 7))))
            .unwrap()
            .with(root("/w/oso", Some((1, 9))))
            .unwrap();
        assert_eq!(list.paths().count(), 1);
        assert!(list.trusts(&root("/w/oso", Some((1, 9)))));
        let list = list.without(Path::new("/w/oso"));
        assert_eq!(list, TrustList::default());
        assert_eq!(list.format(), HEADER);
    }

    /// Windows records the path alone, as `std` keeps a directory's identity unstable there.
    #[cfg(windows)]
    #[test]
    fn windows_records_the_path_alone() {
        let list = TrustList::default().with(root(r"C:\w\oso", None)).unwrap();
        let text = list.format();
        assert_eq!(text, format!("{HEADER}C:\\w\\oso\n"));
        assert_eq!(TrustList::parse(&text), (list.clone(), 0));
        assert!(list.trusts(&root(r"C:\w\oso", None)));
        assert!(list.with(root(r"\w\oso", None)).is_err(), "no drive");
        let (_, skipped) = TrustList::parse("C:\\w\\oso\tdev=1 ino=2\n");
        assert_eq!(skipped, 1, "an identity trusts nothing here");
    }
}
