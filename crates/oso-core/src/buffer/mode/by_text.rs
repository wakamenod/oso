//! The files whose names several languages share, told by the start of their text: `.m` and `.h` (ADR 0364), `.pl` and
//! `.t` (ADR 0391).
//!
//! Must not depend on: the text's rope; it reads the start of a text it is given.

use std::path::Path;

use super::{objc, perl};
use crate::buffer::Mode;

/// How many bytes of the start of the file at `path` may say that its name's mode is wrong; none
/// when its name alone tells.
pub(in crate::buffer) fn head_max(path: &Path) -> Option<usize> {
    objc::head_max(path).or_else(|| perl::head_max(path))
}

/// The mode that `head`, the start of the text of the file at `path`, gives in place of its name's.
pub(in crate::buffer) fn mode_of_head(path: &Path, head: &str) -> Option<Mode> {
    match objc::head_max(path) {
        Some(_) => objc::mode_of_head(path, head),
        None => perl::mode_of_head(path, head),
    }
}
