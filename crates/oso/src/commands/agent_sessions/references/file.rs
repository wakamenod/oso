//! What a project's file chosen after an `@` puts in a session's draft (ADR 0373): `@PATH `, which
//! has the CLI attach the file, or the path alone, which attaches nothing.
//!
//! Must not depend on: the app, the terminal or I/O; pure functions over the text.
//!
//! - The path alone goes in for a file that may hold secrets, as an `@` before it would put its
//!   text in the message, for a session that reads no `@PATH`, as opencode's, and for a name the CLI
//!   is not known to take as one after an `@`.
//! - The path alone never attaches a file nor starts a command itself: a relative one that starts
//!   with a sign of either gets `./` before it, an absolute one `file `.
//! - No text put in holds a name of oso's own, as `@cursor`: a file named so goes as its path alone.
//! - A name no text can say safely is not offered at all: one with a control or invisible
//!   character, a blank but a space, an `@` after a space, or a name of oso's own inside it.

use oso_core::buffer::Buffer;
use oso_core::display_map::cell::is_invisible;
use oso_core::editor::{FilePut, ReferenceFiles};

use super::Reference;

/// The signs besides letters and digits that a path after an `@` may hold, as measured with version
/// 2.1.358; a space too, in quotes.
const PLAIN: &str = "_-./+[]";

/// [`put`] for the file at `path` from the root of `files`: written from where the session runs if it
/// is inside, else whole. It goes as its path alone if it is `withheld` or its name says that it may
/// hold secrets: no link is offered, so the name is the file's own.
pub(crate) fn put_file(
    files: &ReferenceFiles,
    path: &str,
    withheld: bool,
    before: Option<char>,
) -> Option<FilePut> {
    let whole = files.root.join(path);
    let written = whole.strip_prefix(&files.directory).unwrap_or(&whole);
    let alone = withheld || !files.mentions || Buffer::name_may_hold_secrets(&whole);
    put(written.to_str()?, alone, before)
}

