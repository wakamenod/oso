//! Tests of Groovy's rules (ADR 0363): text as Gradle's own examples are written is a fixed point
//! of them, asked as a whole and line by line, new lines, strings over lines and comments, what the rules
//! leave to the person, and the answer past the budget.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use super::tests::{misindented, new_lines, reindented};
use super::{Answer, Budget, Line, Settings, groovy};
use crate::display_map::TabWidth;
use crate::rope::Rope;
use crate::test_time::costs_its_length;

#[track_caller]
fn fixed(text: &str) {
    assert_eq!(misindented(groovy, text), [], "{text}");
    // Each line alone too, its anchor looked for from there.
    let rope = Rope::from(text);
    for (row, line) in text.split('\n').enumerate() {
        let answer = groovy(
            &rope,
            Settings::default(),
            &[Line::Row(row)],
            &mut Budget::new(),
        )[0];
        let written = super::pass::measure(line, TabWidth::default());
        if let Answer::Column(column) = answer
            && !written.blank
        {
            assert_eq!(column, written.column, "line {row} alone: {line}");
        }
    }
}

/// The column of a new line where `|` is in `marked`, or none to keep.
#[track_caller]
fn new_line(marked: &str) -> Option<usize> {
    let at = marked.find('|').expect("a mark");
    let text = marked.replacen('|', "", 1);
    match new_lines(groovy, &text, &[at])[0] {
        Answer::Column(column) => Some(column),
        Answer::Keep => None,
    }
}

#[test]
fn a_build_file() {
    fixed(
        r#"import org.gradle.api.*

plugins {
    id 'java'
    id 'org.springframework.boot' version '3.2.0'
}

repositories {
    mavenCentral()
    maven {
        url = uri("https://repo.example.com/${name}")
    }
}

dependencies {
    implementation 'a:b:1.0'
    implementation('c:d:2.0') {
        exclude group: 'e'
    }
    implementation platform('f:g:3.0'),
        'h:i:4.0'
}

tasks.register('copyAll', Copy) {
    dependsOn 'classes', 'jar'
    from(sourceSets.main.output) {
        include '**/*.class'
    }
    doLast {
        println "done: ${files.collect { it.name }}"
    }
}

ext {
    versions = [
        'a': '1.0',
        b  : [
            c: 2,
        ],
    ]
    names = files
        .findAll { it.name }
        .collect {
            it.name
        }
        ?.join(',')
}

tasks.withType(Test).configureEach { task, other ->
    useJUnitPlatform()
}
"#,
    );
}

#[test]
fn a_jenkinsfile() {
    fixed(
        r#"@Library('shared') _

pipeline {
    agent any
    environment {
        A = credentials('b')
    }
    stages {
        stage('Build') {
            when {
                expression { params.A }
            }
            steps {
                sh 'make'
                sh script: 'make b',
                    returnStdout: true
                script {
                    if (env.A == 'b'
                        && c) {
                        d()
                    } else {
                        e()
                    }
                }
            }
        }
    }
}
"#,
    );
}

#[test]
fn classes_and_statements() {
    fixed(
        r#"package a.b

/**
 * A table.
 */
@CompileStatic
@ToString(includes = 'b')
class Table extends Base
    implements Closeable, Named {
    enum Phase {
        NEAP,
        SPRING
    }

    @Input
    final Property<String> b
    static int count = 0

    Table(String c,
        int d) {
        super(c)
    }

    @Override
    void close()
        throws IOException {
        count++
        d()
    }

    def pick(e) {
        if (e)
            if (f)
                g()
            else
                h()
        else if (i)
            j()
        else
            k()
        for (l in m) {
            n()
        }
        switch (e) {
            case 1:
            case 2:
                o()
                break
            case String: return p(
                1
            )
            default:
                q()
        }
        do {
            r++
        } while (r < 3)
        try {
            s()
        }
        catch (IOException | Error t) {
            u()
        } finally {
            v()
        }
        outer:
        while (true) {
            break outer
        }
        def w = x ?
            1 :
            2
        def y = z
            ? 1
            : 2
        return w +
            y
    }
}
"#,
    );
}

#[test]
fn a_closures_first_statement_after_its_names() {
    fixed(
        r#"a.all { b ->
    if (b) {
        return
    }
    c.each { D d, e ->
        if (d)
            e()
        else
            f()
    }
}
"#,
    );
}

