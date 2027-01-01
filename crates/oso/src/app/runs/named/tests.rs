//! Tests of the names read from a project's own files (ADR 0361), hostile ones too.
//!
//! Must not depend on: files or processes; each text is in its test.

use proptest::prelude::*;

use super::{MAX_BYTES, MAX_NAMES, Reads, Unlisted, at, is_name, names, scripts};

fn recipes(text: &str, system: &str) -> Vec<String> {
    names(Reads::Justfile, text.as_bytes(), system)
}

fn targets(text: &str) -> Vec<String> {
    names(Reads::Makefile, text.as_bytes(), "macos")
}

/// What is at the cursor, `|` in `text`.
fn at_mark(reads: Reads, text: &str) -> Option<Result<String, Unlisted>> {
    let cursor = text.find('|').expect("a cursor");
    at(reads, &text.replacen('|', "", 1), cursor, "macos")
}

fn finds(reads: Reads, text: &str, name: &str) {
    assert_eq!(at_mark(reads, text), Some(Ok(name.to_owned())), "{text}");
}

#[test]
fn a_name_is_never_an_option_or_a_variable() {
    for name in ["ci", "test:unit", "build/x.o", "a_b-c", "@scope/x"] {
        assert!(is_name(name), "{name}");
    }
    for name in [
        "",
        "-f",
        "--eval",
        "A=b",
        "a b",
        "$(rm)",
        "a;b",
        "`a`",
        "a\nb",
        "é",
        "a\u{202e}b",
        "a\u{1b}[m",
        "a\0",
    ] {
        assert!(!is_name(name), "{name}");
    }
    assert!(!is_name(&"x".repeat(101)));
}

#[test]
fn a_justfile_gives_the_recipes_that_need_no_argument() {
    let text = r#"
set shell := ["bash", "-c"]
export NAME := "x"
version := `git describe`
alias t := test
import 'other.just'
mod sub

# Runs all.
default: lint test
@quiet:
    echo hidden: no
test filter='a: b' *rest:
	cargo test {{filter}}
many +files:
    cat {{files}}
some +files="a b":
    cat {{files}}
one name:
two $name="x" other=("a" + "b"): lint
three other=("a" + "b") name:
lint: # a comment: yes
    lint
_helper:
long a='x' \
    b='y':
    echo
"#;
    let names = ["default", "quiet", "test", "some", "two", "lint", "long"];
    assert_eq!(recipes(text, "macos"), names);
}

#[test]
fn a_justfile_s_attributes_hide_private_recipes_and_other_systems() {
    let text = "[private]\nsecret:\n[linux]\nopen:\n    xdg-open x\n[macos]\n[confirm(\"a ] b\")]\n\
                open:\n    open x\n[linux]\nonly:\n[unix]\nboth:\n[no-cd, private]\nother:\nlast:\n";
    assert_eq!(recipes(text, "macos"), ["open", "both", "last"]);
    assert_eq!(recipes(text, "linux"), ["open", "only", "both", "last"]);
    assert_eq!(recipes(text, "windows"), ["last"]);
}

#[test]
fn a_string_over_lines_in_a_justfile_holds_no_recipe() {
    let text =
        "a := '''\nno:\n'''\nb := \"x\\\"\nnor:\n\"\nc := 'y\nneither:\n'\nyes:\n    '\nlast:\n";
    assert_eq!(recipes(text, "macos"), ["yes", "last"]);
}

#[test]
fn a_makefile_gives_the_targets_it_names() {
    let text = "CC := cc\nFLAGS = a:b\nexport X := y\n.PHONY: all clean\ninclude a:b\n\
                all: main.o util.o\n\tcc -o all: x\nmain.o util.o: %.h\n%.o: %.c\n\tcc $<\n\
                $(OUT): x\nclean:: # x\n\trm x\nall: CFLAGS = -g\ndebug: CFLAGS += -g\n\
                define rule\nno: x\nendef\nifeq (a:b,c)\nsome: x\nelse\nother: x\nendif\ngen.c gen.h &: gen\nlong \\\n  names: x\n\
                # commented: x\nlast: ; echo a=b\n";
    let names = [
        "all", "main.o", "util.o", "clean", "gen.c", "gen.h", "long", "names", "last",
    ];
    assert_eq!(targets(text), names);
}

#[test]
fn a_recipe_is_at_the_cursor_on_its_lines_and_those_right_above() {
    for text in [
        "|ci: lint\n    true\n",
        "ci: lint|\n    true\n",
        "ci: lint\n|    true\n",
        "ci:\n    a\n\n    b|\n",
        "ci:\n    a\n|\n    b\n",
        "ci:\n    a|",
        "ci:|",
        "# Runs |all.\nci:\n",
        "x := '1'\n# A.\n[confirm(\"a\")|]\nci:\n",
        "[private]\nno:\n    a\nci:\n|    a\n",
        "ci a='x' \\\n    b=|'y':\n    a\n",
        "@ci:\r\n    a|\r\n",
    ] {
        finds(Reads::Justfile, text, "ci");
    }
    for text in [
        "|",
        "|\nci:\n    a\n",
        "ci:\n    a\n|",
        "ci:\n    a\n|\ndeploy:\n    b\n",
        "# Alone.|\n\nci:\n",
        "ci:\n    a\nx := |'1'\n",
        "ci:\n    a\n# Last.|\n",
        "set shell := ['a']|\nci:\n",
        "alias c := ci|\nci:\n",
        "a := '''\nno:|\n'''\nci:\n",
    ] {
        assert_eq!(at_mark(Reads::Justfile, text), None, "{text}");
    }
}