/// What the file at `path` puts in after `before`, the character before its `@` if there is one:
/// `path` is as the session's directory leads to it, or whole, and `alone` says that the file must
/// not be attached. `None` for a file that is not offered.
fn put(path: &str, alone: bool, before: Option<char>) -> Option<FilePut> {
    let unsafe_char = |c: char| {
        c.is_control() || is_invisible(c) || c == '\u{feff}' || (c.is_whitespace() && c != ' ')
    };
    if path.is_empty() || path.chars().any(unsafe_char) || path.contains(" @") {
        return None;
    }
    let plain = |c: char| c.is_alphanumeric() || PLAIN.contains(c);
    let written = format!("{path} ");
    // A name of oso's own inside it: the send would put the cursor's lines there.
    let named = |(at, sign): (usize, &str)| Reference::at_start(&written[at + sign.len()..]);
    if written
        .match_indices(['@', '＠'])
        .any(|sign| named(sign).is_some())
    {
        return None;
    }
    // `@cursor` is oso's own name, and so is the start of `@cursor+a`: such a file goes as its path.
    let spaced = path.contains(' ') && path.trim() == path;
    let attaches = !alone
        && path.chars().all(|c| plain(c) || (spaced && c == ' '))
        && Reference::at_start(&written).is_none();
    // Without quotes the CLI would take the name to its first space.
    let written = match attaches && spaced {
        true => format!("\"{path}\" "),
        false => written,
    };
    let gap = match before {
        Some(last) if !last.is_whitespace() => " ",
        _ => "",
    };
    let sign = match path.chars().next() {
        _ if attaches => "@",
        Some('@' | '!' | '#') => "./",
        // As a send writes it: a `/` first may be a command, to opencode even after a space.
        Some('/') => "file ",
        _ => "",
    };
    Some(FilePut {
        text: format!("{gap}{sign}{written}"),
        attaches,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_file_is_written_from_where_the_session_runs() {
        let files = |directory: &str, mentions| ReferenceFiles {
            root: "/w".into(),
            directory: directory.into(),
            mentions,
            put: put_file,
        };
        let put = |directory: &str, path| {
            put_file(&files(directory, true), path, false, None).map(|put| put.text)
        };
        assert_eq!(put("/w", "src/a.rs").unwrap(), "@src/a.rs ");
        assert_eq!(put("/w/src", "src/a.rs").unwrap(), "@a.rs ");
        assert_eq!(put("/w/src", "b.rs").unwrap(), "@/w/b.rs ");
        assert_eq!(put("/w/src", ".env").unwrap(), "file /w/.env ");
        let alone = put_file(&files("/w", false), "src/a.rs", false, None).unwrap();
        assert_eq!((alone.text.as_str(), alone.attaches), ("src/a.rs ", false));
        let held = put_file(&files("/w", true), "src/a.rs", true, None).unwrap();
        assert_eq!((held.text.as_str(), held.attaches), ("src/a.rs ", false));
    }

    /// A file named as one of oso's own names must not have the send put the cursor's lines in.
    #[test]
    fn a_file_named_as_osos_own_names_goes_as_its_path() {
        for name in ["cursor", "region", "diagnostics"] {
            for path in [name.to_owned(), format!("{name}+a"), format!("{name}を.md")] {
                assert_eq!(said(&path, false, ""), Some((format!("{path} "), false)));
            }
            for path in [
                format!("{name}.rs"),
                format!("src/{name}"),
                format!("{name}s"),
            ] {
                assert_eq!(said(&path, false, ""), Some((format!("@{path} "), true)));
            }
            for path in [format!("日@{name}"), format!("(＠{name}")] {
                assert_eq!(said(&path, false, ""), None, "{path}");
            }
        }
    }

    fn said(path: &str, secret: bool, before: &str) -> Option<(String, bool)> {
        put(path, secret, before.chars().next_back()).map(|put| (put.text, put.attaches))
    }

    #[test]
    fn a_plain_file_is_attached_as_a_word_of_its_own() {
        for (before, text) in [
            ("", "@src/a.rs "),
            ("see ", "@src/a.rs "),
            ("see\n", "@src/a.rs "),
            ("これを", " @src/a.rs "),
            ("(", " @src/a.rs "),
        ] {
            assert_eq!(
                said("src/a.rs", false, before),
                Some((text.into(), true)),
                "{before:?}"
            );
        }
        for (path, text) in [
            ("app/[id]/page.tsx", "@app/[id]/page.tsx "),
            ("a b.md", "@\"a b.md\" "),
            ("/x/a b/c.md", "@\"/x/a b/c.md\" "),
        ] {
            assert_eq!(said(path, false, ""), Some((text.into(), true)), "{path}");
        }
        assert_eq!(said("/x/a.rs", false, ""), Some(("@/x/a.rs ".into(), true)));
    }

    #[test]
    fn a_file_that_may_hold_secrets_is_never_attached() {
        for (path, before, text) in [
            (".env", "", ".env "),
            (".env", "see", " .env "),
            ("@secret/.env", "", "./@secret/.env "),
            ("/x/.env", "", "file /x/.env "),
            ("#keys", "", "./#keys "),
            ("!keys", "", "./!keys "),
        ] {
            assert_eq!(
                said(path, true, before),
                Some((text.into(), false)),
                "{path}"
            );
        }
    }

    #[test]
    fn a_name_not_known_to_be_read_whole_goes_as_its_path() {
        for path in [" a.md", "a b#.md", "a#L3", "it's.md", "a,b", "a\\b", "a\"b"] {
            assert_eq!(
                said(path, false, ""),
                Some((format!("{path} "), false)),
                "{path}"
            );
        }
        assert_eq!(
            said("@types/a.ts", false, ""),
            Some(("./@types/a.ts ".into(), false))
        );
    }

    #[test]
    fn a_name_no_text_says_safely_is_not_offered() {
        for path in [
            "",
            "a\nb",
            "a\u{1b}b",
            "a\u{200b}b",
            "a\u{3000}@b",
            "a\u{feff}b",
            "a @b.md",
        ] {
            assert_eq!(put(path, false, None), None, "{path:?}");
            assert_eq!(put(path, true, None), None, "{path:?}");
        }
    }

    /// Whatever the name, no `@` stands at a word's start unless the file is to be attached, and
    /// nothing put in an empty draft starts a command.
    #[test]
    fn a_path_alone_attaches_nothing_and_runs_nothing() {
        let signs = ['@', '/', '!', '#', ' ', 'a', '.', '"'];
        for n in 0..signs.len().pow(4) {
            let path: String = (0..4)
                .map(|i| signs[n / signs.len().pow(i) % signs.len()])
                .collect();
            for (secret, before) in [(true, ""), (true, "x"), (false, ""), (false, "x ")] {
                let Some(put) = put(&path, secret, before.chars().next_back()) else {
                    continue;
                };
                assert!(!(secret && put.attaches));
                let whole = format!("{before}{}", put.text);
                let words = whole
                    .split(char::is_whitespace)
                    .filter(|word| word.starts_with('@'));
                assert_eq!(words.count(), usize::from(put.attaches), "{whole:?}");
                assert!(!whole.starts_with(['/', '!', '#']), "{whole:?}");
            }
        }
    }
}
