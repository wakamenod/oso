//! Tests of Dart (ADR 0343): its captures, words that are keywords in some places only, strings
//! with code in them, comments, its fences, and what oso's copy of tree-sitter-dart changes. Its
//! definitions are in `defuns`' tests, and the crafted nesting of every grammar is `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Macro, Property, String, Type,
};

use tree_sitter::Parser;

use super::Document;
use super::fence::MAX_FENCE_BYTES;
use super::highlight_tests::{assert_runs, highlighted, runs};
use super::lisp_lua_tests::bytes_read;
use crate::language::Language;

/// Every byte of the first `part` of `text` is `highlight`, or plain.
#[track_caller]
fn assert_all(document: &Document, text: &str, part: &str, highlight: Option<Highlight>) {
    let at = text.find(part).expect("a part of the text");
    let classes: Vec<_> = (at..at + part.len())
        .map(|byte| document.highlights().at(byte))
        .collect();
    assert!(
        classes.iter().all(|class| *class == highlight),
        "{part:?} as {highlight:?}: {classes:?}"
    );
}

const DART: &str = "#!/usr/bin/env dart\n\
    /// A doc comment.\n\
    library my.app;\n\
    import 'package:a/a.dart' deferred as pre show Shown hide Hidden;\n\
    const MAX_SIZE = 0x1F;\n\
    typedef Callback = void Function(int count);\n\
    @immutable\n\
    abstract interface class Shape<T extends Object> extends pre.Base<T> with Mixed {\n  \
      final double width;\n  \
      static const Map<String, bool> table = {'k': true};\n  \
      const Shape(this.width, {super.key, required this.extra});\n  \
      Shape.square(num side) : width = side { init(); }\n  \
      factory Shape.of(int n) => Circle(n);\n  \
      @override\n  \
      Widget build(BuildContext context) => Text('hi', style: TextStyle(size: 1.5));\n  \
      int get area => 1;\n  \
      set area(int v) {}\n  \
      bool operator ==(Object other) => other is Shape && null == other;\n\
    }\n\
    enum Color { red, green }\n\
    extension type Id(int id) {}\n\
    Future<void> main() async {\n  \
      late final dynamic item;\n  \
      await run(Limits.MAX, list?.first);\n  \
      cascade..field = 1..call();\n  \
      switch (item) { case Shape(width: var w) when w > 2: break; default: }\n  \
      try { new Foo.named(#sym); } on Error catch (e) { rethrow; }\n\
    }\n";

/// What the grammar and the query make of [`DART`].
const DART_RUNS: [(&str, Highlight); 79] = [
    ("#!/usr/bin/env dart", Comment),
    ("/// A doc comment.", Comment),
    ("library", Keyword),
    ("'package:a/a.dart'", String),
    ("deferred", Keyword),
    ("as", Keyword),
    ("show", Keyword),
    ("Shown", Type),
    ("hide", Keyword),
    ("MAX_SIZE", Constant),
    ("0x1F", Constant),
    ("typedef", Keyword),
    ("Callback", Type),
    ("void", Type),
    ("Function", Type),
    ("@immutable", Macro),
    ("abstract", Keyword),
    ("interface", Keyword),
    ("Shape", Type),
    ("extends", Keyword),
    ("Base", Type),
    ("with", Keyword),
    ("Mixed", Type),
    ("double", Type),
    ("width", Property),
    ("static", Keyword),
    ("String", Type),
    ("bool", Type),
    ("table", Property),
    ("true", Constant),
    ("this", Keyword),
    ("super", Keyword),
    ("key", Property),
    ("required", Keyword),
    ("extra", Property),
    ("num", Type),
    ("square", Function),
    ("init", Function),
    ("factory", Keyword),
    ("of", Function),
    ("Circle", Type),
    ("@override", Macro),
    ("build", Function),
    ("Text", Type),
    ("style", Property),
    ("1.5", Constant),
    ("get", Keyword),
    ("area", Function),
    ("set", Keyword),
    ("operator", Keyword),
    ("is", Keyword),
    ("null", Constant),
    ("enum", Keyword),
    ("Color", Type),
    ("red", Constant),
    ("extension", Keyword),
    ("type", Keyword),
    ("Id", Type),
    ("id", Property),
    ("main", Function),
    ("async", Keyword),
    ("late", Keyword),
    ("dynamic", Type),
    ("await", Keyword),
    ("run", Function),
    ("Limits", Type),
    ("MAX", Constant),
    ("first", Property),
    ("field", Property),
    ("call", Function),
    ("when", Keyword),
    ("try", Keyword),
    ("new", Keyword),
    ("Foo", Type),
    ("#sym", Constant),
    ("on", Keyword),
    ("Error", Type),
    ("catch", Keyword),
    ("rethrow", Keyword),
];

