//! Which build of a CMake project the person took (ADR 0361, step 9), and whether its command may run with no question.
//!
//! Must not depend on: the disk, the editor or processes; these are values.
//!
//! - A command shows until it was taken for this very build: that `cmake` ran before says nothing of another one.
//! - One taken among several holds until oso ends, also when another is set up later. Where there was but one, nobody
//!   chose, so the list shows once there is a second.
//! - Each directory with builds has its own, so that two projects under one root do not share one.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::super::offered::Row;
use super::super::program::below;
use super::{build_of, is_build};
use crate::carry::runs::CarriedBuild;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Pick {
    build: String,
    /// It was taken among several.
    among: bool,
}

/// The builds taken, by the root and the directory below it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::app::runs) struct Picks(HashMap<(PathBuf, String), Pick>);

/// The build that `row` makes and tests, if it is a row of CMake's.
fn build(row: &Row) -> Option<&str> {
    build_of(row.then.as_ref()?)
}

impl Picks {
    /// Whether the first of `rows`, all there are now, may run for `root` with no question.
    pub(in crate::app::runs) fn hold(&self, root: &Path, rows: &[Row]) -> bool {
        let Some(row) = rows.first() else {
            return false;
        };
        let Some(build) = build(row) else {
            return true;
        };
        (self.0.get(&(root.to_path_buf(), row.below().to_owned())))
            .is_some_and(|pick| pick.build == build && (pick.among || rows.len() == 1))
    }

    /// Notes that the person took `row` for `root`, `among` several or as the only one.
    pub(in crate::app::runs) fn take(&mut self, root: &Path, row: &Row, among: bool) {
        if let Some(build) = build(row) {
            let build = build.to_owned();
            let of = (root.to_path_buf(), row.below().to_owned());
            self.0.insert(of, Pick { build, among });
        }
    }

    /// The builds taken for `root`, by the directory below it.
    pub(in crate::app::runs) fn of_root(&self, root: &Path) -> HashMap<String, String> {
        (self.0.iter())
            .filter(|((of, _), _)| of == root)
            .map(|((_, below), pick)| (below.clone(), pick.build.clone()))
            .collect()
    }

    /// Those of `root` to hand over.
    pub(in crate::app::runs) fn to_carry(&self, root: &Path) -> Vec<CarriedBuild> {
        (self.0.iter())
            .filter(|((of, _), _)| of == root)
            .map(|((_, below), pick)| CarriedBuild {
                below: below.clone(),
                build: pick.build.clone(),
                among: pick.among,
            })
            .collect()
    }

    /// Takes over `builds` for `root`, but for one that oso would not have taken.
    pub(in crate::app::runs) fn carried(&mut self, root: &Path, builds: Vec<CarriedBuild>) {
        for of in builds {
            if below(&of.below).is_some() && is_build(&of.build) {
                let pick = Pick {
                    build: of.build,
                    among: of.among,
                };
                self.0.insert((root.to_path_buf(), of.below), pick);
            }
        }
    }
}

#[cfg(test)]
mod tests;
