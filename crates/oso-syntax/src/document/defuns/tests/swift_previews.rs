//! Tests of the previews Swift's definitions query finds (ADR 0360).
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::DefunKind::{Function, Method, Preview, Type};

use super::{highlighted, highlighted_with, named, of};
use crate::language::Language;
use crate::queries::Queries;

/// A preview has its first string without a label as its name, as it is written, or none. A
/// `PreviewProvider` is named by its type, and other macros and types are what they were.
#[test]
fn swift_previews() {
    let text = "#Preview(\"Card, short\") { Card() }\n#Preview { Card() }\n\
                #if DEBUG\n#Preview(\"名前\", traits: .landscapeLeft, .portrait) { Card() }\n#endif\n\
                @available(iOS 17, *)\n#Preview(\"Args\", arguments: [1, 2]) { n in Card(n) }\n\
                #Preview(traits: .portrait) {\n  @Previewable @State var on = true\n  Card(on)\n}\n\
                #Preview(\"a \\\"b\\\" \\(c) d\") { Card() }\n#Preview(\"\") { Card() }\n\
                struct O: PreviewProvider { static var previews: some View { Card() } }\n\
                struct Q: Equatable, SwiftUI.PreviewProvider {}\n\
                struct V: View { var body: some View { Card() } }\n\
                #Other(\"x\") { Card() }\n\
                // #Preview(\"comment\") {}\nlet s = \"#Preview(\\\"string\\\") {}\"\n";
    assert_eq!(
        named(&highlighted(Language::Swift, text)),
        of(&[
            (Preview, "Card, short"),
            (Preview, ""),
            (Preview, "名前"),
            (Preview, "Args"),
            (Preview, ""),
            (Preview, "a \\\"b\\\" \\(c) d"),
            (Preview, ""),
            (Preview, "O"),
            (Method, "previews"),
            (Preview, "Q"),
            (Type, "V"),
            (Method, "body"),
        ])
    );
}

/// The last of a file with no line break at its end holds its closure too, which the grammar then
/// hangs on a call around the macro.
#[test]
fn a_swift_preview_that_ends_the_file_is_whole() {
    let before = "struct A {}\n\n";
    let mut queries = Queries::new();
    for preview in [
        "#Preview(\"Card\") { Card() }",
        "#Preview(\"Card\", traits: .portrait) {\n    Card()\n}",
        "#Preview(\"Card\") {}",
        "#Preview(\"Card\")",
    ] {
        for after in ["", " ", " // end", "\n", "\n\nstruct B {}\n"] {
            let document = highlighted_with(
                &mut queries,
                Language::Swift,
                &format!("{before}{preview}{after}"),
            );
            let found: Vec<_> = (document.defuns().iter())
                .filter(|defun| defun.kind == Preview)
                .map(|defun| defun.range.clone())
                .collect();
            let whole = before.len()..before.len() + preview.len();
            assert_eq!(found, [whole], "{preview:?} {after:?}");
        }
    }
    // Another call's closure is no part of the macro before it.
    let names = named(&highlighted(
        Language::Swift,
        "#Preview(\"a\")\nfoo { C() }",
    ));
    assert_eq!(names, of(&[(Preview, "a")]));
}

/// While a preview is typed, the definitions around it stay at each length of it, with its open
/// brackets and quote closed, as oso types them in pairs (ADR 0218). Left open, a bracket hides
/// what comes after it from the grammar, in any Swift code, and so does a lone `#`.
#[test]
fn an_unfinished_swift_preview_leaves_the_other_definitions() {
    let (before, after) = (
        "struct A {\n  func f() {}\n}\n\n",
        "\n\nstruct B {}\n\nfunc g() {}\n",
    );
    let above = of(&[(Type, "A"), (Method, "f")]);
    let below = of(&[(Type, "B"), (Function, "g")]);
    let typed = "#Preview(\"Card\", traits: .portrait) { Card() }";
    let mut queries = Queries::new();
    for end in 0..=typed.len() {
        let typed = &typed[..end];
        let names = named(&highlighted_with(
            &mut queries,
            Language::Swift,
            &format!("{before}{typed}{after}"),
        ));
        assert_eq!(names[..2], above, "{typed:?}");
        if typed == "#" {
            continue;
        }
        let quote = if typed.matches('"').count() == 1 {
            "\""
        } else {
            ""
        };
        let mut closers = String::new();
        for (open, close) in [('{', '}'), ('(', ')')] {
            let left = typed.matches(open).count() - typed.matches(close).count();
            closers = format!("{}{closers}", close.to_string().repeat(left));
        }
        let text = format!("{before}{typed}{quote}{closers}{after}");
        let names = named(&highlighted_with(&mut queries, Language::Swift, &text));
        assert_eq!(names[..2], above, "{typed:?}");
        assert_eq!(names[names.len() - 2..], below, "{typed:?}");
    }
}