#[test]
fn an_enums_names_and_members() {
    fixed(
        r#"enum Phase {
    NEAP('a') {
        int b() {
            1
        }
    },
    SPRING(
        'c'
    ),
    LAST;

    final String d

    Phase(String d) {
        this.d = d
    }
}
"#,
    );
}

#[test]
fn a_new_line_goes_where_what_comes_next_would() {
    for (marked, column) in [
        ("plugins {|", 4),
        ("plugins {|}", 0),
        ("a(|", 4),
        ("a(|)", 0),
        ("a(b,|)", 4),
        ("a([|", 4),
        ("a([\n    b: 1\n])|", 0),
        ("a 'b'|", 0),
        ("a 'b',|", 4),
        ("import a.*|", 0),
        ("@A|", 0),
        ("def a =|", 4),
        ("def a = b +|", 4),
        ("a++|", 0),
        ("a { b ->|", 4),
        ("a { b, c ->|", 4),
        ("if (a)|", 4),
        ("if (a) {|", 4),
        ("if (a) b()\nelse|", 4),
        ("do {\n    a()\n} while (b)|", 0),
        ("do {\n    a()\n} while (b)\nc()|", 0),
        ("enum A {\n    B,|", 4),
        ("enum A {\n    B|", 4),
        ("switch (a) {|", 4),
        ("switch (a) {\n    case 1:|", 8),
        ("switch (a) {\n    case 1:\n        b()|", 8),
        ("a:|", 0),
        ("def a = '{'|", 0),
        ("def a = \"${b(\"{\")} (\"|", 0),
        ("def a = ~/\\{/|", 0),
        ("a() // {|", 0),
        ("a(/* { ( */|", 4),
    ] {
        assert_eq!(new_line(marked), Some(column), "{marked:?}");
    }
}

#[test]
fn lines_in_a_string_stay_and_a_new_one_follows_them() {
    let text = "def a = \"\"\"\n  b {\n        ${c {\n   d }} (\n   \"\"\".trim()\ndef e = 1";
    assert_eq!(
        reindented(groovy, text),
        [Some(0), None, None, None, None, Some(0)]
    );
    assert_eq!(new_line("def a = '''\n      b {|"), Some(6));
}

/// A comment's `*` lines follow its start; any other keeps its place.
#[test]
fn a_comments_lines() {
    let text = "/**\n* a\n     b\n*/\nclass A {\n/* x\n* z */\n// z\n}";
    assert_eq!(
        reindented(groovy, text),
        [
            Some(0),
            Some(1),
            None,
            Some(1),
            Some(0),
            Some(4),
            Some(5),
            Some(4),
            Some(0)
        ]
    );
}

#[test]
fn text_with_no_indentation_is_indented_whole() {
    let text = "class A {\n@B\nvoid c(int d,\nint e) {\nif (d)\nreturn e\n.f()\nswitch (e) {\ncase 1:\ng { x ->\nh()\n}\n}\n}\n}";
    assert_eq!(
        reindented(groovy, text),
        [0, 4, 4, 8, 8, 12, 16, 8, 12, 16, 20, 16, 8, 4, 0].map(Some)
    );
}

/// Crafted lines cost their length: brackets past the depth kept, strings, their code and comments that never close, and chains of headers with no body.
#[test]
fn crafted_lines_cost_their_length() {
    for piece in [
        "(",
        "{",
        "}",
        "@a(",
        "@a ",
        "[a: 1,",
        "\"${",
        "\"\"\"${",
        "/*",
        "/",
        "$/",
        "if (a) ",
        "else ",
        "do ",
        "if (a) b else ",
        "switch (a) {",
        "case a: ",
        "a -> ",
        "a?.",
        "a:",
    ] {
        let text = |part| {
            let line = piece.repeat(60_000 / piece.len() / part);
            Rope::from(format!("val x = 1\n{line}\n").as_str())
        };
        let answers = costs_its_length(Duration::from_millis(250), piece, text, |rope| {
            let asked = [Line::New(rope.len())];
            groovy(rope, Settings::default(), &asked, &mut Budget::new())
        });
        assert_eq!(answers.len(), 1);
    }
}

