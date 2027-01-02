//! Tests of C# (ADR 0390): its captures, words that are keywords in some places only, its strings, directives and fences.
//! Its definitions are in `defuns`' tests, and the nesting of every grammar is `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::Highlight::{
    Comment, Constant, Function, Keyword, Macro, Property, String, Type,
};
use tree_sitter::Parser;

use super::highlight_tests::{assert_runs, highlighted, runs};
use super::vue_tests::assert_all;
use crate::language::Language;

fn has_error(text: &str) -> bool {
    let mut parser = Parser::new();
    parser
        .set_language(&Language::CSharp.grammar().unwrap())
        .unwrap();
    parser.parse(text, None).unwrap().root_node().has_error()
}

/// The runs of `text`, a sound one, that are `class`.
fn of_class(text: &str, class: oso_core::syntax::Highlight) -> Vec<std::string::String> {
    assert!(!has_error(text), "{text}");
    runs(&highlighted(Language::CSharp, text))
        .into_iter()
        .filter_map(|(run, found)| (found == class).then_some(run))
        .collect()
}

#[test]
fn csharp_types() {
    let text = "/// <summary>Doc</summary>\nusing static A.B;\nusing F = System.Func<int>;\n\
                [assembly: Marked(\"a\", Since = 1)]\nnamespace My.App;\n\n[Serializable]\n\
                public sealed partial class Shape<T> : Base<T>, IDrawn where T : struct, new() { }\n\
                public record Point(int X);\nenum Color : byte { Red, Green = 2 }\n";
    assert!(!has_error(text));
    assert_runs(
        &runs(&highlighted(Language::CSharp, text)),
        &[
            ("/// <summary>Doc</summary>", Comment),
            ("using", Keyword),
            ("static", Keyword),
            ("using", Keyword),
            ("F", Type),
            ("Func", Type),
            ("int", Type),
            ("Marked", Macro),
            ("\"a\"", String),
            ("Since", Property),
            ("1", Constant),
            ("namespace", Keyword),
            ("Serializable", Macro),
            ("public", Keyword),
            ("sealed", Keyword),
            ("partial", Keyword),
            ("class", Keyword),
            ("Shape", Type),
            ("T", Type),
            ("Base", Type),
            ("T", Type),
            ("IDrawn", Type),
            ("where", Keyword),
            ("T", Type),
            ("struct", Keyword),
            ("new", Keyword),
            ("public", Keyword),
            ("record", Keyword),
            ("Point", Type),
            ("int", Type),
            ("X", Property),
            ("enum", Keyword),
            ("Color", Type),
            ("byte", Type),
            ("Red", Constant),
            ("Green", Constant),
            ("2", Constant),
        ],
    );
}

#[test]
fn csharp_members() {
    let text = "class Shape<T> {\n    public const int MaxSize = 0x1F;\n    \
                private readonly double _width = 1.5e3;\n    public event EventHandler? Changed;\n    \
                public string Name { get; private set; } = \"a\\n\";\n    \
                public Shape(double width) : base(1) { this._width = width; }\n    \
                public T this[int at] => _items[at];\n    \
                public static Shape<T> operator +(Shape<T> a, T b) => a;\n    \
                public override async Task<int> RunAsync(CancellationToken token = default) { }\n}\n";
    assert!(!has_error(text));
    assert_runs(
        &runs(&highlighted(Language::CSharp, text)),
        &[
            ("class", Keyword),
            ("Shape", Type),
            ("T", Type),
            ("public", Keyword),
            ("const", Keyword),
            ("int", Type),
            ("MaxSize", Constant),
            ("0x1F", Constant),
            ("private", Keyword),
            ("readonly", Keyword),
            ("double", Type),
            ("_width", Property),
            ("1.5e3", Constant),
            ("public", Keyword),
            ("event", Keyword),
            ("EventHandler", Type),
            ("Changed", Property),
            ("public", Keyword),
            ("string", Type),
            ("Name", Property),
            ("get", Keyword),
            ("private", Keyword),
            ("set", Keyword),
            ("\"a\\n\"", String),
            ("public", Keyword),
            ("Shape", Type),
            ("double", Type),
            ("base", Keyword),
            ("1", Constant),
            ("this", Keyword),
            ("_width", Property),
            ("public", Keyword),
            ("T", Type),
            ("this", Keyword),
            ("int", Type),
            ("public", Keyword),
            ("static", Keyword),
            ("Shape", Type),
            ("T", Type),
            ("operator", Keyword),
            ("Shape", Type),
            ("T", Type),
            ("T", Type),
            ("public", Keyword),
            ("override", Keyword),
            ("async", Keyword),
            ("Task", Type),
            ("int", Type),
            ("RunAsync", Function),
            ("CancellationToken", Type),
            ("default", Keyword),
        ],
    );
}

