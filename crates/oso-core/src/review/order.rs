//! The order a review lists its files in (ADR 0122, "Files in GitHub's order, as amended"): as
//! GitHub's "Files changed" page lists a pull request's, so that a review reads in the same
//! order there and here.
//!
//! Must not depend on: anything outside the review, or I/O. Paths are bytes as git gives them,
//! `/`-separated from the work tree's top.
//!
//! - Paths compare one component at a time, as a tree shows them: at the first component that
//!   differs, a folder comes before a file, and two folders or two files compare by name.
//! - A folder's name compares with its `/` after it, as GitHub's page orders them: `oso-platform/`
//!   comes before `oso/`, as `-` is before `/`.
//! - A name compares by its bytes with ASCII letters folded to lower case when [`FOLD_CASE`]
//!   holds, then by its bytes as they are, so that the order is total: two paths are equal only
//!   when their bytes are. Digits compare as bytes (`file10` before `file2`), and bytes past
//!   ASCII, UTF-8 or not, as they are.
//! - A comparison allocates nothing and costs a pass over the shorter path.

use std::cmp::Ordering;

/// Whether names compare with ASCII letters folded to lower case, ahead of their bytes as they
/// are.
const FOLD_CASE: bool = true;

/// The order of the files at `a` and `b` in a review: folders before files at each level, then
/// by name. Equal only for the same bytes.
pub fn path_order(a: &[u8], b: &[u8]) -> Ordering {
    order(a, b, FOLD_CASE)
}

/// [`path_order`], with names folded to lower case first when `fold` holds.
fn order(a: &[u8], b: &[u8], fold: bool) -> Ordering {
    let mut left = a.split(|&byte| byte == b'/');
    let mut right = b.split(|&byte| byte == b'/');
    loop {
        match (left.next(), right.next()) {
            (Some(x), Some(y)) if x == y => {}
            (Some(x), Some(y)) => {
                // A name followed by more is a folder's.
                let x_folder = left.clone().next().is_some();
                let y_folder = right.clone().next().is_some();
                return match (x_folder, y_folder) {
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                    (folders, _) => name_order(x, y, folders, fold),
                };
            }
            // `a` ended at a file whose name `b` has as a folder's, or the other way: the
            // folder comes first.
            (None, Some(_)) => return Ordering::Greater,
            (Some(_), None) => return Ordering::Less,
            (None, None) => return Ordering::Equal,
        }
    }
}

/// Two names of the same kind, each with a `/` after it when they are `folders`: folded to
/// lower case when `fold` holds, then as they are.
fn name_order(x: &[u8], y: &[u8], folders: bool, fold: bool) -> Ordering {
    let end = folders.then_some(b'/');
    let x = || x.iter().copied().chain(end);
    let y = || y.iter().copied().chain(end);
    let folded = if fold {
        (x().map(|byte| byte.to_ascii_lowercase())).cmp(y().map(|byte| byte.to_ascii_lowercase()))
    } else {
        Ordering::Equal
    };
    folded.then_with(|| x().cmp(y()))
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
