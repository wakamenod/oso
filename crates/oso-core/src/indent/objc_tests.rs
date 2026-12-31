//! Tests of Objective-C's rules (ADR 0364): text as they write it is a fixed point of them, asked as
//! a whole and line by line, new lines, unfinished code, edits, long lines, and that C's and C++'s
//! rules, which they are built on, are as they were.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use proptest::prelude::*;

use super::tests::{Rules, misindented, new_lines, reindented};
use super::{Answer, Budget, Line, Settings, c, cpp, objc};
use crate::display_map::TabWidth;
use crate::rope::Rope;
use crate::sum_tree::Bias;
use crate::test_time::costs_its_length;

/// `text` with each line where the rules put it.
fn put(rules: Rules, text: &str) -> String {
    let answers = reindented(rules, text);
    let lines = text.split('\n').zip(answers).map(|(line, answer)| {
        let body = line.trim_start_matches([' ', '\t']);
        match answer {
            Some(column) if !body.is_empty() => format!("{:column$}{body}", ""),
            _ => line.to_owned(),
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[track_caller]
fn fixed(text: &str) {
    assert_eq!(misindented(objc, text), [], "{text}");
    // Each line alone too, its anchor looked for from there.
    let rope = Rope::from(text);
    for (row, line) in text.split('\n').enumerate() {
        let asked = [Line::Row(row)];
        let answer = objc(&rope, Settings::default(), &asked, &mut Budget::new())[0];
        let written = super::pass::measure(line, TabWidth::default());
        if let Answer::Column(column) = answer
            && !written.blank
        {
            assert_eq!(column, written.column, "line {row} alone: {line}");
        }
    }
    // With its indentation taken away, but a comment's, which may stay at column 0.
    let flat = text.split('\n').map(|line| {
        let body = line.trim_start();
        if body.starts_with(['/', '*']) {
            line
        } else {
            body
        }
    });
    assert_eq!(put(objc, &flat.collect::<Vec<_>>().join("\n")), text);
}

/// The column of a new line where `|` is in `marked`, or none to keep.
#[track_caller]
fn new_line(marked: &str) -> Option<usize> {
    let at = marked.find('|').expect("a mark");
    let text = marked.replacen('|', "", 1);
    match new_lines(objc, &text, &[at])[0] {
        Answer::Column(column) => Some(column),
        Answer::Keep => None,
    }
}

/// A class with what its rules are about.
const TEXT: &str = r#"#import "Tide.h"

NS_ASSUME_NONNULL_BEGIN

typedef NS_ENUM(NSInteger, TideKind) {
    TideLow,
    TideHigh = 2,
};

@protocol TideWatcher <NSObject>
@optional
- (void)tideTurned:(Tide *)tide;
@end

@interface Tide () <TideWatcher,
    NSCopying> {
    int _level;
@private
    NSMutableArray *_marks;
}
@property (nonatomic, copy) NSString *port;
@end

@implementation Tide

@synthesize port = _port;

#pragma mark - Reading

- (instancetype)initWithPort:(NSString *)port
                       level:(int)level
{
    if (self = [super init]) {
        _marks = [NSMutableArray arrayWithObjects:@"a",
                                                  @"b", nil];
        _table = @{
            @"port": port,
            @"marks": @[
                @1,
                @2
            ]
        };
    }
    return self;
}

- (void)readFrom:(NSURL *)url
      completion:(void (^)(int level))completion {
    [self.reader readFrom:url
                    named:@"tides"
               completion:^(NSData *data, NSError *error) {
                   if (!data)
                       return;
                   completion([self levelIn:data
                                         at:0]);
               }];
    dispatch_async(queue, ^{
        [self tideTurned:nil];
    });
    void (^done)(void) = ^{
        completion(0);
    };
    Tide *next = [[Tide alloc]
        initWithPort:@"b"
        level:_level > 2 ? 1 : 0];
    @synchronized (self) {
        @try {
            done();
        } @catch (NSException *e) {
            NSLog(@"%@", e);
        }
        @finally {
            [next release];
        }
    }
    @autoreleasepool {
        for (NSString *mark in _marks)
            [self tideTurned:nil];
    }
    switch (_kind) {
        case TideLow:
        case TideHigh: {
            _level = 1;
            break;
        }
        default:
            _level = 0;
    }
}

+ (int)count { return 0; }

@end

static int low(int a,
               int b)
{
    return a < b ? a : b;
}
"#;

#[test]
fn a_class() {
    fixed(TEXT);
}

#[test]
fn a_part_too_long_for_the_colons() {
    fixed(
        r#"- (void)a:(int)a
withTheWaterLevel:(int)b
        c:(int)c
{
    [self a:1
    withTheWaterLevel:2
          c:3];
}
"#,
    );
}

#[test]
fn cpp_in_objective_c() {
    fixed(
        r#"namespace tides {
    class Port {
    public:
        int level;
    };
}

- (void)a
{
    auto low = [self, b](int c) {
        return c;
    };
    std::vector<int> d = {
        1,
        2
    };
    e([&]() {
        [self f];
    });
}
"#,
    );
}

#[test]
fn a_new_line_in_each_choices_example() {
    // By the colons: the next part's name is not known yet, so it starts under the first one's.
    assert_eq!(new_line("- (void)a {\n    [self set:a|\n}\n"), Some(10));
    assert_eq!(new_line("- (void)set:(id)a|\n"), Some(8));
    // Its name typed, it lines up.
    assert_eq!(
        new_line("- (void)a {\n    [self set:a|forKey:b];\n}\n"),
        Some(7)
    );
    // A value that goes on.
    assert_eq!(new_line("- (void)a {\n    [self set:a,|\n}\n"), Some(14));
    // A `case`, its lines, and what comes after them.
    assert_eq!(
        new_line("void a() {\n    switch (b) {|\n    }\n}\n"),
        Some(8)
    );
    let case = "void a() {\n    switch (b) {\n        case C:|\n    }\n}\n";
    assert_eq!(new_line(case), Some(12));
    let after = "void a() {\n    switch (b) {\n        case C:\n            d();|\n    }\n}\n";
    assert_eq!(new_line(after), Some(12));
    // A block's lines, from its own line.
    let block = "- (void)a {\n    [b load:c\n       done:^(id d) {|\n       }];\n}\n";
    assert_eq!(new_line(block), Some(11));
    // After a first part on a line of its own, its column.
    let own = "- (void)a {\n    [[B alloc]\n        initWithName:c|\n}\n";
    assert_eq!(new_line(own), Some(8));
    assert_eq!(new_line("- (void)a {\n    [[B alloc]|\n}\n"), Some(8));
    // A class's lines.
    assert_eq!(new_line("@interface A : B|\n"), Some(0));
    assert_eq!(new_line("@interface A : B|\n@end\n"), Some(0));
    assert_eq!(new_line("@interface A {|\n}\n"), Some(4));
}

#[test]
fn unfinished_code() {
    // A `[` with no `]`, up to its `;`, a `}` or the next method.
    assert_eq!(new_line("- (void)a {\n    [self b|\n}\n"), Some(8));
    assert_eq!(new_line("- (void)a {\n    [self b:c;|\n}\n"), Some(4));
    fixed("- (void)a {\n    [self b\n}\n\n- (void)c {\n    d();\n}\n");
    fixed("- (void)a {\n    [self b\n\n- (void)c {\n    d();\n}\n");
    fixed("- (void)a {\n    [b c:[d e:f;\n    g();\n}\n");
    // Moved away, `@end` goes back; a value that starts as a method does goes on.
    assert_eq!(
        misindented(objc, "- (void)a {\n    b(c\n    @end\n"),
        [(2, 0, 4)]
    );
    let value = "- (void)a {\n    b = c\n        - (d);\n    e(@protocol(F));\n}\n";
    assert_eq!(misindented(objc, value), []);
    // A `^{` with no `}`.
    assert_eq!(new_line("- (void)a {\n    [self b:^{|\n}\n"), Some(8));
    assert_eq!(new_line("- (void)a {\n    c(^{|\n"), Some(8));
    fixed("- (void)a {\n    [self b:^{\n        c();\n\n- (void)d {\n    e();\n}\n\n@end\n");
    // An `@`, a `?` and a `:` alone.
    for text in [
        "- (void)a {\n    @",
        "@",
        "^",
        "-",
        "[a b:c ?",
        "[:",
        "@{:",
        "@interface",
    ] {
        assert!(new_line(&format!("{text}|\n")).is_some(), "{text}");
    }
}

/// C's and C++'s rules on what Objective-C's change: a `case`, a `[ ]` over lines, a `^`, a `?` and a
/// `:` in brackets, and an `NS_ENUM`.
#[test]
fn c_and_cpp_are_as_they_were() {
    let text = r"typedef NS_ENUM(int, Kind) {
    Low,
        High
};
int a(int b)
{
    switch (b) {
    case 1:
        c(b ^ 2,
          d ? 1
          : 2);
        break;
    default:
        e[b
          + 1] = 3;
    }
    f(g,
      h);
    [i j:k
     l:m];
    return b ^ 1;
}
- (void)n
{
}
";
    for rules in [c, cpp] {
        assert_eq!(misindented(rules, text), []);
    }
    assert_ne!(misindented(objc, text), []);
}

/// Crafted lines cost their length, in one line and over as many lines.
#[test]
fn crafted_lines_cost_their_length() {
    for piece in [
        "[",
        "]",
        "[a ",
        "[a b:",
        "[a:[",
        "@[",
        "@{",
        "^{",
        "a:^{",
        "[a b:^{",
        "^(",
        "@",
        "@end ",
        "a:",
        "? ",
        "[a ? ",
        "[a b:c ? ",
        "@try {",
        "@interface A ",
        "case a: ",
        "- (",
        "};",
        "[;",
        "NS_ENUM(a) {",
        // Over lines, those above that start a pass anew: these are read whole.
        " @end ",
        " @interface A ",
        " - (",
        " };",
    ] {
        for end in ["", "\n"] {
            let one = format!("{piece}{end}");
            let text = |part| {
                let lines = one.repeat(60_000 / one.len() / part);
                Rope::from(format!("- (void)a {{\n{lines}\n").as_str())
            };
            let answers = costs_its_length(Duration::from_millis(250), &one, text, |rope| {
                let asked = [Line::New(rope.len())];
                objc(rope, Settings::default(), &asked, &mut Budget::new())
            });
            assert_eq!(answers.len(), 1);
        }
    }
}

#[test]
fn messages_and_blocks_nest_deep() {
    let depth = 60;
    let mut text = String::from("- (void)a {\n");
    for level in 1..=depth {
        text += &format!("{:1$}[self b:^{{\n", "", 4 * level);
    }
    for level in (1..=depth).rev() {
        text += &format!("{:1$}}}];\n", "", 4 * level);
    }
    fixed(&(text + "}\n"));
}

/// What edits put in.
const PIECES: [&str; 32] = [
    "",
    " ",
    "\n",
    "\n    ",
    "a",
    "a:",
    ":",
    "[",
    "]",
    "[a b:",
    "{",
    "}",
    "(",
    ")",
    "@",
    "@\"",
    "\"",
    "@{",
    "@[",
    "^{",
    "^(int a) {",
    ";",
    ",",
    "?",
    "/*",
    "*/",
    "//",
    "case a:",
    "\n@end\n",
    "\n- (void)a:(int)b\n",
    "\n#if A\n",
    "\\\n",
];

proptest! {
    /// After any edits, the lines the rules put somewhere stay there the second time, and each line
    /// has an answer.
    #[test]
    fn a_second_time_changes_nothing(
        edits in prop::collection::vec((0..3_000usize, 0..40usize, prop::sample::select(&PIECES[..])), 0..8),
    ) {
        let mut text = TEXT.to_owned();
        for (at, len, new) in edits {
            let rope = Rope::from(text.as_str());
            let start = rope.clip_offset(at.min(text.len()), Bias::Left);
            let end = rope.clip_offset((start + len).min(text.len()), Bias::Left);
            text.replace_range(start..end, new);
        }
        prop_assert_eq!(reindented(objc, &text).len(), text.split('\n').count());
        let once = put(objc, &text);
        prop_assert_eq!(put(objc, &once), once);
    }
}
