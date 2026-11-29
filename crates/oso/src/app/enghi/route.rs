//! The pages of enghi oso opens in the browser (ADR 0191): the one `http` address oso opens is
//! the configured enghi origin, with a path built here from one of enghi's routes.
//!
//! Must not depend on: the rest of the app, or processes; the opener writes the address from
//! the port and this path, and opens it.
//!
//! - The path is one of four routes: the GTD top, a task's page, a project's page or a wiki
//!   page. An id goes in as its number; a slug enghi gave goes in percent-encoded as one
//!   segment (`loopback::encode_segment`), so nothing it holds leaves its place.

#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the task list opens tasks', projects' and filed pages (ADR 0191, step 4, E3)"
    )
)]

use super::api::Id;
use crate::loopback::encode_segment;

/// The most bytes of a slug a route takes.
const MAX_SLUG: usize = 512;

/// A page of enghi's that oso opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// `/gtd`, the GTD top.
    Gtd,
    /// `/gtd/clarify/ID`, a task's page.
    Task(Id),
    /// `/gtd/project/ID`, a project's page.
    Project(Id),
    /// `/wiki/SLUG`, a wiki page, by the slug enghi gave.
    Wiki(String),
}

impl Route {
    /// The route's path, which oso builds: an id as its number, a slug percent-encoded as one
    /// segment. None for a slug that cannot be one: empty, `.` or `..`, or over
    /// [`MAX_SLUG`] bytes.
    pub fn path(&self) -> Option<String> {
        Some(match self {
            Self::Gtd => "/gtd".to_owned(),
            Self::Task(id) => format!("/gtd/clarify/{}", id.get()),
            Self::Project(id) => format!("/gtd/project/{}", id.get()),
            Self::Wiki(slug) if slug.len() <= MAX_SLUG => {
                format!("/wiki/{}", encode_segment(slug)?)
            }
            Self::Wiki(_) => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::api::Id;
    use super::Route;

    #[test]
    fn each_route_has_its_path() {
        let id = |n| Id::of(n).unwrap();
        assert_eq!(Route::Gtd.path().as_deref(), Some("/gtd"));
        assert_eq!(
            Route::Task(id(12)).path().as_deref(),
            Some("/gtd/clarify/12")
        );
        assert_eq!(
            Route::Project(id(3)).path().as_deref(),
            Some("/gtd/project/3")
        );
        assert_eq!(
            Route::Wiki("rust-notes".into()).path().as_deref(),
            Some("/wiki/rust-notes")
        );
    }

    #[test]
    fn a_slug_stays_one_segment_of_plain_characters() {
        for (slug, path) in [
            ("a/b", "/wiki/a%2Fb"),
            ("../etc", "/wiki/..%2Fetc"),
            ("x?y#z", "/wiki/x%3Fy%23z"),
            ("日本", "/wiki/%E6%97%A5%E6%9C%AC"),
            ("a b\"c'", "/wiki/a%20b%22c%27"),
            ("%2e", "/wiki/%252e"),
        ] {
            assert_eq!(
                Route::Wiki(slug.into()).path().as_deref(),
                Some(path),
                "{slug}"
            );
        }
        for slug in ["", ".", ".."] {
            assert_eq!(Route::Wiki(slug.into()).path(), None, "{slug:?}");
        }
        assert_eq!(Route::Wiki("a".repeat(513)).path(), None);
        assert!(Route::Wiki("a".repeat(512)).path().is_some());
    }

    #[test]
    fn every_path_is_one_the_opener_takes() {
        let id = |n| Id::of(n).unwrap();
        for route in [
            Route::Gtd,
            Route::Task(id(u64::MAX)),
            Route::Project(id(1)),
            Route::Wiki("x/../y?#\u{202e}".repeat(20)),
        ] {
            // `open_loopback_link`'s rule: `/`-led segments of unreserved characters and
            // `%XX`, none empty, `.` or `..`.
            let path = route.path().unwrap();
            let segments: Vec<&str> = path.strip_prefix('/').unwrap().split('/').collect();
            for segment in segments {
                assert!(!matches!(segment, "" | "." | ".."), "{path}");
                assert!(!segment.to_ascii_lowercase().contains("%2e"), "{path}");
                assert!(
                    (segment.bytes()).all(|b| b.is_ascii_alphanumeric() || b"-._~%".contains(&b)),
                    "{path}"
                );
            }
            assert!(path.len() <= 2048, "{}", path.len());
        }
    }
}
