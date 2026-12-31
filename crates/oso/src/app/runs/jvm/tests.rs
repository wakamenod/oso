//! Tests of what Java's and Kotlin's tools call a file's tests (ADR 0361, step 7d).
//!
//! Must not depend on: the disk or a tool.

use oso_core::editor::NamedTest;

use super::{class_of, classes_of, package_of};

fn test(modules: &[&str], name: &str) -> NamedTest {
    NamedTest {
        name: name.to_owned(),
        modules: modules.iter().map(|of| (*of).to_owned()).collect(),
        range: 0..1,
        call: false,
        arguments: None,
    }
}

#[test]
fn a_file_s_package_is_the_one_it_declares() {
    for (text, package) in [
        ("package p;\nclass A {}", "p"),
        ("package com.shop.cart\n\nclass A", "com.shop.cart"),
        (
            "\u{feff}// a\n/* package no; */ package p.q ; class A {}",
            "p.q",
        ),
        ("package p // why\nclass A", "p"),
        ("@file:JvmName(\"A\")\n\npackage p\n", "p"),
        (
            "@file:Suppress(\n    \"a\",\n    \"b\",\n)\npackage p\n",
            "p",
        ),
        ("import a.b;\nclass A {}", ""),
        ("packages.x()", ""),
        ("", ""),
    ] {
        assert_eq!(package_of(text).as_deref(), Some(package), "{text}");
    }
}

#[test]
fn a_package_that_is_not_understood_is_not_none() {
    for text in [
        "package `in`.x\n",
        "package a..b;",
        "package ;",
        "/* no end\npackage p;",
        "@file:Suppress(\"(\")\npackage p\nclass A",
        "class A\npackage p\n",
    ] {
        assert_eq!(package_of(text), None, "{text}");
    }
}

#[test]
fn a_class_is_named_with_its_package_and_those_around_it() {
    let inner = test(&["OneTest", "Inner"], "deep");
    assert_eq!(class_of("p.q", &inner).unwrap(), "p.q.OneTest$Inner");
    assert_eq!(class_of("", &inner).unwrap(), "OneTest$Inner");
    for of in [test(&["a b"], "x"), test(&[], "x"), test(&["A", ""], "x")] {
        assert_eq!(class_of("p", &of), None);
    }
    let tests = [
        test(&["OneTest"], "adds"),
        test(&["OneTest", "Inner"], "deep"),
        test(&["Other"], "adds"),
    ];
    assert_eq!(classes_of("p", &tests).unwrap(), ["p.OneTest", "p.Other"]);
    assert_eq!(classes_of("p", &[test(&["a b"], "x")]), None);
}
