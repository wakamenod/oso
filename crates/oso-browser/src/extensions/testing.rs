//! What the extensions' tests share: packages made for them, of an extension of their own,
//! proved by a stand-in publisher, and of the person's own (ADR 0311), proved by its developer
//! key alone, and a scratch `browser/` directory.
//!
//! Must not depend on: anything but its parent's types.

use std::path::{Path, PathBuf};

use super::Extension;

/// The tests' extension, whose ID its packages' developer key gives.
pub(super) const TEST: Extension = Extension {
    name: "test",
    title: "Test",
    id: "ekjobeobnpmhdhpecmmgflalaefanakf",
};

/// Version 1.2.3, asking for `storage` and every host; `testdata/make.py` made it.
pub(super) const PACKAGE: &[u8] = include_bytes!("testdata/test.crx");
/// Version 1.2.4, asking for `tabs` too.
pub(super) const NEWER: &[u8] = include_bytes!("testdata/test-1.2.4.crx");
/// Version 1.2.5, whose manifest names a `key` of its own.
pub(super) const KEYED: &[u8] = include_bytes!("testdata/test-keyed.crx");

/// The ID the person's own test extension's developer key gives (ADR 0311).
pub(super) const OWN_ID: &str = "mkloblkloejdobchdalfekajpjeopmab";
/// Its version 2.0.0, signed by its developer key alone, asking for native messaging and every
/// host, files among them; `testdata/make.py` made it.
pub(super) const OWN: &[u8] = include_bytes!("testdata/own.crx");
/// Its version 2.0.1, whose manifest names its developer key.
pub(super) const OWN_KEYED: &[u8] = include_bytes!("testdata/own-keyed.crx");

/// The SHA-256 of the stand-in publisher's key.
pub(super) const PUBLISHER: [u8; 32] = [
    0x40, 0xf8, 0x04, 0x57, 0x3e, 0x57, 0x90, 0x5c, 0x4d, 0xee, 0xc0, 0x83, 0x62, 0xe8, 0xfa, 0xf4,
    0xe3, 0x60, 0x86, 0xf5, 0x02, 0x49, 0x35, 0xdd, 0x7f, 0x6a, 0x6d, 0x43, 0xe0, 0x6a, 0x46, 0x89,
];

/// A new directory of a test's own, removed when dropped.
pub(super) struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn new(name: &str) -> Self {
        let mut random = [0_u8; 8];
        oso_platform::random::fill(&mut random).unwrap();
        let dir = std::env::temp_dir().join(format!("oso{name}-{}", crate::fetching::hex(&random)));
        std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
            .create(&dir)
            .unwrap();
        Self(dir)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = crate::fetching::remove_tree(&self.0);
    }
}
