//! Tests of the Groovy reader (ADR 0363): the pieces of a build file and of a class, strings and
//! the code in them, when a `/` divides, what an outline lists, and that what is typed changes nothing past its line.
//!
//! Must not depend on: anything but the reader.

use std::time::Duration;

use proptest::prelude::*;

use super::Token::*;
use super::*;
use crate::test_time::costs_its_length;

/// Each piece of `text`, but signs, with what it is.
fn pieces(text: &str) -> Vec<(&str, Token)> {
    let mut state = State::default();
    let mut out = Vec::new();
    for line in text.split_inclusive('\n') {
        state.read(line, |range, token| out.push((&line[range], token)));
    }
    let signs = |token| {
        matches!(
            token,
            Open(_) | Close(_) | Semicolon | Comma | Equals | Operator
        )
    };
    out.retain(|(_, token)| !signs(*token));
    out
}

fn after(text: &str) -> State {
    let mut state = State::default();
    for line in text.split_inclusive('\n') {
        state.read(line, |_, _| {});
    }
    state
}

#[test]
fn a_build_file() {
    assert_eq!(
        pieces(
            "plugins {\n  id 'java' version \"1.$v\"\n}\n// Two.\ndependencies {\n  implementation project(':a')\n  api(group: 'b', name: c)\n}\ntasks.named('test') { it.enabled = false }\next.d = 1.5\nsourceCompatibility = JavaVersion.VERSION_21\n"
        ),
        [
            ("plugins", Call),
            ("id", Call),
            ("'java'", String),
            ("version", Name),
            ("\"1.", String),
            ("$", Interpolation),
            ("v", Name),
            ("\"", String),
            ("// Two.", Comment),
            ("dependencies", Call),
            ("implementation", Call),
            ("project", Call),
            ("':a'", String),
            ("api", Call),
            ("group", Key),
            ("'b'", String),
            ("name", Key),
            ("c", Name),
            ("tasks", Name),
            ("named", Call),
            ("'test'", String),
            ("it", Name),
            ("enabled", Property),
            ("false", Constant),
            ("ext", Name),
            ("d", Property),
            ("1.5", Number),
            ("sourceCompatibility", Name),
            ("JavaVersion", Type),
            ("VERSION_21", Constant),
        ]
    );
}

#[test]
fn a_class() {
    assert_eq!(
        pieces(
            "#!/usr/bin/env groovy\n@a.B(1) class A extends C {\n  private int b\n  def d(E e) { this.b in e.class ? f : null }\n}\ntrait T {}\nrecord = trait\nx as String\ndefault: 1\n@interface I {}\n"
        ),
        [
            ("#!/usr/bin/env groovy", Comment),
            ("@a.B", Annotation),
            ("1", Number),
            ("class", Keyword),
            ("A", Type),
            ("extends", Keyword),
            ("C", Type),
            ("private", Keyword),
            ("int", Keyword),
            ("b", Name),
            ("def", Keyword),
            ("d", Call),
            ("E", Type),
            ("e", Name),
            ("this", Keyword),
            ("b", Property),
            ("in", Keyword),
            ("e", Name),
            ("class", Property),
            ("f", Name),
            ("null", Constant),
            ("trait", Keyword),
            ("T", Type),
            ("record", Name),
            ("trait", Name),
            ("x", Name),
            ("as", Keyword),
            ("String", Type),
            ("default", Keyword),
            ("1", Number),
            ("@interface", Keyword),
            ("I", Type),
        ]
    );
}

#[test]
fn a_name_in_capitals_is_a_constant_but_where_a_type_stands() {
    let first = |text| pieces(text)[0].1;
    for text in ["MAX_SIZE = 1", "_A1 + b", "AB"] {
        assert_eq!(first(text), Constant, "{text}");
    }
    for text in ["URL a", "T a", "T", "Ab", "AB {"] {
        assert_eq!(first(text), Type, "{text}");
    }
    assert_eq!(first("URL('a')"), Call);
    let names = |text| -> Vec<&str> { listed(text).into_iter().map(|one| one.1).collect() };
    assert_eq!(
        names("class DSL\n{\n  Map<A, URL> b() {\n  }\n  URL[] c() {\n  }\n}\n"),
        ["DSL", "b", "c"]
    );
}