#[test]
fn csharp_statements() {
    let text = "void Main() {\n  if (a is null or not B { C: > 1 }) goto outer;\n  \
                var r = o switch { Point(var x, _) when x > 0 => x, _ => throw e };\n  \
                var q = from a in list where a.B orderby a.C select new { E = nameof(a) };\n  \
                await foreach (var x in Read().Where(y => y.Ok)) yield return x;\n  \
                await using var f = await Open();\n  List<int?> d = [1, .. e]; int? n = a?.B ?? c!.D;\n  \
                try { Console.WriteLine(Limits.Max); } catch (A.BException e) when (e.X) { }\n}\n";
    assert!(!has_error(text));
    assert_runs(
        &runs(&highlighted(Language::CSharp, text)),
        &[
            ("void", Type),
            ("Main", Function),
            ("if", Keyword),
            ("is", Keyword),
            ("null", Constant),
            ("or", Keyword),
            ("not", Keyword),
            ("B", Type),
            ("C", Property),
            ("1", Constant),
            ("goto", Keyword),
            ("outer", Property),
            ("var", Keyword),
            ("switch", Keyword),
            ("Point", Type),
            ("var", Keyword),
            ("when", Keyword),
            ("0", Constant),
            ("throw", Keyword),
            ("var", Keyword),
            ("from", Keyword),
            ("in", Keyword),
            ("where", Keyword),
            ("B", Property),
            ("orderby", Keyword),
            ("C", Property),
            ("select", Keyword),
            ("new", Keyword),
            ("nameof", Keyword),
            ("await", Keyword),
            ("foreach", Keyword),
            ("var", Keyword),
            ("in", Keyword),
            ("Read", Function),
            ("Where", Function),
            ("Ok", Property),
            ("yield", Keyword),
            ("return", Keyword),
            ("await", Keyword),
            ("using", Keyword),
            ("var", Keyword),
            ("await", Keyword),
            ("Open", Function),
            ("List", Type),
            ("int", Type),
            ("1", Constant),
            ("int", Type),
            ("B", Property),
            ("D", Property),
            ("try", Keyword),
            ("Console", Type),
            ("WriteLine", Function),
            ("Limits", Type),
            ("Max", Property),
            ("catch", Keyword),
            ("BException", Type),
            ("when", Keyword),
            ("X", Property),
        ],
    );
}

/// C# has more of these words than others: they are names where the grammar reads them so.
#[test]
fn a_name_that_is_a_keyword_elsewhere_is_no_keyword() {
    for word in [
        "add", "and", "by", "equals", "from", "get", "global", "group", "init", "into", "join",
        "let", "managed", "not", "on", "or", "orderby", "record", "remove", "select", "set",
        "value", "when", "where", "yield",
    ] {
        let text = format!("class A {{\n  void F(int {word}) {{ G(a.{word}, b); }}\n}}\n");
        let keywords = of_class(&text, Keyword);
        assert_eq!(keywords, ["class"], "{word}");
    }
}

/// Every form of string; the code in a hole is code.
#[test]
fn csharp_strings() {
    let text = "class A { object[] a = [\"b\\\"\", @\"c\\\", @\"d\"\"e\", 'f', '\\'', \"g\"u8, \"\"\"h \"i\" {j}\"\"\",\n\
                $\"k {L(1),3:x} {{m}}\", $@\"n\\{o}\", $$\"\"\"p {q} {{r}}\"\"\"]; }\n";
    assert!(!has_error(text));
    let document = highlighted(Language::CSharp, text);
    for part in [
        "\"b\\\"\"",
        "@\"c\\\"",
        "@\"d\"\"e\"",
        "'f'",
        "'\\''",
        "\"g\"u8",
        "\"\"\"h \"i\" {j}\"\"\"",
        "$\"k ",
        " {{m}}\"",
        "$@\"n\\",
        "$$\"\"\"p {q} ",
    ] {
        assert_all(&document, text, part, Some(String));
    }
    assert_all(&document, text, "L", Some(Function));
    for (part, name) in [("{o}", "o"), ("{{r}}", "r")] {
        let at = text.find(part).unwrap() + part.find(name).unwrap();
        assert_eq!(document.highlights().at(at), None, "{part}");
    }
}

/// The first branch is code. What an `#else` holds is one piece with no colours, and the code after it goes on as ever.
#[test]
fn csharp_directives() {
    let text = "#nullable enable\n#if DEBUG && !B\nint a;\n#else\nint b = \"c\";\n#endif\n#region D e\nlong f;\n#endregion\n\
                #pragma warning disable CS1\n";
    assert!(!has_error(text));
    let document = highlighted(Language::CSharp, text);
    for (part, class) in [
        ("#nullable", Some(Macro)),
        ("#if", Some(Macro)),
        ("DEBUG", Some(Constant)),
        ("int a", Some(Type)),
        ("int b = \"c\";", None),
        ("#endif", Some(Macro)),
        ("#region", Some(Macro)),
        ("long", Some(Type)),
        ("#pragma", Some(Macro)),
        ("CS1", Some(Constant)),
    ] {
        let part = part.strip_suffix(" a").unwrap_or(part);
        assert_all(&document, text, part, class);
    }
}

#[test]
fn comments_do_not_nest_and_hold_no_code() {
    let text = "/* a /* 'b' class C */ int x = 1; // int 'y' 2\n/** <a> */ int z;\n";
    assert_eq!(
        of_class(text, Comment),
        ["/* a /* 'b' class C */", "// int 'y' 2", "/** <a> */"]
    );
    assert_eq!(of_class(text, Type), ["int", "int"]);
}

#[test]
fn csharp_fences_take_its_grammar() {
    for tag in ["csharp", "cs", "C#"] {
        let text = format!("Text.\n\n```{tag}\nvar a = F(\"b\"); // c\n```\n");
        assert_runs(
            &runs(&highlighted(Language::Markdown, &text)),
            &[
                ("var", Keyword),
                ("F", Function),
                ("\"b\"", String),
                ("// c", Comment),
            ],
        );
    }
}
