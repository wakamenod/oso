//! Which files are Objective-C's (ADR 0364): by their names, and a `.m` by its text as well, as
//! other languages write `.m` files too.
//!
//! Must not depend on: the text's rope; it reads the start of a text it is given.

use std::path::Path;

/// The extensions of Objective-C's and Objective-C++'s sources.
pub(super) const EXTENSIONS: [&str; 2] = ["m", "mm"];

/// How many bytes of a `.m` file's start say whose it is.
pub(in crate::buffer) const HEAD_MAX: usize = 4096;

/// Whether the text of the file at `path` may say that its name's mode is wrong.
pub(in crate::buffer) fn asks_the_text(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("m"))
}

/// Whether a `.m` file that starts with `head` is another language's: MATLAB's, Octave's, Mercury's
/// or Mathematica's. A line of Objective-C or C says that it is none of them.
pub(in crate::buffer) fn is_anothers(head: &str) -> bool {
    let mut others = false;
    for line in head.lines() {
        let line = line.trim_start();
        let words = ["#import", "#include", "//", "/*", "@"];
        if words.iter().any(|word| line.starts_with(word)) {
            return false;
        }
        let word = ["function", "classdef"].iter().any(|word| {
            (line.strip_prefix(word)).is_some_and(|rest| rest.starts_with([' ', '\t', '[']))
        });
        others |= word || ["%", ":-", "(*"].iter().any(|word| line.starts_with(word));
    }
    others
}