#[test]
fn strings_and_the_code_in_them() {
    let strings = |text| -> Vec<&str> {
        let all = pieces(text).into_iter();
        all.filter(|(_, token)| *token == String)
            .map(|(piece, _)| piece)
            .collect()
    };
    assert_eq!(
        strings("'a\\'$b' \"c\\\"\" 'd"),
        ["'a\\'$b'", "\"c\\\"\"", "'d"]
    );
    assert_eq!(strings("'''a\n 'b'\n''' + c"), ["'''a", " 'b'", "'''"]);
    assert_eq!(strings("$/a/b $$c $/ d\n/$ + e"), ["$/a/b $$c $/ d", "/$"]);
    assert_eq!(
        pieces("\"a${b.c { \"d${e}\" } }f $g.h. $1\""),
        [
            ("\"a", String),
            ("${", Interpolation),
            ("b", Name),
            ("c", Call),
            ("\"d", String),
            ("${", Interpolation),
            ("e", Name),
            ("}", Interpolation),
            ("\"", String),
            ("}", Interpolation),
            ("f ", String),
            ("$", Interpolation),
            ("g", Name),
            ("h", Property),
            (". $1\"", String),
        ]
    );
}

#[test]
fn a_backslash_in_a_slashy_string_escapes_a_slash_alone() {
    let strings = |text| -> Vec<&str> {
        (pieces(text).into_iter())
            .filter(|one| one.1 == String)
            .map(|one| one.0)
            .collect()
    };
    assert_eq!(strings(r"x = /a\\d/ + b"), [r"/a\\d/"]);
    assert_eq!(strings(r"x = /a\/b/ + c"), [r"/a\/b/"]);
    // Its last `/` is escaped, so nothing closes it.
    assert_eq!(strings(r"x = /\\/ + b"), Vec::<&str>::new());
    assert_eq!(strings(r"x = /\\/ + b / c"), [r"/\\/ + b /"]);
}

#[test]
fn a_slash_divides_after_a_value() {
    let has_string = |text| pieces(text).iter().any(|(_, token)| *token == String);
    for text in [
        "a = /b\\/c/",
        "a =~ /b/",
        "f(/a/, 1)",
        "println /a/",
        "[/a/]",
        "return /a/",
        "/a/",
    ] {
        assert!(has_string(text), "{text}");
    }
    for text in [
        "a / b / c",
        "a/b/c",
        "f(a) / 2 / 3",
        "a[1]/2/3",
        "4 / 2 / 1",
        "a = / b",
        "b /= 2 / 3",
    ] {
        assert!(!has_string(text), "{text}");
    }
}

#[test]
fn what_is_typed_changes_nothing_past_its_line() {
    let deep = after("a {\n");
    for line in [
        "'b",
        "\"b",
        "\"b${c",
        "\"b${c {",
        "\"b${\"d${",
        "x = /b",
        "x = /b${c/",
        "'\\",
        "\"$",
    ] {
        assert_eq!(after(&format!("a {{\n{line}\n")), deep, "{line}");
    }
    for line in ["/*", "'''", "\"\"\"", "$/", "\"\"\"${"] {
        assert_ne!(after(&format!("a {{\n{line}\n")), deep, "{line}");
    }
    // Brackets in a string, a comment or a `${…}` count for nothing.
    assert_eq!(after("a { '{' /* { */ \"${b { ( } }\" // {\n"), deep);
}

#[test]
fn brackets_say_how_deep_they_are() {
    let mut depths = Vec::new();
    State::default().read("}a(b[1]) {", |_, token| {
        if matches!(token, Open(_) | Close(_)) {
            depths.push(token);
        }
    });
    assert_eq!(
        depths,
        [Close(0), Open(0), Open(1), Close(1), Close(0), Open(0)]
    );
}

/// Each definition of `text`: its kind, its name, and its first and last line.
fn listed(text: &str) -> Vec<(Kind, &str, usize, usize)> {
    let (mut state, mut open, mut found) = (State::default(), Vec::new(), Vec::new());
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        state.read_definitions((start, line), &mut open, |one| found.push(one));
        start += line.len();
    }
    found.extend(open.into_iter().filter_map(Definition::listed));
    found.sort_by_key(|one| one.range.start);
    let row = |at: usize| text[..at].matches('\n').count();
    let found = found.into_iter();
    found
        .map(|one| {
            let last = row(one.range.end - 1);
            (one.kind, &text[one.name], row(one.range.start), last)
        })
        .collect()
}

