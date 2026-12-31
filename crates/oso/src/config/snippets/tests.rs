//! Tests of what one snippet's file says (ADR 0383): its text and stops, its head and what is none, and
//! what is wrong with it, said by its line.
//!
//! Must not depend on: the file system; `look`'s tests read files.

use super::*;

fn read(text: &str) -> OwnSnippet {
    snippet_of("tfn", text, Some(Mode::Rust)).unwrap()
}

fn wrong(text: &str) -> (Option<usize>, String) {
    let Err(Wrong(line, why)) = snippet_of("tfn", text, None) else {
        panic!("{text:?} is right");
    };
    (line, why)
}

#[test]
fn a_file_is_its_text_under_its_name() {
    let own = read("fn ${1:name}() {\n    $0\n}\n");
    assert_eq!((&*own.word, own.description.as_deref()), ("tfn", None));
    assert_eq!(&*own.text, "fn name() {\n    \n}", "one line break less");
    let stops: Vec<Range<usize>> = own.stops.iter().flatten().cloned().collect();
    assert_eq!((own.stops.len(), stops), (2, Vec::from([3..7, 16..16])));
    // Only one is taken off, and Windows' are the buffer's.
    assert_eq!(&*read("a\n\n").text, "a\n");
    assert_eq!(&*read("a\r\nb\r\n").text, "a\nb");
}

#[test]
fn a_head_names_a_word_a_description_and_languages() {
    let text =
        "word = \"->\"\ndescription = \" An arrow \"\n\nmodes = [\"go\", \"rust\"]\n---\n→\n";
    let own = read(text);
    assert_eq!((&*own.word, &*own.text), ("->", "→"));
    assert_eq!(own.description.as_deref(), Some("An arrow"));
    // Its folder's language is among them once.
    assert_eq!(*own.modes, [Mode::Go, Mode::Rust]);
    let of = |own: OwnSnippet, mode| OwnSnippets(Arc::new([Arc::new(own)])).of(mode).count();
    assert_eq!((of(read(text), Mode::Go), of(read(text), Mode::C)), (1, 0));
    let everywhere = snippet_of("todo", "TODO", None).unwrap();
    assert_eq!(of(everywhere, Mode::Markdown), 1);
}

#[test]
fn a_text_with_such_a_line_of_its_own_is_no_head() {
    for text in [
        "---\ntitle: $1\n---\n",
        "\n\n---\nx",
        "# One\n\n---\n",
        "let a = 1;\nb();\n---\n",
        "a = 1\nno line of the kind",
    ] {
        let own = read(text);
        assert_eq!(own.description, None);
        let whole = text.strip_suffix('\n').unwrap_or(text).replace("$1", "");
        assert_eq!(&*own.text, whole, "{text:?}");
    }
}

#[test]
fn what_is_wrong_is_said_with_its_line_and_none_of_the_text() {
    for (text, line, part) in [
        ("", None, "no text"),
        ("description = \"a\"\n---\n", None, "no text"),
        ("wrd = \"a\"\n---\nx", Some(1), "alone"),
        ("\nword = \"a b\"\n---\nx", Some(2), "no blanks"),
        ("word = 3\n---\nx", Some(1), "quotes"),
        (
            "word = \"a\"\nmodes = [\"rsut\"]\n---\nx",
            Some(2),
            "names of languages",
        ),
        ("modes = \"rust\"\n---\nx", Some(1), "a list"),
        ("word = \n---\nx", Some(1), "name = value"),
        (
            "description = \"a\"\n---\nx\ny\u{7}",
            Some(4),
            "control character",
        ),
    ] {
        let (at, why) = wrong(text);
        assert_eq!(at, line, "{text:?}: {why}");
        assert!(why.contains(part), "{text:?}: {why}");
        assert!(!why.contains("rsut") && !why.contains("wrd"), "{why}");
    }
}

#[test]
fn shell_s_and_php_s_variables_stay_as_written() {
    let own = read("for f in \\$files; do echo \"\\${f}\" \\$HOME; done$0");
    assert_eq!(&*own.text, "for f in $files; do echo \"${f}\" $HOME; done");
}

#[test]
fn a_head_nested_deep_ends_no_thread() {
    let deep = format!("modes = {}\n---\nx", "[".repeat(4000));
    assert_eq!(wrong(&deep).0, Some(1));
}
