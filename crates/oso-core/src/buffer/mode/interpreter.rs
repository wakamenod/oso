//! The mode a script's first line gives it, as Emacs's `interpreter-mode-alist` does (ADR
//! 0192, Q3): only for a file whose name gives none. Nothing is run; the line is only read.
//!
//! Must not depend on: `editor`, `window` or `command`.

use super::Mode;
use crate::rope::Rope;

/// The longest first line read, in bytes (ADR 0192): a longer one gives no mode.
pub(crate) const FIRST_LINE_MAX: usize = 128;

/// The interpreters of Bash's mode, zsh's among them, which no server follows.
const SHELLS: [&str; 5] = ["bash", "sh", "dash", "ksh", "zsh"];

/// The interpreters of Ruby's mode.
const RUBIES: [&str; 3] = ["ruby", "jruby", "truffleruby"];

/// The interpreter of Dart's mode (ADR 0343).
const DART: &str = "dart";

/// The interpreter of Python's mode, `python3` too, as its version is cut (ADR 0347).
const PYTHON: &str = "python";

/// The interpreters of Makefiles' and Justfiles' modes (ADR 0349).
const MAKE: &str = "make";
const JUST: &str = "just";

/// The interpreter of PHP's mode (ADR 0366).
const PHP: &str = "php";

/// The interpreter of Perl's mode (ADR 0391).
const PERL: &str = "perl";

/// The interpreter of Groovy's mode (ADR 0363).
const GROOVY: &str = "groovy";

/// The interpreters of Haskell's mode (ADR 0375): Stack and Cabal run scripts of no other language.
const HASKELLS: [&str; 4] = ["runghc", "runhaskell", "stack", "cabal"];

/// The interpreters of OCaml's mode (ADR 0378): its toplevel, and what runs its bytecode.
const OCAMLS: [&str; 2] = ["ocaml", "ocamlrun"];

impl Mode {
    /// The mode `first_line`, a text's first line without its line end, gives a script by the
    /// interpreter it names (ADR 0192): `#!` and an interpreter's path, or `env`'s path (with
    /// `-S` or not) and a name. Bash for `bash`, `sh`, `dash`, `ksh` and `zsh`, Ruby for
    /// `ruby`, `jruby` and `truffleruby`, Dart for `dart` (ADR 0343), Python for `python` (ADR
    /// 0347), Makefile for `make` and Justfile for `just` (ADR 0349), PHP for `php` (ADR 0366), Perl for `perl` (ADR 0391), Groovy for `groovy` (ADR 0363),
    /// Haskell for `runghc`, `runhaskell`, `stack` and `cabal` (ADR 0375), and OCaml for `ocaml` and `ocamlrun` (ADR 0378),
    /// each with a version after it or not (`ruby3.3`). `None` for any other line, and for one longer
    /// than 128 bytes.
    pub fn for_interpreter(first_line: &[u8]) -> Option<Mode> {
        interpreter(first_line).map(mode_of_interpreter)
    }
}

/// The mode of `name`, one of the interpreters [`interpreter`] gives.
pub(crate) fn mode_of_interpreter(name: &str) -> Mode {
    if SHELLS.contains(&name) {
        Mode::Bash
    } else if name == DART {
        Mode::Dart
    } else if name == PYTHON {
        Mode::Python
    } else if name == MAKE {
        Mode::Makefile
    } else if name == JUST {
        Mode::Just
    } else if name == PHP {
        Mode::Php
    } else if name == GROOVY {
        Mode::Groovy
    } else if name == PERL {
        Mode::Perl
    } else if HASKELLS.contains(&name) {
        Mode::Haskell
    } else if OCAMLS.contains(&name) {
        Mode::Ocaml
    } else {
        Mode::Ruby
    }
}

