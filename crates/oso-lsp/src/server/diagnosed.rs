//! The diagnostics reports a session keeps (ADR 0138, Bounds, step 6): each document's last, by
//! the path its URI reads as, as the server sent it, so that a document opened later gets it
//! again. A document's published report and its pulled one (ADR 0192, step 4) are kept apart,
//! each replacing only its own kind, within the same bounds: at most [`DIAGNOSED_DOCUMENTS_MAX`]
//! reports and [`DIAGNOSTICS_BYTES_MAX`] in all, each report's list as allocated, its strings and
//! its path, held twice, counted; past either,
//! the oldest reports of documents that are not open go first, then the oldest of any.
//!
//! Must not depend on: the session's loop, the pipes or the outbox; this keeps values, and the
//! session thread judges each report before it comes here.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::limits::{DIAGNOSED_DOCUMENTS_MAX, DIAGNOSTICS_BYTES_MAX};
use crate::protocol::Published;

#[cfg(test)]
mod tests;

/// How a report came: published by the server, or the answer to a pull (ADR 0192, step 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Published,
    Pulled,
}

impl Kind {
    /// The other kind.
    pub(super) fn other(self) -> Self {
        match self {
            Self::Published => Self::Pulled,
            Self::Pulled => Self::Published,
        }
    }
}

/// A path's reports, one of each kind, each with when it came.
type Both = [Option<(u64, Arc<Published>)>; 2];

/// The reports kept, by path and kind, with the order they came in.
#[derive(Debug, Default)]
pub(super) struct Store {
    reports: HashMap<PathBuf, Both>,
    /// How many reports are kept, of either kind.
    len: usize,
    /// Each kept report's path and kind, by when it came.
    order: BTreeMap<u64, (PathBuf, Kind)>,
    bytes: usize,
    next: u64,
}

/// What a report at `path` costs to keep: the report, and its path in both maps.
fn cost(path: &Path, report: &Published) -> usize {
    report.bytes() + 2 * path.as_os_str().len()
}

impl Store {
    /// Keeps `report`, of `kind`, for the file at `path`, in place of its last of that kind; an
    /// empty one forgets it. Past a bound, reports of documents `open` does not say are open go
    /// first, oldest first, in one pass over the order, then the oldest of any; the new one
    /// stays. Gives the paths and kinds whose reports went, so that the UI lets them go too.
    pub(super) fn put(
        &mut self,
        kind: Kind,
        path: PathBuf,
        report: Published,
        open: impl Fn(&Path) -> bool,
    ) -> Vec<(PathBuf, Kind)> {
        self.forget(&path, kind);
        if report.diagnostics.is_empty() {
            return Vec::new();
        }
        let seq = self.next;
        self.next += 1;
        self.bytes += cost(&path, &report);
        self.order.insert(seq, (path.clone(), kind));
        self.reports.entry(path).or_default()[kind as usize] = Some((seq, Arc::new(report)));
        self.len += 1;
        let over = |len: usize, bytes: usize| {
            len > DIAGNOSED_DOCUMENTS_MAX || bytes > DIAGNOSTICS_BYTES_MAX
        };
        let (mut len, mut bytes) = (self.len, self.bytes);
        let mut victims = Vec::new();
        // First those not open, then any: the second pass takes only open ones, as the first
        // took every one that is not open before it stopped.
        for open_ones in [false, true] {
            for (kept, key) in &self.order {
                if !over(len, bytes) {
                    break;
                }
                if *kept == seq || open(&key.0) != open_ones {
                    continue;
                }
                if let Some((_, report)) = self.slot(&key.0, key.1) {
                    bytes -= cost(&key.0, report);
                    len -= 1;
                    victims.push(key.clone());
                }
            }
        }
        for (path, kind) in &victims {
            self.forget(path, *kind);
        }
        victims
    }

    /// The report of `kind` kept for the file at `path`, if any, shared.
    pub(super) fn get(&self, path: &Path, kind: Kind) -> Option<Arc<Published>> {
        self.slot(path, kind).map(|(_, report)| Arc::clone(report))
    }

    fn slot(&self, path: &Path, kind: Kind) -> Option<&(u64, Arc<Published>)> {
        self.reports.get(path)?[kind as usize].as_ref()
    }

    /// Forgets every report, as a run ends: the next run reports again.
    pub(super) fn clear(&mut self) {
        *self = Self {
            next: self.next,
            ..Self::default()
        };
    }

    /// The report of `kind` kept for the file at `path`, taken out, if one is.
    pub(super) fn take(&mut self, path: &Path, kind: Kind) -> Option<Arc<Published>> {
        let report = self.get(path, kind)?;
        self.forget(path, kind);
        Some(report)
    }

    /// Forgets the report of `kind` kept for the file at `path`, if any.
    pub(super) fn forget(&mut self, path: &Path, kind: Kind) {
        let Some(both) = self.reports.get_mut(path) else {
            return;
        };
        if let Some((seq, report)) = both[kind as usize].take() {
            self.order.remove(&seq);
            self.bytes -= cost(path, &report);
            self.len -= 1;
        }
        if both.iter().all(Option::is_none) {
            self.reports.remove(path);
        }
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.len
    }

    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }
}