#[test]
fn dart_captures() {
    let document = highlighted(Language::Dart, DART);
    assert_runs(&runs(&document), &DART_RUNS);
    // Prefixes, parameters, variables, operators and punctuation are plain.
    for part in [
        "pre show",
        "count",
        "context)",
        "other)",
        "item;",
        "cascade..",
        "=> ",
    ] {
        let part = part.split(' ').next().unwrap();
        assert_all(&document, DART, part, None);
    }
}

/// The grammar gives a name that is a keyword elsewhere the keyword's own token.
#[test]
fn a_name_that_is_a_keyword_elsewhere_is_no_keyword() {
    for word in [
        "abstract",
        "as",
        "augment",
        "await",
        "base",
        "covariant",
        "deferred",
        "dynamic",
        "export",
        "external",
        "factory",
        "get",
        "hide",
        "implements",
        "import",
        "inline",
        "interface",
        "late",
        "library",
        "mixin",
        "native",
        "on",
        "operator",
        "part",
        "required",
        "sealed",
        "set",
        "show",
        "static",
        "type",
        "typedef",
        "when",
        "yield",
    ] {
        let text = format!("void f() {{\n  var {word} = 1;\n  g({word}, a.{word});\n}}\n");
        let runs = runs(&highlighted(Language::Dart, &text));
        assert!(
            runs.iter()
                .filter(|(run, _)| run == word)
                .all(|(_, highlight)| *highlight == Property),
            "{word}: {runs:?}"
        );
        assert!(
            runs.contains(&(word.to_owned(), Property)),
            "{word}: {runs:?}"
        );
    }
}

#[test]
fn the_code_in_a_string_is_code() {
    let text = "var a = 'x $name y ${m['k'] + f(1)} \\n z';\n\
                var b = \"it's ${g(\"in\")}\";\n\
                var c = '''one $n\n'two' ''';\n\
                var d = \"\"\"q \"r\" s\"\"\";\n";
    let document = highlighted(Language::Dart, text);
    assert_runs(
        &runs(&document),
        &[
            ("'x ", String),
            (" y ", String),
            ("'k'", String),
            ("f", Function),
            ("1", Constant),
            (" \\n z'", String),
            ("\"it's ", String),
            ("g", Function),
            ("\"in\"", String),
            ("'''one ", String),
            ("'two' '''", String),
            ("\"\"\"q \"r\" s\"\"\"", String),
        ],
    );
    for part in ["$name", "${m[", "'] +", "$n\n"] {
        let part = part.trim_start_matches("']").trim();
        assert_all(&document, text, part, None);
    }
}

#[test]
fn a_raw_string_holds_no_code() {
    let text = "var a = r'\\' + r\"$b ${c}\" + r'''\n$d \\''' + e;\n";
    let document = highlighted(Language::Dart, text);
    for part in ["r'\\'", "r\"$b ${c}\"", "r'''", "$d \\'''"] {
        assert_all(&document, text, part, Some(String));
    }
    assert_all(&document, text, "e;", None);
}

#[test]
fn block_comments_nest_and_hold_no_code() {
    let text = "/* a /* 'b' */ class C */ var x = 1; // var 'y' 2\n/** doc /* [Z] */ */ f();\n";
    let document = highlighted(Language::Dart, text);
    assert_runs(
        &runs(&document),
        &[
            ("/* a /* 'b' */ class C */", Comment),
            ("var", Keyword),
            ("// var 'y' 2", Comment),
            ("/** doc /* [Z] */ */", Comment),
        ],
    );
}

#[test]
fn dart_fences_take_its_grammar() {
    for tag in ["dart", "Dart"] {
        let text = format!("Text.\n\n```{tag}\nfinal a = f('$b'); // c\n```\n");
        let runs = runs(&highlighted(Language::Markdown, &text));
        assert_runs(
            &runs,
            &[("final", Keyword), ("f", Function), ("// c", Comment)],
        );
    }
    let line = "final a = 1;\n";
    let body = line.repeat(MAX_FENCE_BYTES / line.len() + 1);
    let text = format!("```dart\n{body}```\n");
    let document = highlighted(Language::Markdown, &text);
    assert_all(&document, &text, line.trim_end(), None);
}

/// The crafted texts that made tree-sitter-dart 0.3.0's scanner search to the line's or the
/// text's end from every place, 16 KiB each, a fence's cap (ADR 0343, step 2 as built): oso's copy
/// reads each at most about twice, where 0.3.0 as published read `@` 8,000 times.
#[test]
fn crafted_dart_is_read_a_bounded_number_of_times() {
    for atom in [
        "@", "`", "{", "@`", "/*", "/*\n", "`/*\n", "/* */@", "a<b>/*\n", "a<b>/**/", "'${ {",
        "'''$", "\"\"\"x ",
    ] {
        let text = atom.repeat(MAX_FENCE_BYTES / atom.len());
        let read = bytes_read(Language::Dart, &text);
        assert!(
            read <= 8 * text.len(),
            "{atom:?}: {read} bytes read for {}",
            text.len()
        );
    }
}