/// The interpreter of those above that `first_line` runs, as [`Mode::for_interpreter`] reads
/// it: `zsh` for `#!/usr/bin/env zsh5`.
pub(crate) fn interpreter(first_line: &[u8]) -> Option<&'static str> {
    let name = named(first_line)?;
    SHELLS
        .into_iter()
        .chain(RUBIES)
        .chain([DART, PYTHON, MAKE, JUST, PHP, GROOVY, PERL])
        .chain(HASKELLS)
        .chain(OCAMLS)
        .find(|known| known.as_bytes() == name)
}

/// The name of the program `first_line` runs, with its version cut. `None` if it is no `#!`
/// line, names none, or is longer than 128 bytes.
fn named(first_line: &[u8]) -> Option<&[u8]> {
    if first_line.len() > FIRST_LINE_MAX {
        return None;
    }
    let line = first_line.strip_prefix(b"#!")?;
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let mut words = line
        .split(|&byte| byte == b' ' || byte == b'\t')
        .filter(|word| !word.is_empty());
    let program = base_name(words.next()?);
    let name = if program == b"env" {
        match words.next()? {
            b"-S" => words.next()?,
            word => match word.strip_prefix(b"-S") {
                Some(glued) => glued,
                None if word.starts_with(b"-") => return None,
                None => word,
            },
        }
    } else {
        program
    };
    Some(without_version(name)).filter(|name| !name.is_empty() && !name.contains(&b'/'))
}

/// The first line of `text`, without its line end, read into `into`: at most 128 bytes, or
/// `None` if it is longer. Reads no more than 129 bytes of the text, so the cost is the same for
/// any text.
pub(crate) fn first_line<'a>(
    text: &Rope,
    into: &'a mut [u8; FIRST_LINE_MAX + 1],
) -> Option<&'a [u8]> {
    let mut read = 0;
    for chunk in text.chunks_in_range(0..text.len().min(into.len())) {
        let bytes = chunk.as_bytes();
        into[read..read + bytes.len()].copy_from_slice(bytes);
        read += bytes.len();
    }
    let read_bytes = &into[..read];
    match read_bytes.iter().position(|&byte| byte == b'\n') {
        Some(end) => Some(&read_bytes[..end]),
        // The whole text is one line of at most 128 bytes.
        None if read == text.len() && read <= FIRST_LINE_MAX => Some(read_bytes),
        None => None,
    }
}

/// What follows the last `/` of a path.
fn base_name(path: &[u8]) -> &[u8] {
    path.rsplit(|&byte| byte == b'/').next().unwrap_or(path)
}

