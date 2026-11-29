//! Tests of the reports a session keeps: replaced by the next, forgotten when empty, and the
//! oldest of a document not open going first past each bound.
//!
//! Must not depend on: the session's loop or a process.

use oso_core::diagnostic::{Severity, Tags};

use std::path::{Path, PathBuf};

use super::*;
use crate::limits::DIAGNOSTICS_MAX;
use crate::position::Position;
use crate::protocol::Reported;

fn report(uri: &str, count: usize, message_bytes: usize) -> Published {
    Published {
        uri: uri.to_owned(),
        version: None,
        diagnostics: (0..count)
            .map(|_| Reported {
                start: Position::new(0, 0),
                end: Position::new(0, 1),
                severity: Severity::Error,
                tags: Tags::default(),
                source: String::new(),
                code: String::new(),
                message: "m".repeat(message_bytes),
                code_number: false,
                data: None,
            })
            .collect(),
    }
}

#[test]
fn a_report_replaces_its_document_s_last_and_an_empty_one_forgets_it() {
    let mut store = Store::default();
    store.put(
        Kind::Published,
        PathBuf::from("file:///w/a.rs"),
        report("file:///w/a.rs", 2, 10),
        |_| false,
    );
    store.put(
        Kind::Published,
        PathBuf::from("file:///w/a.rs"),
        report("file:///w/a.rs", 1, 10),
        |_| false,
    );
    assert_eq!(store.len(), 1);
    assert_eq!(
        store
            .get(Path::new("file:///w/a.rs"), Kind::Published)
            .unwrap()
            .diagnostics
            .len(),
        1
    );
    assert_eq!(
        store.bytes(),
        report("file:///w/a.rs", 1, 10).bytes() + 2 * "file:///w/a.rs".len()
    );
    store.put(
        Kind::Published,
        PathBuf::from("file:///w/a.rs"),
        report("file:///w/a.rs", 0, 0),
        |_| false,
    );
    assert_eq!((store.len(), store.bytes()), (0, 0));
    store.put(
        Kind::Published,
        PathBuf::from("file:///w/b.rs"),
        report("file:///w/b.rs", 1, 1),
        |_| false,
    );
    store.clear();
    assert!(
        store
            .get(Path::new("file:///w/b.rs"), Kind::Published)
            .is_none()
    );
}

#[test]
fn past_the_documents_bound_the_oldest_not_open_goes_first() {
    let mut store = Store::default();
    let uri = |n: usize| format!("file:///w/{n}.rs");
    let open = |kept: &Path| kept == Path::new("file:///w/0.rs");
    for n in 0..DIAGNOSED_DOCUMENTS_MAX {
        store.put(
            Kind::Published,
            PathBuf::from(&uri(n)),
            report(&uri(n), 1, 0),
            open,
        );
    }
    assert_eq!(store.len(), DIAGNOSED_DOCUMENTS_MAX);
    let gone = store.put(
        Kind::Published,
        PathBuf::from(&uri(DIAGNOSED_DOCUMENTS_MAX)),
        report(&uri(DIAGNOSED_DOCUMENTS_MAX), 1, 0),
        open,
    );
    assert_eq!(store.len(), DIAGNOSED_DOCUMENTS_MAX);
    assert_eq!(
        gone,
        [(PathBuf::from(&uri(1)), Kind::Published)],
        "what went is said"
    );
    assert!(
        store.get(Path::new(&uri(0)), Kind::Published).is_some(),
        "an open document's stays"
    );
    assert!(
        store.get(Path::new(&uri(1)), Kind::Published).is_none(),
        "the oldest unopened went"
    );
    assert!(
        store
            .get(Path::new(&uri(DIAGNOSED_DOCUMENTS_MAX)), Kind::Published)
            .is_some()
    );
}

