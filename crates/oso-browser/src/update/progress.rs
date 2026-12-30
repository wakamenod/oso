//! How far a check has come with the build it fetches (ADR 0212, "As built (how far it is)"): the
//! bytes received of a size the list or the index gives, then which of its checks runs. The
//! caller of a check hears it, on the check's own thread, at most once a percent.
//!
//! Must not depend on: what is fetched or checked, which tells it; it only counts and passes on.

use std::cell::Cell;

/// The build a check fetches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Build {
    /// A CEF build, by its version.
    Cef(String),
    /// A dist, by the N of `dist-N`.
    Dist(u32),
    /// A theme's font, by its family (ADR 0377).
    Font(String),
}

impl Build {
    /// How many checks it passes once it is here: a CEF build and a font its SHA-256 and the
    /// unpacking; a dist also its signature, with the notarization, and Gatekeeper.
    fn checks(&self) -> u8 {
        match self {
            Self::Cef(_) | Self::Font(_) => 2,
            Self::Dist(_) => 4,
        }
    }
}

/// How far a check has come with a build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// `received` of its `size` bytes are here.
    Downloading {
        build: Build,
        received: u64,
        size: u64,
    },
    /// Check `step` of `of` runs, counted from 1.
    Verifying { build: Build, step: u8, of: u8 },
}

/// Tells a check's caller how far it has come with one build.
pub(super) struct Teller<'a> {
    tell: &'a dyn Fn(Progress),
    build: Build,
    size: u64,
    /// The percent told last.
    told: Cell<Option<u64>>,
}

impl<'a> Teller<'a> {
    /// For `build` of `size` bytes, telling `tell`.
    pub(super) fn new(tell: &'a dyn Fn(Progress), build: Build, size: u64) -> Self {
        Self {
            tell,
            build,
            size,
            told: Cell::new(None),
        }
    }

    /// `received` bytes are here: told once for each percent.
    pub(super) fn received(&self, received: u64) {
        let received = received.min(self.size);
        let percent = received.saturating_mul(100) / self.size.max(1);
        if self.told.replace(Some(percent)) != Some(percent) {
            (self.tell)(Progress::Downloading {
                build: self.build.clone(),
                received,
                size: self.size,
            });
        }
    }

    /// Its check `step` starts, counted from 1.
    pub(super) fn verifying(&self, step: u8) {
        (self.tell)(Progress::Verifying {
            build: self.build.clone(),
            step,
            of: self.build.checks(),
        });
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::{Build, Progress, Teller};
    use crate::update::repository::Curl;
    use crate::update::tests::{Scratch, Served, address, line, now, tarball};
    use crate::update::{LIST, Private, check_private};

    const VERSION: &str = "158.0.9+gabcdef0+chromium-158.0.8127.99";

    #[test]
    fn bytes_are_told_once_a_percent_and_never_past_the_size() {
        let heard = RefCell::new(Vec::new());
        let tell = |progress| {
            if let Progress::Downloading { received, .. } = progress {
                heard.borrow_mut().push(received);
            }
        };
        let teller = Teller::new(&tell, Build::Dist(9), 1000);
        for received in [0, 0, 5, 9, 10, 19, 420, 429, 2000, 1000] {
            teller.received(received);
        }
        assert_eq!(*heard.borrow(), [0, 10, 420, 1000]);
    }

    #[test]
    fn an_empty_build_divides_by_nothing() {
        let heard = RefCell::new(Vec::new());
        let tell = |progress| heard.borrow_mut().push(progress);
        let teller = Teller::new(&tell, Build::Cef("146".to_owned()), 0);
        teller.received(7);
        teller.verifying(2);
        let build = Build::Cef("146".to_owned());
        assert_eq!(
            *heard.borrow(),
            [
                Progress::Downloading {
                    build: build.clone(),
                    received: 0,
                    size: 0
                },
                Progress::Verifying {
                    build,
                    step: 2,
                    of: 2
                },
            ]
        );
    }

    #[test]
    fn a_check_tells_how_far_the_build_it_fetches_is() {
        let scratch = Scratch::new("told");
        let new = tarball(&scratch.0, VERSION, |_| {});
        let size = new.len() as u64;
        let list = format!("{}\n", line(VERSION, &new, 13300, 15800));
        let served = Served(vec![
            (LIST.to_owned(), list.into_bytes()),
            (address(VERSION), new),
        ]);
        let private = Private {
            lines: &[],
            get: &Curl,
            item: &|| Ok(None),
            may_read: false,
            asked: false,
        };
        let told = RefCell::new(Vec::new());
        let tell = |progress| told.borrow_mut().push(progress);
        let browser = scratch.0.join("state/browser");
        let check = || check_private(&served, &private, &browser, now(), None, &tell).unwrap();
        assert!(check().fetched.is_some());
        let build = Build::Cef(VERSION.to_owned());
        let checks = |step| Progress::Verifying {
            build: build.clone(),
            step,
            of: 2,
        };
        let here = Progress::Downloading {
            build: build.clone(),
            received: size,
            size,
        };
        assert_eq!(told.take(), [here, checks(1), checks(2)]);
        // Kept now: nothing is fetched, nor told; the list never is.
        assert!(check().fetched.is_none());
        assert!(told.take().is_empty());
    }
}
