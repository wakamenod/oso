//! Tests of Objective-C's reader (ADR 0364): what each piece is, what goes on over lines, and the
//! definitions with their ranges.
//!
//! Must not depend on: anything but the reader.

use proptest::prelude::*;

use super::Token::*;
use super::{Definition, Kind, State, Token};

/// The pieces of `text` that are no sign.
fn pieces(text: &str) -> Vec<(&str, Token)> {
    let mut state = State::default();
    let mut out = Vec::new();
    for line in text.split_inclusive('\n') {
        state.read(line, |range, token| out.push((&line[range], token)));
    }
    out.retain(|(_, token)| {
        !matches!(
            token,
            Open(_) | Close(_) | Semicolon | Comma | Equals | Operator
        )
    });
    out
}

/// What `name` is in `text`, where it is a piece first.
fn of(name: &str, text: &str) -> Token {
    let found = pieces(text).into_iter().find(|one| one.0 == name);
    found
        .unwrap_or_else(|| panic!("{name} in {text:?}: {:?}", pieces(text)))
        .1
}

#[test]
fn a_class_and_its_methods() {
    assert_eq!(
        pieces(
            "@interface A : B <C>\n@property (nonatomic, copy) NSString *d;\n- (void)e:(id)f\n        g:(int)h;\n+ (instancetype)i;\n@end\n"
        ),
        [
            ("@interface", Keyword),
            ("A", Type),
            ("B", Type),
            ("C", Type),
            ("@property", Keyword),
            ("nonatomic", Keyword),
            ("copy", Keyword),
            ("NSString", Type),
            ("d", Name),
            ("void", Type),
            ("e", Call),
            ("id", Type),
            ("f", Name),
            ("g", Call),
            ("int", Type),
            ("h", Name),
            ("instancetype", Type),
            ("i", Call),
            ("@end", Keyword),
        ]
    );
}

#[test]
fn what_a_message_says_is_a_call() {
    assert_eq!(
        pieces("[[Aa new] bb:cc\n   dd:@\"ee\" ff:self.gg[hh]];\n"),
        [
            ("Aa", Type),
            ("new", Call),
            ("bb", Call),
            ("cc", Name),
            ("dd", Call),
            ("@\"ee\"", String),
            ("ff", Call),
            ("self", Keyword),
            ("gg", Property),
            ("hh", Name),
        ]
    );
    // An index, a list, a label, a choice and C++'s `::` say nothing.
    assert_eq!(of("b", "a[b]"), Name);
    assert_eq!(of("b", "@[a, b]"), Name);
    assert_eq!(of("done", "done:\n"), Name);
    assert_eq!(of("b", "a ? b : c;"), Name);
    assert_eq!(of("b", "[a c:(d ? b:e)]"), Name);
    assert_eq!(of("std", "[a b:std::move(c)]"), Name);
    assert_eq!(of("b", "@selector(b:c:)"), Call);
    assert_eq!(of("c", "@selector(b:c:)"), Call);
}

#[test]
fn words_numbers_and_names() {
    for (name, text, expected) in [
        ("YES", "a = YES;", Constant),
        ("@NO", "a = @NO;", Constant),
        ("MAX_A", "a = MAX_A;", Constant),
        ("MAX_A", "MAX_A(1)", Call),
        ("NSLog", "NSLog(@\"a\")", Call),
        ("size_t", "size_t a;", Type),
        ("b", "a.b = 1;", Property),
        ("b", "a->b = 1;", Property),
        ("b", "a.b(1);", Call),
        ("in", "for (id a in b) {", Keyword),
        ("in", "in = 1;", Name),
        ("copy", "copy = 1;", Name),
        ("nullable", "- (nullable id)a;", Keyword),
        ("class", "class A {", Keyword),
        ("class", "[a class];", Call),
        ("new", "a = new B();", Keyword),
        ("new", "new = 1;", Name),
        ("public", "public:\n", Keyword),
        ("0x1F", "0x1F + 1", Number),
        ("1'000'000", "1'000'000;", Number),
        ("1.5e-3f", "1.5e-3f", Number),
        ("0xe", "0xe-3", Number),
        (".5", "a = .5;", Number),
        ("été", "été = 1;", Name),
    ] {
        assert_eq!(of(name, text), expected, "{name} in {text:?}");
    }
}

