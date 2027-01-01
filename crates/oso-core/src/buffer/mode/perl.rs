//! Which files are Perl's (ADR 0391) by their text: a `.pl`, as Prolog has it too, and a `.t`, which tests in other
//! languages are named as well.
//!
//! Must not depend on: the text's rope; it reads the start of a text it is given.

use std::path::Path;

use crate::buffer::Mode;

/// How many bytes of the file's start say whose it is.
const HEAD_MAX: usize = 4 << 10;

fn has_extension(path: &Path, known: &str) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(known))
}

/// As [`super::by_text::head_max`].
pub(super) fn head_max(path: &Path) -> Option<usize> {
    (has_extension(path, "pl") || has_extension(path, "t")).then_some(HEAD_MAX)
}

/// As [`super::by_text::mode_of_head`].
pub(super) fn mode_of_head(path: &Path, head: &str) -> Option<Mode> {
    if has_extension(path, "t") {
        is_perl(head).then_some(Mode::Perl)
    } else {
        is_prolog(head).then_some(Mode::Fundamental)
    }
}

/// Whether a `.t` file that starts with `head` is Perl's: its first line runs it, or a line uses or names a package.
fn is_perl(head: &str) -> bool {
    let first = head.lines().next().unwrap_or_default();
    if first.starts_with("#!") {
        return first.contains("perl");
    }
    head.lines()
        .any(|line| line.starts_with("use ") || line.starts_with("package "))
}

/// Whether a `.pl` file that starts with `head` is Prolog's: a line starts with `:-`, before any that says
/// Perl.
fn is_prolog(head: &str) -> bool {
    for line in head.lines() {
        if line.starts_with("#!") || line.starts_with("use ") || line.starts_with("package ") {
            return false;
        }
        if line.starts_with(":-") {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pl_and_a_t_file_are_told_by_their_text() {
        for (name, head, mode) in [
            ("a.pl", "#!/usr/bin/perl\n", None),
            ("a.pl", "my $x = 1;\n", None),
            ("a.pl", "", None),
            (
                "a.pl",
                "% Facts.\n:- module(a, []).\n",
                Some(Mode::Fundamental),
            ),
            ("A.PL", ":- use_module(b).\n", Some(Mode::Fundamental)),
            ("a.pl", "use strict;\nprint <<X;\n:- a\nX\n", None),
            ("a.t", "#!perl -T\n", Some(Mode::Perl)),
            ("a.t", "use Test::More;\n", Some(Mode::Perl)),
            ("a.t", "# A test.\n\npackage A;\n", Some(Mode::Perl)),
            ("a.t", "  $ echo a\n  a\n", None),
            ("a.t", "#!/bin/sh\nuse it\n", None),
        ] {
            assert_eq!(mode_of_head(Path::new(name), head), mode, "{name} {head:?}");
        }
        assert_eq!(head_max(Path::new("a.pm")), None);
    }
}
