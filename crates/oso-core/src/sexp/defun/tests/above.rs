//! Tests of what a defun takes in above its head: its comment, and its attributes, annotations or
//! decorators.
//!
//! Must not depend on: `editor` or `command`.

use super::*;

#[test]
fn bounds_take_in_the_comment_and_attributes_just_above() {
    assert_eq!(
        bounds(
            Table::Rust,
            "fn a() {}\n\n// One.\n// Two.\n#[inline]\nfn b() {\n|}\nx"
        ),
        "fn a() {}\n\n[// One.\n// Two.\n#[inline]\nfn b() {\n}\n]x"
    );
    assert_eq!(
        bounds(Table::Rust, "// Apart.\n\nfn b() {\n|}\n"),
        "// Apart.\n\n[fn b() {\n}\n]"
    );
    // In the comment, before the head, and between defuns: the one that follows.
    assert_eq!(
        bounds(Table::Rust, "fn a() {}\n\n// O|ne.\nfn b() {}\n"),
        "fn a() {}\n\n[// One.\nfn b() {}\n]"
    );
    assert_eq!(
        bounds(Table::Rust, "fn a() {}\n|\nfn b() {}\n"),
        "fn a() {}\n\n[fn b() {}\n]"
    );
    // Past the last, the last; with none, nothing.
    assert_eq!(bounds(Table::Rust, "fn a() {}\n\n|x"), "[fn a() {}\n]\nx");
    assert_eq!(bounds(Table::Rust, "let a = |1;\n"), "None");
    // Nested: the innermost, and between methods the next.
    let at = |find, after| bounds(Table::Rust, &rust_at(find, after));
    assert!(at("let s", 0).contains("[    pub fn one(&self) {\n"));
    assert!(at("let s", 0).contains("// }\n    }\n]"));
    assert!(at("\n    // Two", 1).contains("[    // Two.\n    fn two() {}\n]"));
    assert!(at("[1, 2]", 0).contains("[    const C: [u8; 2] = [1, 2];\n]"));
}

#[test]
fn bounds_take_in_darts_annotations_just_above() {
    assert_eq!(
        bounds(
            Table::Dart,
            "class A {\n  // One.\n  @a\n  @B(c: 1)\n  void b() {\n|  }\n}\n"
        ),
        "class A {\n[  // One.\n  @a\n  @B(c: 1)\n  void b() {\n  }\n]}\n"
    );
    // One with a declaration on its line is that declaration's.
    assert_eq!(
        bounds(
            Table::Dart,
            "class A {\n  @a int c = 1;\n  void b() {\n|  }\n}\n"
        ),
        "class A {\n  @a int c = 1;\n[  void b() {\n  }\n]}\n"
    );
}

#[test]
fn bounds_take_in_javas_annotations_just_above() {
    assert_eq!(
        bounds(
            Table::Java,
            "class A {\n  // One.\n  @Override\n  @B(c = {1})\n  void b() {\n|  }\n}\n"
        ),
        "class A {\n[  // One.\n  @Override\n  @B(c = {1})\n  void b() {\n  }\n]}\n"
    );
    // One with a declaration on its line is that declaration's.
    for line in [
        "@A int c = 1;",
        "@A void c() {}",
        "@interface C {}",
        "@A enum C { D }",
    ] {
        assert_eq!(
            bounds(
                Table::Java,
                &format!("class A {{\n  {line}\n  void b() {{\n|  }}\n}}\n")
            ),
            format!("class A {{\n  {line}\n[  void b() {{\n  }}\n]}}\n")
        );
    }
}

#[test]
fn bounds_take_in_phps_attributes_just_above() {
    assert_eq!(
        bounds(
            Table::Php,
            "<?php\nclass A\n{\n  /** One. */\n  #[B(1)]\n  public function b(): int\n  {\n|  }\n}\n"
        ),
        "<?php\nclass A\n{\n[  /** One. */\n  #[B(1)]\n  public function b(): int\n  {\n  }\n]}\n"
    );
}

#[test]
fn bounds_take_in_kotlins_annotations_just_above() {
    assert_eq!(
        bounds(
            Table::Kotlin,
            "class A {\n  // One.\n  @B\n  @get:C(d = [1]) // e\n  fun b() {\n|  }\n}\n"
        ),
        "class A {\n[  // One.\n  @B\n  @get:C(d = [1]) // e\n  fun b() {\n  }\n]}\n"
    );
    // One with a declaration on its line is that declaration's, though nothing ends it.
    for line in ["@A val c = 1", "@A var c: Int", "@A(1) lateinit var c: D"] {
        assert_eq!(
            bounds(
                Table::Kotlin,
                &format!("class A {{\n  {line}\n  fun b() {{\n|  }}\n}}\n")
            ),
            format!("class A {{\n  {line}\n[  fun b() {{\n  }}\n]}}\n")
        );
    }
}

#[test]
fn bounds_take_in_groovys_annotations_just_above() {
    assert_eq!(
        bounds(
            Table::Groovy,
            "class A {\n  @Field int c = 1\n  // One.\n  @B(')')\n  def b() {\n|  }\n}\n"
        ),
        "class A {\n  @Field int c = 1\n[  // One.\n  @B(')')\n  def b() {\n  }\n]}\n"
    );
    // In a build file a block at the line's start is one, whatever stands in it.
    assert_eq!(
        bounds(
            Table::Groovy,
            "plugins {\n}\n\ndependencies {\n  a('b') {\n|  }\n}\n"
        ),
        "plugins {\n}\n\n[dependencies {\n  a('b') {\n  }\n}\n]"
    );
}

#[test]
fn bounds_take_in_swifts_attributes_just_above() {
    assert_eq!(
        bounds(
            Table::Swift,
            "class A {\n  // One.\n  @a @B.c // d\n  @D(\"e\", f(1))\n  func b() {\n|  }\n}\n"
        ),
        "class A {\n[  // One.\n  @a @B.c // d\n  @D(\"e\", f(1))\n  func b() {\n  }\n]}\n"
    );
    // One with a declaration on its line is that declaration's.
    for line in ["@State var c = d()", "@A(1) let c", "@", "@A(", "@A() b)"] {
        assert_eq!(
            bounds(
                Table::Swift,
                &format!("class A {{\n  {line}\n  func b() {{\n|  }}\n}}\n")
            ),
            format!("class A {{\n  {line}\n[  func b() {{\n  }}\n]}}\n")
        );
    }
}