#[test]
fn directives() {
    assert_eq!(
        pieces(
            "#import <A/A.h>\n#  define B(c) c\n#if defined(DEBUG) && __has_include(<e.h>)\n#pragma mark - It's\nf\n"
        ),
        [
            ("#import", Directive),
            ("<A/A.h>", String),
            ("#  define", Directive),
            ("B", Directive),
            ("c", Name),
            ("c", Name),
            ("#if", Directive),
            ("defined", Directive),
            ("DEBUG", Constant),
            ("__has_include", Directive),
            ("e", Name),
            ("h", Property),
            ("#pragma", Directive),
            ("mark", Directive),
            ("- It's", Comment),
            ("f", Name),
        ]
    );
    // One that goes on opens no bracket for what is after it.
    let mut state = State::default();
    for line in ["#define A(b) do { \\\n", "  b( \\\n", "  {\n"] {
        state.read(line, |_, token| {
            assert!(!matches!(token, Open(_)), "{line}")
        });
    }
    assert_eq!(state, State::default());
}

#[test]
fn strings_and_comments_over_lines() {
    let first = |text| pieces(text)[0];
    assert_eq!(first("u8\"a\\\"b\" c"), ("u8\"a\\\"b\"", String));
    assert_eq!(first("'\\'' a"), ("'\\''", String));
    let after = |text| pieces(text).last().copied().unwrap();
    // A string being typed ends with its line, one with a `\` at its end does not.
    assert_eq!(after("@\"a\nb"), ("b", Name));
    assert_eq!(after("@\"a \\\nb"), ("b", String));
    assert_eq!(after("/* a\nb */ c"), ("c", Name));
    assert_eq!(after("R\"(a\n\"b\")\" c"), ("c", Name));
    assert_eq!(after("R\"xy(a)\"\n)x\" b)xy\" c"), ("c", Name));
    // A word that is too long opens no raw string.
    assert_eq!(after("R\"aaaaaaaaaaaaaaaaaaaa(\nb"), ("b", Name));
}

#[test]
fn each_branch_starts_with_the_brackets_of_the_first() {
    let mut state = State::default();
    for line in [
        "#if A\n",
        "if (a) {\n",
        "#else\n",
        "if (b) {\n",
        "#endif\n",
        "}\n",
    ] {
        state.read(line, |_, _| {});
    }
    assert_eq!(state, State::default());
    // A class starts with none open.
    state.read("a(((\n", |_, _| {});
    state.read("@implementation B\n", |_, _| {});
    assert_eq!(state, State::default());
}

/// What an outline lists of `text`: each kind, name, and its first and last line, from 1.
fn listed(text: &str) -> Vec<(Kind, &str, usize, usize)> {
    let (mut state, mut open, mut found) = (State::default(), Vec::new(), Vec::new());
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        state.read_definitions((start, line), &mut open, |one| found.push(one));
        start += line.len();
    }
    found.extend(open.into_iter().filter_map(Definition::listed));
    found.sort_by_key(|one| (one.range.start, std::cmp::Reverse(one.range.end)));
    let row = |at: usize| text[..at].matches('\n').count() + 1;
    (found.into_iter())
        .map(|one| {
            let (first, last) = (row(one.range.start), row(one.range.end));
            (one.kind, &text[one.name], first, last)
        })
        .collect()
}

#[test]
fn a_methods_name_is_told_by_what_is_right_before_it() {
    use Kind::*;
    // A `:` in its type makes no part of it, and no later name is one.
    let text = "@protocol A\n- (std::string)b;\n- (void)c API(d);\n- (int)e:(f)g h:(i)j;\n@end\n";
    assert_eq!(
        listed(text),
        [
            (Protocol, "A", 1, 5),
            (Method, "b", 2, 2),
            (Method, "c", 3, 3),
            (Method, "e:(f)g h:", 4, 4),
        ]
    );
}

#[test]
fn an_end_may_stand_anywhere_on_its_line() {
    use Kind::*;
    assert_eq!(
        listed("@protocol A <B> @end\n@protocol C\n- (void)d;\n @end\nint e(void) {}\n"),
        [
            (Protocol, "A", 1, 1),
            (Protocol, "C", 2, 4),
            (Method, "d", 3, 3),
            (Function, "e", 5, 5),
        ]
    );
}