#[test]
fn a_recipe_that_is_not_listed_says_why() {
    for (text, why) in [
        ("one name:\n    |a\n", Unlisted::Argument),
        ("many +files:|\n", Unlisted::Argument),
        ("_a:|\n", Unlisted::Private),
        ("[private]\n|a:\n", Unlisted::Private),
        (
            "[linux]\na:\n    |x\n[macos]\na:\n    y\n",
            Unlisted::System,
        ),
    ] {
        assert_eq!(at_mark(Reads::Justfile, text), Some(Err(why)), "{text}");
    }
    let odd = "a*b:\n\t|x\n";
    assert_eq!(at_mark(Reads::Makefile, odd), Some(Err(Unlisted::Name)));
}

#[test]
fn a_target_is_at_the_cursor_and_a_pattern_or_a_variable_is_none() {
    for text in [
        "|ci: x\n\ttrue\n",
        "a:\n\tx\nci:\n\ttrue|\n",
        "# Runs |all.\nci:\n\ttrue\n",
        "ci:\n\ta\n\n# b\n|\tb\n",
        "ci:\nifdef X\n\ta|\nelse\n\tb\nendif\n\tc\n",
        "ci:\nifdef X\n\ta\nendif\n\tc|",
        "ci other: x\n\ta|\n",
        "other ci|: x\n\ta\n",
        "other c|i: x\n",
        "ci \\\n  other|: x\n",
    ] {
        finds(Reads::Makefile, text, "ci");
    }
    for text in [
        "ci:\n\ta\n|\nb:\n",
        "%.o: %.c\n\tcc| $<\n",
        "$(OUT): x\n\ta|\n",
        "ci:\n\ta\n%.o: %.c\n\tcc|\n",
        "ci:\n\ta\nX := b|\n",
        "ci:\n\ta\nci: X = 1|\n",
        ".PHONY: ci|\nci:\n",
        "ifdef X\nci:|\n\ta\nendif\n",
        "ci:\nifdef X\nother:\n\ta|\nendif\n",
        "define a\nci:|\nendef\n",
        ".RECIPEPREFIX = >\nci:|\n",
    ] {
        assert_eq!(at_mark(Reads::Makefile, text), None, "{text}");
    }
}

#[test]
fn a_package_gives_its_scripts() {
    let text =
        r#"{"name":"x","scripts":{"test:unit":"x","build":"tsc","-bad":"x","a b":"x","n":1}}"#;
    assert_eq!(scripts(text), ["build", "test:unit"], "by name");
    for text in ["", "[]", "{", r#"{"scripts":[]}"#, r#"{"scripts":"x"}"#] {
        assert!(scripts(text).is_empty(), "{text}");
    }
}

#[test]
fn a_file_gives_each_name_once_and_no_more_than_the_most() {
    let many: String = (0..300).map(|n| format!("t{n}:\nt{n}:\n")).collect();
    assert_eq!(targets(&many).len(), MAX_NAMES);
    assert_eq!(recipes(&many, "macos").len(), MAX_NAMES);
}

const ALL: [Reads; 3] = [Reads::Justfile, Reads::Makefile, Reads::PackageJson];

#[test]
fn a_file_too_large_or_not_utf_8_gives_nothing() {
    let large = [&b"a:\n"[..], &vec![b'\n'; MAX_BYTES][..]].concat();
    for reads in [Reads::Justfile, Reads::Makefile] {
        assert_eq!(names(reads, &large[..MAX_BYTES], "macos"), ["a"]);
        assert!(names(reads, &large, "macos").is_empty());
        assert!(names(reads, b"a:\n\xff", "macos").is_empty());
        assert_eq!(names(reads, "\u{feff}a:\n".as_bytes(), "macos"), ["a"]);
    }
}

#[test]
fn hostile_files_give_only_names_and_few() {
    let full = |part: &str| part.repeat(MAX_BYTES / part.len());
    let texts = [
        // Many names, and one name many times.
        (0..90_000).map(|n| format!("n{n}:\n")).collect(),
        full("a:\n"),
        full("a "),
        full("a ") + ":",
        // One long line, deep nesting, and marks that never close.
        full("a"),
        full("("),
        full("a=("),
        full("["),
        full("{\"scripts\":"),
        full("'"),
        full("\"\\"),
        full("`'\""),
        full("\\\n"),
        full("define\n"),
        full("ifeq\n"),
        full("a:\u{202e}-b:\n"),
        full("a\0:\n"),
    ];
    for text in &texts {
        for reads in ALL {
            let names = names(reads, text.as_bytes(), "macos");
            assert!(names.len() <= MAX_NAMES);
            assert!(names.iter().all(|name| is_name(name)), "{names:?}");
            for cursor in [0, text.len() / 2, text.len()] {
                if let Some(Ok(name)) = at(reads, text, cursor, "macos") {
                    assert!(is_name(&name), "{name}");
                }
            }
        }
    }
}

proptest! {
    #[test]
    fn any_text_is_read_and_gives_only_names(text in r#"([a-c@:=+*$%&'"`\\()\[\]{}#é\r\n\t ]|:=|'''|define|private){0,60}"#) {
        for name in [recipes(&text, "macos"), targets(&text), scripts(&text)].concat() {
            prop_assert!(is_name(&name));
        }
    }

    #[test]
    fn what_is_at_a_cursor_is_in_the_list(
        text in r#"([ab@:=*$%'\\\[\]#\n\t ]|:=|\na:|\n\t|private|ifdef|endif){0,40}"#,
        cursor in 0_usize..200,
    ) {
        for reads in [Reads::Justfile, Reads::Makefile] {
            if let Some(Ok(name)) = at(reads, &text, cursor.min(text.len()), "macos") {
                prop_assert!(names(reads, text.as_bytes(), "macos").contains(&name));
            }
        }
    }
}