/// `name` with a version after it cut: digits and dots from its first digit, so `ruby3.3` is
/// `ruby` and `bash5` is `bash`. A name that is all version is left whole.
fn without_version(name: &[u8]) -> &[u8] {
    let Some(first_digit) = name.iter().position(u8::is_ascii_digit) else {
        return name;
    };
    let (base, version) = name.split_at(first_digit);
    let is_version = version
        .iter()
        .all(|byte| byte.is_ascii_digit() || *byte == b'.');
    if is_version && !base.is_empty() {
        base
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::super::Mode;
    use super::{FIRST_LINE_MAX, HASKELLS, first_line, interpreter, named};
    use crate::rope::Rope;

    #[test]
    fn a_shebang_gives_a_mode_by_its_interpreter() {
        for (line, expected) in [
            ("#!/bin/bash", Some(Mode::Bash)),
            ("#!/bin/sh", Some(Mode::Bash)),
            ("#!/bin/dash", Some(Mode::Bash)),
            ("#!/bin/ksh", Some(Mode::Bash)),
            ("#!/bin/zsh", Some(Mode::Bash)),
            ("#!/usr/local/bin/bash -e", Some(Mode::Bash)),
            ("#! /bin/sh", Some(Mode::Bash)),
            ("#!\t/bin/sh -x\t", Some(Mode::Bash)),
            ("#!/bin/bash\r", Some(Mode::Bash)),
            ("#!/usr/bin/env bash", Some(Mode::Bash)),
            ("#!/usr/bin/env  zsh", Some(Mode::Bash)),
            ("#!/bin/env sh", Some(Mode::Bash)),
            ("#!/usr/bin/env -S bash -eu", Some(Mode::Bash)),
            ("#!/usr/bin/env -Sbash", Some(Mode::Bash)),
            ("#!/usr/bin/ruby", Some(Mode::Ruby)),
            ("#!/usr/bin/env ruby", Some(Mode::Ruby)),
            ("#!/usr/bin/env -S ruby -w", Some(Mode::Ruby)),
            ("#!/opt/jruby/bin/jruby", Some(Mode::Ruby)),
            ("#!/usr/bin/env truffleruby", Some(Mode::Ruby)),
            // A version after the name.
            ("#!/usr/bin/env ruby3.3", Some(Mode::Ruby)),
            ("#!/usr/local/bin/ruby2", Some(Mode::Ruby)),
            ("#!/bin/bash5", Some(Mode::Bash)),
            ("#!/usr/bin/env zsh5.9", Some(Mode::Bash)),
            ("#!/usr/bin/env dart", Some(Mode::Dart)),
            ("#!/usr/lib/dart/bin/dart run", Some(Mode::Dart)),
            ("#!/usr/bin/env dart3.9", Some(Mode::Dart)),
            ("#!/usr/bin/env dartaotruntime", None),
            ("#!/usr/bin/python", Some(Mode::Python)),
            ("#!/usr/bin/env python3", Some(Mode::Python)),
            ("#!/usr/bin/env -S python3.13 -I", Some(Mode::Python)),
            // No interpreter oso knows, or no shebang.
            ("#!/usr/bin/env ipython", None),
            ("#!/usr/bin/awk", None),
            ("#!/usr/bin/perl", Some(Mode::Perl)),
            ("#!/usr/bin/fish", None),
            ("#!/bin/bashful", None),
            ("#!/bin/rubyx", None),
            ("#!/bin/ruby3a", None),
            ("#!/bin/BASH", None),
            ("#!/usr/bin/env", None),
            ("#!/usr/bin/env -S", None),
            ("#!/usr/bin/env -i bash", None),
            ("#!/usr/bin/env FOO=1 bash", None),
            ("#!/usr/bin/env /bin/bash", None),
            ("#!", None),
            ("#!   ", None),
            ("#!/bin/", None),
            ("# !/bin/bash", None),
            (" #!/bin/bash", None),
            ("#/bin/bash", None),
            ("bash", None),
            ("", None),
        ] {
            assert_eq!(Mode::for_interpreter(line.as_bytes()), expected, "{line:?}");
        }
    }

    #[test]
    fn the_interpreter_is_named_with_its_version_cut() {
        for (line, expected) in [
            ("#!/usr/bin/env zsh5", Some("zsh")),
            ("#!/bin/zsh", Some("zsh")),
            ("#!/usr/bin/env -S zsh -f", Some("zsh")),
            ("#!/usr/bin/env jruby9.4", Some("jruby")),
            ("#!/usr/bin/python3.12", Some("python")),
            ("#!/usr/bin/make -f", Some("make")),
            ("#!/usr/bin/env -S just --justfile", Some("just")),
            ("#!/usr/bin/env php", Some("php")),
            ("#!/usr/bin/perl -w", Some("perl")),
            ("#!/usr/bin/env perl5.34", Some("perl")),
            ("#!/usr/bin/env groovy", Some("groovy")),
            ("#!/usr/bin/env runghc", Some("runghc")),
            ("#!/usr/bin/runhaskell", Some("runhaskell")),
            ("#!/usr/bin/env stack", Some("stack")),
            ("#!/usr/bin/env -S stack runghc --", Some("stack")),
            (
                "#!/usr/bin/env -S stack script --resolver lts-22.6",
                Some("stack"),
            ),
            ("#!/usr/local/bin/stack script", Some("stack")),
            ("#!/usr/bin/env -S cabal run", Some("cabal")),
            ("#!/usr/bin/env -S runghc -Wall", Some("runghc")),
            // An option of `env` other than `-S` is not read past.
            ("#!/usr/bin/env -i stack", None),
            ("#!/usr/bin/env stack-run", None),
            ("#!/usr/bin/env cabal", Some("cabal")),
            ("#!/usr/bin/env ocaml", Some("ocaml")),
            ("#!/usr/bin/env -S ocaml unix.cma", Some("ocaml")),
            ("#!/usr/bin/ocamlrun ocaml", Some("ocamlrun")),
            ("#!/usr/bin/env ocamlfind", None),
            ("#!/usr/local/bin/php8.4 -q", Some("php")),
            ("#!/usr/bin/gmake", None),
            ("#!/usr/bin/tclsh8.6", None),
        ] {
            assert_eq!(interpreter(line.as_bytes()), expected, "{line:?}");
        }
        for (line, expected) in [
            ("#!/usr/bin/python3.12", Some("python")),
            ("#!/usr/bin/env 3.3", Some("3.3")),
            ("#!/usr/bin/env -", None),
            ("#!/bin/sh\u{e9}", Some("sh\u{e9}")),
        ] {
            let expected = expected.map(str::as_bytes);
            assert_eq!(named(line.as_bytes()), expected, "{line:?}");
        }
        assert_eq!(
            named(b"#!/bin/\xff"),
            Some(&b"\xff"[..]),
            "bytes, never run"
        );
        assert_eq!(interpreter(b"#!/bin/\xff"), None);
    }

    #[test]
    fn haskells_interpreters_give_its_mode() {
        for name in HASKELLS {
            let line = format!("#!/usr/bin/env {name}");
            assert_eq!(
                Mode::for_interpreter(line.as_bytes()),
                Some(Mode::Haskell),
                "{line}"
            );
        }
    }

    #[test]
    fn ocamls_interpreters_give_its_mode() {
        for line in ["#!/usr/bin/env ocaml", "#!/usr/bin/ocamlrun ocaml"] {
            assert_eq!(
                Mode::for_interpreter(line.as_bytes()),
                Some(Mode::Ocaml),
                "{line}"
            );
        }
    }

    #[test]
    fn a_first_line_past_128_bytes_gives_nothing() {
        let at_most = format!("#!/bin/bash {}", "x".repeat(128 - 12));
        assert_eq!(at_most.len(), 128);
        assert_eq!(Mode::for_interpreter(at_most.as_bytes()), Some(Mode::Bash));
        let past = format!("{at_most}x");
        assert_eq!(Mode::for_interpreter(past.as_bytes()), None);
    }

    #[test]
    fn the_first_line_is_read_up_to_128_bytes_and_no_further() {
        let line = |text: &str| {
            let mut into = [0; FIRST_LINE_MAX + 1];
            first_line(&Rope::from(text), &mut into).map(<[u8]>::to_vec)
        };
        assert_eq!(line(""), Some(Vec::new()));
        assert_eq!(line("#!/bin/sh"), Some(b"#!/bin/sh".to_vec()));
        assert_eq!(line("#!/bin/sh\necho\n"), Some(b"#!/bin/sh".to_vec()));
        let at_most = "x".repeat(128);
        assert_eq!(line(&at_most), Some(at_most.clone().into_bytes()));
        assert_eq!(
            line(&format!("{at_most}\nmore")),
            Some(at_most.clone().into_bytes())
        );
        assert_eq!(line(&format!("{at_most}x")), None, "129 bytes");
        assert_eq!(line(&format!("{at_most}x\n")), None);
        // A character across the 129th byte: the line is longer than 128 bytes all the same.
        let across = format!("{}\u{e9}\n", "x".repeat(127));
        assert_eq!(line(&across), None);
        let long = format!("#!/bin/sh\n{}", "y".repeat(1 << 20));
        assert_eq!(line(&long), Some(b"#!/bin/sh".to_vec()));
    }
}