/// An unclosed comment runs to the end of the text, as Dart reads it (oso's copy of
/// tree-sitter-dart; 0.3.0 as published read what follows as code).
#[test]
fn an_unclosed_block_comment_runs_to_the_end() {
    for open in ["/*", "/**", "/* /* */"] {
        let text = format!("var a = 1;\n{open} class B {{\n  int b = 'c';\n}}\n");
        let document = highlighted(Language::Dart, &text);
        assert_all(&document, &text, "var", Some(Keyword));
        for part in [open, "class B {", "int b = 'c';", "}"] {
            assert_all(&document, &text, part, Some(Comment));
        }
    }
}

/// oso's copy scans no string in error recovery: strings on the lines after an error, and most
/// beside one, are still strings.
#[test]
fn strings_near_a_syntax_error_are_strings() {
    let text = "void f( {\n  var a = 'open if;\n  print('it is \"for\" you');\n}\n\
                void g() {\n  if (a == ) { h('one if', \"don't else\"); }\n  foo(;\n  \
                bar('if $name then', 2); // end\n}\nvar x = ;\nvar y = 'return 42';\n";
    let document = highlighted(Language::Dart, text);
    for part in [
        "'it is \"for\" you'",
        "'one if'",
        "\"don't else\"",
        "'return 42'",
    ] {
        assert_all(&document, text, part, Some(String));
    }
    assert_all(&document, text, "$name", None);
    assert_all(&document, text, "// end", Some(Comment));
}

/// oso's changes to the scanner leave valid code's tree as it was: strings of each kind, nested
/// comments, annotations, and `<` read as type arguments or as an operator.
#[test]
fn valid_dart_parses_as_before() {
    let text = "/* a /* b */ c */ /** doc */\n\
                @A(1) @b /* c */ (int, int) f() => (1, 2);\n\
                var s = 'x $a ${b['k']} \\n' \"it's\" r'\\' '''two\n'lines' ''';\n\
                var t = [g(a < b, c > -d), h<int> /* e */ (1), i<j>.k];\n";
    let mut parser = Parser::new();
    parser
        .set_language(&Language::Dart.grammar().unwrap())
        .unwrap();
    let tree = parser.parse(text, None).unwrap();
    assert!(!tree.root_node().has_error());
    assert_eq!(tree.root_node().to_sexp(), VALID_DART_TREE);
}

/// The tree tree-sitter-dart 0.3.0 as published gives the text above.
const VALID_DART_TREE: &str = concat!(
    "(source_file (comment (block_comment)) (documentation_comment ",
    "(documentation_block_comment)) (function_declaration (annotation name: (identifier) ",
    "(annotation_arguments (annotation_open_paren) (decimal_integer_literal))) (annotation ",
    "name: (identifier)) (comment (block_comment)) signature: (function_signature ",
    "return_type: (type (record_type (record_type_field type: (type (type_identifier))) ",
    "(record_type_field type: (type (type_identifier))))) name: (identifier) parameters: ",
    "(formal_parameter_list)) body: (function_body (record_literal (record_field ",
    "(decimal_integer_literal)) (record_field (decimal_integer_literal))))) ",
    "(top_level_variable_declaration (initialized_identifier_list (initialized_identifier ",
    "name: (identifier) value: (string_literal (string_literal_single_quotes ",
    "(template_chars_single_single) (template_substitution (identifier_dollar_escaped)) ",
    "(template_chars_single_single) (template_substitution (index_expression object: ",
    "(identifier) index: (string_literal (string_literal_single_quotes ",
    "(template_chars_single_single))))) (template_chars_single_single) (escape_sequence)) ",
    "(string_literal_double_quotes (template_chars_double_single) ",
    "(template_chars_double_single)) (raw_string_literal_single_quotes ",
    "(template_chars_raw_slash)) (string_literal_single_quotes_multiple ",
    "(template_chars_single) (template_chars_single) (template_chars_single)))))) ",
    "(top_level_variable_declaration (initialized_identifier_list (initialized_identifier ",
    "name: (identifier) value: (list_literal (call_expression function: (identifier) ",
    "arguments: (arguments (relational_expression (identifier) operator: ",
    "(relational_operator) (identifier)) (relational_expression (identifier) operator: ",
    "(relational_operator) (unary_expression operator: (prefix_operator) (identifier))))) ",
    "(call_expression function: (instantiation_expression function: (identifier) ",
    "type_arguments: (type_arguments (type (type_identifier)))) (comment (block_comment)) ",
    "arguments: (arguments (decimal_integer_literal))) (member_expression object: ",
    "(instantiation_expression function: (identifier) type_arguments: (type_arguments (type ",
    "(type_identifier)))) property: (identifier)))))))",
);