#[test]
fn a_build_files_blocks_and_tasks() {
    use Kind::*;
    assert_eq!(
        listed(
            "plugins { id 'java' }\next.a = { b { } }\nandroid {\n  defaultConfig {\n    ndk {\n    }\n  }\n  c 1\n}\ntasks.register('d', Copy) {\n  from('e') {\n  }\n}\ntask f(type: G) {\n}\ntask h\ntasks.withType(I).configureEach {\n}\nallprojects { p ->\n  repositories {\n  }\n}\nif (a) {\n  b {\n  }\n}\nid 'x'\n"
        ),
        [
            (Block, "plugins", 0, 0),
            (Block, "android", 2, 8),
            (Block, "defaultConfig", 3, 6),
            (Block, "d", 9, 12),
            (Block, "from", 10, 11),
            (Block, "f", 13, 14),
            (Block, "tasks.withType", 16, 17),
            (Block, "allprojects", 18, 21),
            (Block, "repositories", 19, 20),
        ]
    );
}

#[test]
fn a_block_whose_string_has_code_or_is_a_name_goes_by_its_call() {
    let names = |text| -> Vec<&str> { listed(text).into_iter().map(|one| one.1).collect() };
    assert_eq!(
        names("node {\n  stage(\"Build ${x}\") {\n  }\n}\n"),
        ["node", "stage"]
    );
    assert_eq!(names("tasks.register(\"a$b\") {\n}\n"), ["tasks.register"]);
    assert_eq!(
        names("tasks.register(name, Copy) {\n}\n"),
        ["tasks.register"]
    );
    // With no closure it is no block, and one as deep as a stage in `stages` is not listed.
    assert_eq!(names("tasks.register(\"a$b\")\n"), Vec::<&str>::new());
    assert_eq!(
        names("a {\n  b {\n    stage(\"c$d\") {\n    }\n  }\n}\n"),
        ["a", "b"]
    );
}

#[test]
fn a_jenkinsfiles_stages() {
    use Kind::*;
    assert_eq!(
        listed(
            "pipeline {\n  agent any\n  stages {\n    stage('Build') {\n      steps {\n        sh 'make'\n      }\n    }\n    stage(\"Test\") {\n    }\n  }\n}\nnode {\n  stage('a') {\n  }\n}\ndef b(c) {\n  stage('d') {\n  }\n}\n"
        ),
        [
            (Block, "pipeline", 0, 11),
            (Block, "stages", 2, 10),
            (Block, "Build", 3, 7),
            (Block, "Test", 8, 9),
            (Block, "node", 12, 15),
            (Block, "a", 13, 14),
            (Method, "b", 16, 19),
        ]
    );
}

#[test]
fn types_and_their_methods() {
    use Kind::*;
    assert_eq!(
        listed(
            "@A(b = 'c')\nclass D extends E\n  implements F {\n  int g = h(1)\n  D(int i) {\n    j { }\n    def k = { }\n  }\n  static Map<K, List<V>> l(\n    int m\n  )\n  {\n  }\n  def \"n o\"() { }\n  interface P {\n    String q()\n    void r(int s) throws T\n  }\n}\nenum U { V }\ntrait W { }\ndef x() { new Y() { void z() { } } }\n"
        ),
        [
            (Type, "D", 1, 18),
            (Method, "D", 4, 7),
            (Method, "l", 8, 12),
            (Method, "n o", 13, 13),
            (Interface, "P", 14, 17),
            (Method, "q", 15, 15),
            (Method, "r", 16, 16),
            (Type, "U", 19, 19),
            (Type, "W", 20, 20),
            (Method, "x", 21, 21),
        ]
    );
}

/// A crafted line costs its length.
#[test]
fn long_lines_cost_their_length() {
    for part in [
        "/",
        "= / ",
        "\"${",
        "a ",
        "$",
        "\\",
        "'''",
        "1.",
        "@a.",
        "{",
        "\"$a.b\" ",
    ] {
        let line = |by: usize| part.repeat((1 << 20) / part.len() / by);
        costs_its_length(Duration::from_secs(1), part, line, |line| {
            State::default().read(line, |_, _| {});
        });
    }
}

proptest! {
    /// Pieces are apart, ascending, never empty, on characters, and hold all but blanks.
    #[test]
    fn prop_pieces_cover_a_line(text in "([a-zA-Z0-9éあ_ \n'\"/$\\\\{}()\\[\\].,:;=@#*+-]|\\$\\{|'''|\"\"\"|\\$/|/\\$|/\\*|\\*/){0,60}") {
        let mut state = State::default();
        for line in text.split_inclusive('\n') {
            let mut end = 0;
            state.read(line, |range, _| {
                assert!(range.start >= end && range.end > range.start);
                assert!(line[end..range.start].trim_ascii().is_empty());
                assert!(line.is_char_boundary(range.end));
                end = range.end;
            });
            prop_assert!(line[end..].trim_ascii().is_empty());
        }
    }
}
