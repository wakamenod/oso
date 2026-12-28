//! Which files are Objective-C's (ADR 0364): by their names, and a `.m` and a `.h` by their text as
//! well, as other languages write `.m` files too, and C, C++ and Objective-C share `.h`.
//!
//! Must not depend on: the text's rope; it reads the start of a text it is given.

use std::path::Path;

use crate::buffer::Mode;

/// The extensions of Objective-C's and Objective-C++'s sources.
pub(super) const EXTENSIONS: [&str; 2] = ["m", "mm"];

/// How many bytes of a `.m` file's start say whose it is, and of a `.h` file's.
const SOURCE_MAX: usize = 4 << 10;
const HEADER_MAX: usize = 16 << 10;

/// How many bytes of the start of the file at `path` may say that its name's mode is wrong; none
/// when its name alone tells.
pub(in crate::buffer) fn head_max(path: &Path) -> Option<usize> {
    let is = |known: &str| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(known))
    };
    if is("m") {
        Some(SOURCE_MAX)
    } else {
        is("h").then_some(HEADER_MAX)
    }
}

/// The mode that `head`, the start of the text of the file at `path`, gives in place of its name's.
pub(in crate::buffer) fn mode_of_head(path: &Path, head: &str) -> Option<Mode> {
    match head_max(path)? {
        HEADER_MAX => is_header(head).then_some(Mode::ObjectiveC),
        _ => is_anothers(head).then_some(Mode::Fundamental),
    }
}

/// Whether a `.h` file that starts with `head` is Objective-C's: a line outside comments starts with
/// what C and C++ do not have.
fn is_header(head: &str) -> bool {
    let words = [
        "#import",
        "@import",
        "@interface",
        "@protocol",
        "@class",
        "NS_ASSUME_NONNULL_BEGIN",
    ];
    let mut in_comment = false;
    for line in head.lines() {
        let mut line = line.trim_start();
        if in_comment {
            let Some((_, after)) = line.split_once("*/") else {
                continue;
            };
            line = after.trim_start();
        }
        let found = words.iter().any(|word| {
            (line.strip_prefix(word)).is_some_and(|rest| {
                !rest.starts_with(|next: char| next.is_alphanumeric() || next == '_')
            })
        });
        if found {
            return true;
        }
        in_comment = opens_comment(line);
    }
    false
}

/// Whether `line`, which starts outside comments, leaves a `/*` open.
fn opens_comment(line: &str) -> bool {
    let mut rest = line;
    while let Some(at) = rest.find(['/', '"']) {
        rest = &rest[at..];
        if rest.starts_with("//") {
            return false;
        } else if let Some(inside) = rest.strip_prefix("/*") {
            let Some((_, after)) = inside.split_once("*/") else {
                return true;
            };
            rest = after;
        } else if let Some(inside) = rest.strip_prefix('"') {
            rest = after_string(inside);
        } else {
            rest = &rest[1..];
        }
    }
    false
}

/// What follows the string that `inside` starts in, or nothing when it does not end.
fn after_string(inside: &str) -> &str {
    let mut escaped = false;
    for (at, byte) in inside.bytes().enumerate() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'"' => return &inside[at + 1..],
            _ => {}
        }
    }
    ""
}

/// Whether a `.m` file that starts with `head` is another language's: MATLAB's, Octave's, Mercury's
/// or Mathematica's. A line of Objective-C or C says that it is none of them.
fn is_anothers(head: &str) -> bool {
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
