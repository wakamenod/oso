//! Tests of Objective-C's defuns (ADR 0364): a class lasts to its `@end`, with its methods and the
//! functions between them in it.
//!
//! Must not depend on: `editor` or `command`.

use super::*;

const CLASS: &str = "\
#import \"A.h\"

NS_ASSUME_NONNULL_BEGIN

@class B;
@protocol C;

// One.
API_AVAILABLE(ios(13.0))
@interface A : NSObject <C>
@property int d;
- (void)e;
@end

@implementation A

static int f(int g) {
  return g;
}

// Two.
- (void)h:(int)i
        j:(int)k {
  [self l:^{
    m();
  }];
}

+ (instancetype)n
{
  return nil;
}
@end

int main(void) {
}

NS_ASSUME_NONNULL_END
";

/// The defun `mark-defun` marks at `find`, in [`CLASS`].
fn at(find: &str) -> &'static str {
    let display = display(CLASS);
    let syntax = Syntax::new(&display, None, Table::ObjectiveC);
    let offset = CLASS.find(find).expect("in CLASS");
    &CLASS[defun_bounds(&syntax, offset, &mut WalkBudget::new()).expect("a defun")]
}

#[test]
fn a_method_and_a_function_are_marked_in_a_class() {
    assert_eq!(at("return g"), "static int f(int g) {\n  return g;\n}\n");
    let method = at("m();");
    assert!(method.starts_with("// Two.\n- (void)h:"), "{method}");
    assert!(method.ends_with("  }];\n}\n"), "{method}");
    assert_eq!(at("return nil"), "+ (instancetype)n\n{\n  return nil;\n}\n");
    assert_eq!(at("- (void)e;"), "- (void)e;\n");
    assert_eq!(at("int main"), "int main(void) {\n}\n");
}

#[test]
fn a_class_lasts_to_its_end_with_what_stands_above_it() {
    let interface = at("@interface A");
    assert!(
        interface.starts_with("// One.\nAPI_AVAILABLE(ios(13.0))\n@interface"),
        "{interface}"
    );
    assert!(interface.ends_with("- (void)e;\n@end\n"), "{interface}");
    let implementation = at("@implementation");
    assert!(
        implementation.ends_with("  return nil;\n}\n@end\n"),
        "{implementation}"
    );
}

#[test]
fn the_moves_stop_at_classes_methods_and_functions() {
    let display = display(CLASS);
    let syntax = Syntax::new(&display, None, Table::ObjectiveC);
    let heads: Vec<&str> = defun_heads(&syntax, 100, &mut WalkBudget::new())
        .into_iter()
        .map(|at| CLASS[at..].lines().next().unwrap())
        .collect();
    assert_eq!(
        heads,
        [
            "@interface A : NSObject <C>",
            "- (void)e;",
            "@implementation A",
            "static int f(int g) {",
            "- (void)h:(int)i",
            "+ (instancetype)n",
            "int main(void) {",
        ]
    );
}

#[test]
fn a_class_with_no_end_yet_stops_before_the_next() {
    assert_eq!(
        bounds(
            Table::ObjectiveC,
            "@interface| A\n- (void)a;\n\n// B.\n@interface B\n@end\n"
        ),
        "[@interface A\n- (void)a;\n\n]// B.\n@interface B\n@end\n"
    );
}
