//! oso's dev-only probe extension (ADR 0206, B5b): in a dev build, `[browser] extensions` may
//! name `oso-probe`, an extension of oso's own from oso-browser's test data that tries what an
//! extension may open and read outside oso's pages, proved by a stand-in publisher that only dev
//! builds know. A release build has neither the probe nor that publisher, which `just
//! release-safety` checks.
//!
//! Must not depend on: the pages or CEF; this only names the probe.

use oso_browser::extensions::Probe;

/// The probe's name in `[browser] extensions`.
#[cfg(feature = "dev")]
const NAME: &str = "oso-probe";

#[cfg(feature = "dev")]
const PROBE: Probe = Probe {
    extension: oso_browser::extensions::Extension {
        name: NAME,
        title: "oso probe",
        id: "igeikjelcenconobjbglhikgaennhdee",
    },
    // The SHA-256 of the stand-in publisher's key of oso-browser's test packages.
    publisher: [
        0x40, 0xf8, 0x04, 0x57, 0x3e, 0x57, 0x90, 0x5c, 0x4d, 0xee, 0xc0, 0x83, 0x62, 0xe8, 0xfa,
        0xf4, 0xe3, 0x60, 0x86, 0xf5, 0x02, 0x49, 0x35, 0xdd, 0x7f, 0x6a, 0x6d, 0x43, 0xe0, 0x6a,
        0x46, 0x89,
    ],
    version: "1.0",
    package: include_bytes!("../../../../oso-browser/src/extensions/testdata/probe.crx"),
};

/// The probe, if `names` lists it and this is a dev build.
pub(super) fn wanted(names: &[String]) -> Option<&'static Probe> {
    #[cfg(feature = "dev")]
    if names.iter().any(|name| name == NAME) {
        return Some(&PROBE);
    }
    let _ = names;
    None
}