#[test]
fn past_the_budget_a_line_goes_by_the_one_before() {
    for (marked, column) in [("  f {|", 6), ("  f(|)", 2), ("      a|}", 2), ("  a|", 2)] {
        let at = marked.find('|').expect("a mark");
        let rope = Rope::from(marked.replacen('|', "", 1).as_str());
        let mut budget = Budget::with_limit(0);
        let answer = groovy(&rope, Settings::default(), &[Line::New(at)], &mut budget)[0];
        assert_eq!(answer, Answer::Column(column), "{marked:?}");
    }
    let nested = "(".repeat(300);
    let rope = Rope::from(nested.as_str());
    let line = [Line::New(nested.len())];
    assert_eq!(
        groovy(&rope, Settings::default(), &line, &mut Budget::new()),
        [Answer::Column(4)]
    );
}

/// What reindenting every line of `text` makes of it; a second time changes nothing.
#[track_caller]
fn put(text: &str) -> String {
    let once = |text: &str| {
        let answers = reindented(groovy, text);
        let lines = text.split('\n').zip(answers).map(|(line, answer)| {
            let body = line.trim_start();
            match answer {
                Some(column) if !body.is_empty() => format!("{:column$}{body}", ""),
                _ => line.to_owned(),
            }
        });
        lines.collect::<Vec<_>>().join("\n")
    };
    let first = once(text);
    assert_eq!(once(&first), first, "a second time");
    first
}

#[test]
fn a_labels_lines_stay_at_its_column_or_one_level_in() {
    fixed(
        r#"class A {
    def "flat"() {
        given: "a b"
        def c = d {
            e()
        }
        when:
        if (c)
            f()
        else
            g()
        then:
        c == 1 &&
            d == 2
    }

    def "one level in"() {
        given: "a b"
            def c = d {
                e()
            }
            h(
                1,
                2
            )
        when:
            if (c)
                f()
            else
                g()

            // More.
            c.each { i ->
                j(i)
            }
                .k()
        then:
            c == 1 &&
                d == 2
        and: "more"
        where:
            c | d
            1 | 2
    }

    def "each in its own place"() {
        when:
            a()
        b()
            c()
        expect: true
            d()
    }
}
"#,
    );
}

#[test]
fn a_line_at_neither_place_after_a_label() {
    assert_eq!(
        put("f {\n    a:\n  b()\n       c()\n    d:\n        e()\n  g()\n}\n"),
        "f {\n    a:\n    b()\n    c()\n    d:\n        e()\n        g()\n}\n"
    );
    // The next label and the closer go back.
    assert_eq!(
        put("f {\n    a:\n        b()\n        c:\n        d()\n        }\n"),
        "f {\n    a:\n        b()\n    c:\n    d()\n}\n"
    );
}

#[test]
fn a_labels_lines_move_with_it() {
    let moved = "f {\n        a:\n            b()\n            g {\n            c()\n            }\n        d:\n        e()\n}\n";
    assert_eq!(
        put(moved),
        "f {\n    a:\n        b()\n        g {\n            c()\n        }\n    d:\n    e()\n}\n"
    );
    assert_eq!(
        put("f {\na:\nb()\nd:\ne()\n}\n"),
        "f {\n    a:\n    b()\n    d:\n    e()\n}\n"
    );
}

#[test]
fn a_loops_label_and_a_label_in_a_case() {
    fixed("def f() {\n    a:\n    for (b in c) {\n        d()\n    }\n    e()\n}\n");
    fixed("a:\nwhile (b) {\n    c()\n}\nd()\n");
    fixed(
        "switch (a) {\n    case 1:\n        b:\n        while (c)\n            d()\n        e()\n    case 2:\n        f()\n}\n",
    );
}

#[test]
fn a_new_line_after_a_label_goes_under_the_statement_before() {
    assert_eq!(new_line("f {\n    when:|\n}"), Some(4));
    assert_eq!(new_line("f {\n    when: 'a'|\n}"), Some(4));
    assert_eq!(new_line("f {\n    when:\n    a()|\n}"), Some(4));
    assert_eq!(new_line("f {\n    when:\n        a()|\n}"), Some(8));
    assert_eq!(
        new_line("f {\n    when:\n        if (a)\n            b()|\n}"),
        Some(8)
    );
    assert_eq!(
        new_line("f {\n    when:\n        a()\n    b()|\n}"),
        Some(4)
    );
    assert_eq!(new_line("f {\n    when:\n        a()|then:\n}"), Some(4));
    assert_eq!(
        new_line("f {\n    when:\n        a()\n    then:|\n}"),
        Some(4)
    );
}