#[test]
fn past_the_bytes_bound_the_oldest_go_and_the_newest_stays() {
    let mut store = Store::default();
    // Some 16 MiB each: five pass the bound.
    let large = |n: usize| report(&format!("file:///w/{n}.rs"), DIAGNOSTICS_MAX, 8 << 10);
    for n in 0..5 {
        store.put(
            Kind::Published,
            PathBuf::from(format!("/w/{n}.rs")),
            large(n),
            |_| true,
        );
        assert!(store.bytes() <= DIAGNOSTICS_BYTES_MAX, "{}", store.bytes());
    }
    assert!(store.get(Path::new("/w/4.rs"), Kind::Published).is_some());
    assert!(
        store.get(Path::new("/w/0.rs"), Kind::Published).is_none(),
        "all open: the oldest of any"
    );
    assert!(store.len() < 5);
}

#[test]
fn a_document_s_published_and_pulled_reports_are_kept_apart_within_the_same_bounds() {
    let mut store = Store::default();
    let path = || PathBuf::from("/w/a.rb");
    store.put(
        Kind::Published,
        path(),
        report("file:///w/a.rb", 2, 10),
        |_| true,
    );
    store.put(
        Kind::Pulled,
        path(),
        report("file:///w/a.rb", 3, 10),
        |_| true,
    );
    assert_eq!(store.len(), 2);
    let count = |store: &Store, kind| {
        store
            .get(Path::new("/w/a.rb"), kind)
            .map_or(0, |report| report.diagnostics.len())
    };
    assert_eq!(
        (count(&store, Kind::Published), count(&store, Kind::Pulled)),
        (2, 3)
    );
    assert_eq!(
        store.bytes(),
        report("file:///w/a.rb", 2, 10).bytes()
            + report("file:///w/a.rb", 3, 10).bytes()
            + 4 * "/w/a.rb".len(),
        "both counted in the one bound"
    );
    // An empty pull forgets only the pulled one.
    store.put(Kind::Pulled, path(), report("file:///w/a.rb", 0, 0), |_| {
        true
    });
    assert_eq!(
        (count(&store, Kind::Published), count(&store, Kind::Pulled)),
        (2, 0)
    );
    store.put(Kind::Pulled, path(), report("file:///w/a.rb", 1, 0), |_| {
        true
    });
    store.forget(Path::new("/w/a.rb"), Kind::Pulled);
    assert_eq!(
        (count(&store, Kind::Published), count(&store, Kind::Pulled)),
        (2, 0)
    );
}

#[test]
fn past_the_bytes_bound_a_pulled_report_goes_and_says_its_kind() {
    let mut store = Store::default();
    let large = |n: usize| report(&format!("file:///w/{n}.rb"), DIAGNOSTICS_MAX, 8 << 10);
    let mut gone = Vec::new();
    for n in 0..5 {
        gone.extend(store.put(
            Kind::Pulled,
            PathBuf::from(format!("/w/{n}.rb")),
            large(n),
            |_| true,
        ));
    }
    assert!(store.bytes() <= DIAGNOSTICS_BYTES_MAX);
    assert!(
        gone.contains(&(PathBuf::from("/w/0.rb"), Kind::Pulled)),
        "{gone:?}"
    );
}

#[test]
fn a_report_taken_out_is_no_longer_kept_or_counted() {
    let mut store = Store::default();
    let path = || PathBuf::from("/w/a.rb");
    store.put(
        Kind::Pulled,
        path(),
        report("file:///w/a.rb", 2, 10),
        |_| true,
    );
    store.put(
        Kind::Published,
        path(),
        report("file:///w/a.rb", 1, 10),
        |_| true,
    );
    let taken = store.take(Path::new("/w/a.rb"), Kind::Pulled).unwrap();
    assert_eq!(taken.diagnostics.len(), 2);
    assert_eq!(
        std::sync::Arc::strong_count(&taken),
        1,
        "only the store held it"
    );
    assert!(store.get(Path::new("/w/a.rb"), Kind::Pulled).is_none());
    assert_eq!(
        store.bytes(),
        report("file:///w/a.rb", 1, 10).bytes() + 2 * "/w/a.rb".len()
    );
    assert_eq!(store.len(), 1);
    assert!(store.take(Path::new("/w/a.rb"), Kind::Pulled).is_none());
}