#[test]
fn classes_and_their_methods_are_listed() {
    use Kind::*;
    assert_eq!(
        listed(
            "\
@class Z;
@protocol Y, X;
@protocol A <NSObject>
@optional
- (void)a;
@end
@interface B : NSObject {
  int b;
}
- (void)c:(int)d e:(int)f;
@end
@implementation B (Extras)
static int g(int h) {
  return h;
}
- (void)c:(int)d
        e:(int)f
{
  [self i:^{ j(); }];
}
+ (id)k { return nil; }
@end
int main(void) {
}
"
        ),
        [
            (Protocol, "A", 3, 6),
            (Method, "a", 5, 5),
            (Class, "B", 7, 11),
            (Method, "c:(int)d e:", 10, 10),
            (Implementation, "B (Extras)", 12, 22),
            (Function, "g", 13, 15),
            (Method, "c:(int)d\n        e:", 16, 20),
            (Method, "k", 21, 21),
            (Function, "main", 23, 24),
        ]
    );
}

#[test]
fn types_functions_and_cpp() {
    use Kind::*;
    assert_eq!(
        listed(
            "\
void a(int b);
typedef struct { int c; } D;
typedef NS_ENUM(NSInteger, E) {
  E1,
};
struct F { struct G *g; };
struct F h(void)
{
}
int i = j(1);
enum { K };
extern \"C\" {
int l(void) {
}
}
namespace m {
void N::o() {
}
}
class P : public Q {
};
struct F *r;
typedef struct { NS_ENUM(int, S) { s } t; } T;
"
        ),
        [
            (Type, "D", 2, 2),
            (Type, "E", 3, 5),
            (Type, "F", 6, 6),
            (Function, "h", 7, 9),
            (Function, "l", 13, 14),
            (Namespace, "m", 16, 19),
            (Function, "N::o", 17, 18),
            (Type, "P", 20, 21),
            (Type, "T", 23, 23),
        ]
    );
}

#[test]
fn a_branch_or_a_missing_end_spoils_nothing_after_it() {
    use Kind::*;
    assert_eq!(
        listed("#if A\nvoid b(int c) {\n#else\nvoid b(void) {\n#endif\n}\nvoid d(void) {\n}\n"),
        [
            (Function, "b", 2, 3),
            (Function, "b", 4, 6),
            (Function, "d", 7, 8)
        ]
    );
    assert_eq!(
        listed(
            "@interface A\n- (void)b;\n@interface C\n@end\n- (void)d {\n@implementation E\n- (void)f {\n}\n@end\n"
        ),
        [
            (Class, "A", 1, 3),
            (Method, "b", 2, 2),
            (Class, "C", 3, 4),
            (Method, "d", 5, 6),
            (Implementation, "E", 6, 9),
            (Method, "f", 7, 8),
        ]
    );
}

fn any_text() -> impl Strategy<Value = std::string::String> {
    let piece = prop::sample::select(vec![
        "a",
        "A",
        "-",
        "- (",
        "+ ",
        "(",
        ")",
        "[",
        "]",
        "{",
        "}",
        "\"",
        "@\"",
        "'",
        "\\",
        "\n",
        "\n",
        " ",
        ":",
        "::",
        ";",
        ",",
        "=",
        "<",
        ">",
        "#if ",
        "#else",
        "#endif",
        "#define ",
        "#import ",
        "#pragma mark ",
        "@interface ",
        "@implementation ",
        "@protocol ",
        "@end",
        "@selector",
        "@property ",
        "struct ",
        "typedef ",
        "NS_ENUM",
        "namespace ",
        "extern ",
        "\"C\"",
        "R\"x(",
        ")x\"",
        "/*",
        "*/",
        "//",
        "é",
        "1",
        "'0",
        ".",
        "->",
        "^",
        "\r\n",
    ]);
    prop::collection::vec(piece, 0..40).prop_map(|pieces| pieces.concat())
}

proptest! {
    #[test]
    fn prop_pieces_and_definitions_stay_in_the_text(text in any_text()) {
        let (mut state, mut other, mut open, mut start) = (State::default(), State::default(), Vec::new(), 0);
        for line in text.split_inclusive('\n') {
            let mut last = 0;
            state.read(line, |range, _| {
                assert!(range.start >= last && range.start < range.end && range.end <= line.len());
                assert!(line.is_char_boundary(range.start) && line.is_char_boundary(range.end));
                assert!(line[last..range.start].trim().is_empty(), "{:?} is no piece", &line[last..range.start]);
                last = range.end;
            });
            assert!(line[last..].trim().is_empty(), "{:?} is no piece", &line[last..]);
            other.read_definitions((start, line), &mut open, |one| {
                assert!(one.range.end <= text.len() && one.range.start <= one.name.start);
                assert!(one.name.end <= one.range.end && !one.name.is_empty());
                assert!(text.get(one.range).is_some() && text.get(one.name).is_some());
            });
            assert!(open.len() <= 8);
            start += line.len();
            assert_eq!(state, other);
        }
    }
}
