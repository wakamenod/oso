//! What the install question asks about (ADR 0206, B7b; ADR 0212, step 3): a CEF build or, in
//! a dist, a newer dist, and how each is named to the person; and how what the install's note
//! names is.
//!
//! Must not depend on: the app's state, files or threads; it names what it is given.

use oso_browser::update::{AppBuild, Build, Waiting};

use crate::app::browser_update::shown::{Staging, short, short_cef};

/// What waits to be installed: a CEF build, by its version, or a dist (ADR 0212).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Offer {
    /// A CEF build, by its version.
    Cef(String),
    /// A verified dist.
    App(AppBuild),
}

impl Offer {
    /// What a `no` to it is kept by: the version, or `dist-N`.
    pub(super) fn key(&self) -> String {
        match self {
            Self::Cef(version) => version.clone(),
            Self::App(build) => format!("dist-{}", build.number),
        }
    }
}

/// What the question asks about: a CEF build with the SHA-256 the list gave for it, or a
/// verified dist.
#[derive(Debug, Clone)]
pub(super) enum Asked {
    /// A CEF build, with the SHA-256 the list fetched for the question gave.
    Cef(Waiting),
    /// A verified dist.
    App(AppBuild),
}

impl Asked {
    pub(super) fn key(&self) -> String {
        match self {
            Self::Cef(waiting) => waiting.version.clone(),
            Self::App(build) => format!("dist-{}", build.number),
        }
    }

    /// It, for the person: `CEF <version>`, or `oso <version> (dist-N)`.
    pub(super) fn named(&self) -> String {
        match self {
            Self::Cef(waiting) => format!("CEF {}", waiting.version),
            Self::App(build) => format!("oso {} (dist-{})", build.version, build.number),
        }
    }

    /// It, as it is being installed, with no step reached; the header names it `CEF 158` or
    /// `dist-N`.
    pub(super) fn staging(&self) -> Staging {
        Staging {
            named: self.named(),
            prefix: self.prefix(),
            build: match self {
                Self::Cef(waiting) => short_cef(&waiting.version),
                Self::App(build) => short(&Build::Dist(build.number)),
            },
            step: None,
        }
    }

    /// How a line about it starts in `*Messages*`.
    pub(super) fn prefix(&self) -> &'static str {
        match self {
            Self::Cef(_) => "Browser",
            Self::App(_) => "oso",
        }
    }
}

/// What the install's note names, for the person: `CEF <version>`, or `oso dist-N`; and how a
/// line about it starts.
pub(super) fn named_installed(version: &str) -> (&'static str, String) {
    if version.starts_with("dist-") {
        ("oso", format!("oso {version}"))
    } else {
        ("Browser", format!("CEF {version}"))
    }
}
