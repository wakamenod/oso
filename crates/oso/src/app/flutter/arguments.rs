//! The extra arguments a person gives `flutter run` (ADR 0343, `flutter run`): the line they type
//! split into words, words written as a line again, and what the words tell of.
//!
//! Must not depend on: the editor's state, threads or the file system.
//!
//! - No shell reads the line: only blanks, quotes and backslashes mean something in it. A `$`, a
//!   `~` or a `*` stands for itself.
//! - What is said of a line never quotes it, as it may hold a secret.

use std::path::Path;

use oso_core::buffer::Buffer;

/// The option that names a file of values.
const FROM_FILE: &str = "--dart-define-from-file";

/// The words of `line`: parted by blanks, but not within `'…'`, where all stands for itself, nor
/// within `"…"`, where `\"` and `\\` stand for the character. Elsewhere a backslash does so for
/// any character.
///
/// # Errors
///
/// For a person, if a quote is not closed or nothing follows a backslash.
pub(in crate::app) fn split(line: &str) -> Result<Vec<String>, &'static str> {
    const OPEN: &str = "A quote in the arguments is not closed";
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut rest = line.chars();
    while let Some(c) = rest.next() {
        if c.is_whitespace() {
            words.extend(word.take());
            continue;
        }
        let word = word.get_or_insert_default();
        match c {
            '\'' => loop {
                match rest.next().ok_or(OPEN)? {
                    '\'' => break,
                    c => word.push(c),
                }
            },
            '"' => loop {
                match rest.next().ok_or(OPEN)? {
                    '"' => break,
                    '\\' => match rest.next().ok_or(OPEN)? {
                        c @ ('"' | '\\') => word.push(c),
                        c => word.extend(['\\', c]),
                    },
                    c => word.push(c),
                }
            },
            '\\' => word.push(rest.next().ok_or("The arguments end in a backslash")?),
            c => word.push(c),
        }
    }
    words.extend(word);
    Ok(words)
}

/// The words of `line`, if a run takes them.
///
/// # Errors
///
/// For a person, as [`split`]'s, or if they name a device.
pub(super) fn taken(line: &str) -> Result<Vec<String>, &'static str> {
    let words = split(line)?;
    if names_a_device(&words) {
        return Err("-d is not taken here: choose with M-x flutter-select-device");
    }
    Ok(words)
}

/// A line that [`split`] makes `words` of.
pub(super) fn join(words: &[String]) -> String {
    let special = |c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '\\');
    let words = words.iter().map(|word| {
        if word.is_empty() || word.contains(special) {
            format!("'{}'", word.replace('\'', r"'\''"))
        } else {
            word.clone()
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Whether one of `words` names a device, which oso chooses.
fn names_a_device(words: &[String]) -> bool {
    // `-d` takes its value in the same word too, and no other short option starts so.
    (words.iter()).any(|word| {
        word.starts_with("-d")
            || word
                .split('=')
                .next()
                .is_some_and(|name| name == "--device-id")
    })
}

/// Whether `words`, given in `directory`, name a file of values whose name may hold secrets.
pub(super) fn names_a_secret_file(words: &[String], directory: &Path) -> bool {
    let mut names = false;
    for (at, word) in words.iter().enumerate() {
        let Some(rest) = word.strip_prefix(FROM_FILE) else {
            continue;
        };
        let file = match rest.strip_prefix('=') {
            Some(file) => Some(file),
            None if rest.is_empty() => words.get(at + 1).map(String::as_str),
            None => None,
        };
        // One word may name several.
        names |= file.is_some_and(|file| {
            (file.split(',').chain([file]))
                .any(|file| Buffer::name_may_hold_secrets(&directory.join(file)))
        });
    }
    names
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn words(line: &str) -> Vec<String> {
        split(line).unwrap()
    }

    #[test]
    fn blanks_part_words_and_quotes_and_backslashes_keep_them() {
        assert_eq!(
            words("  --flavor dev\t-t lib/a.dart "),
            ["--flavor", "dev", "-t", "lib/a.dart"]
        );
        assert_eq!(
            words(r#"--a="x y" 'p "q'\ r '' "#),
            ["--a=x y", "p \"q r", ""]
        );
        assert_eq!(words(r#""a\"b\\c\d""#), [r#"a"b\c\d"#]);
        assert_eq!(
            words("$HOME ~/x *.dart a;b"),
            ["$HOME", "~/x", "*.dart", "a;b"]
        );
        assert!(words(" ").is_empty());
        for open in ["'a", "\"a", "\"a\\", "a\\"] {
            assert!(split(open).is_err(), "{open}");
        }
    }

    #[test]
    fn a_device_is_told_in_every_form() {
        for line in [
            "-d macos",
            "-dmacos",
            "--device-id macos",
            "--flavor a --device-id=x",
        ] {
            assert!(names_a_device(&words(line)), "{line}");
        }
        for line in [
            "--dart-define=A=b",
            "--debug",
            "--device-user 10",
            "-t lib/-d.dart",
            "",
        ] {
            assert!(!names_a_device(&words(line)), "{line}");
        }
    }

    #[test]
    fn a_line_that_a_run_does_not_take_says_why_and_quotes_none_of_it() {
        assert_eq!(taken("--flavor dev").unwrap(), ["--flavor", "dev"]);
        assert!(taken("").unwrap().is_empty());
        for (line, why) in [
            ("-d hunter2", "-d is not taken"),
            ("'hunter2", "not closed"),
        ] {
            let said = taken(line).unwrap_err();
            assert!(said.contains(why) && !said.contains("hunter2"), "{said}");
        }
    }

    #[test]
    fn a_file_whose_name_may_hold_secrets_is_told_in_every_form() {
        let secret = |line| names_a_secret_file(&words(line), Path::new("/work/app"));
        assert!(secret("--dart-define-from-file=.env"));
        assert!(secret("--dart-define-from-file conf/.env"));
        assert!(secret("--dart-define-from-file=a.json,.env"));
        assert!(secret(
            "--dart-define-from-file=a.json --dart-define-from-file=.env"
        ));
        assert!(!secret("--dart-define-from-file=config.json"));
        assert!(!secret("--dart-define-from-file"));
        assert!(!secret("-t .env"));
    }

    proptest! {
        #[test]
        fn a_line_made_of_words_gives_them_back(
            words in prop::collection::vec("[a-z '\"\\\\=$日\u{3000}]{0,6}", 0..6)
        ) {
            prop_assert_eq!(split(&join(&words)).unwrap(), words);
        }

        #[test]
        fn any_line_is_split_or_refused(line in ".{0,40}") {
            let _ = split(&line);
        }
    }
}
