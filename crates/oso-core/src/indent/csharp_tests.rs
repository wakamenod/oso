//! Tests of C#'s indentation rules (ADR 0390): a file that must reindent to itself, also from flat text, lines that keep
//! their shape, strings and directives, new lines, that a second time moves nothing, and long texts in time.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use proptest::prelude::*;

use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style, csharp};
use crate::rope::Rope;
use crate::test_time::within;

fn four() -> Settings {
    Settings::new(4, Style::Spaces, 4).unwrap()
}

fn answers(text: &str) -> Vec<Answer> {
    let rope = Rope::from(text);
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let mut budget = Budget::with_limit(rope.len() + lines.len() * LINE_COST + LINE_LOOKBACK);
    let answers = csharp(&rope, four(), &lines, &mut budget);
    assert!(!budget.is_spent(), "the budget ran out");
    answers
}

/// `text` as a save leaves it.
fn moved(text: &str) -> String {
    let lines = text.split('\n').zip(answers(text));
    let lines = lines.map(|(line, answer)| match answer {
        Answer::Column(column) if !line.trim().is_empty() => " ".repeat(column) + line.trim_start(),
        _ => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[track_caller]
fn goes(before: &str, after: &str) {
    let found = moved(before);
    assert!(found == after, "found:\n{found}\nwanted:\n{after}");
    assert_eq!(moved(after), after, "a second time");
}

/// Every line of it goes by level, so that it comes from flat text too.
const BY_LEVEL: &str = r#"using System;

namespace Tides
{
    [Serializable]
    public sealed class Harbour<T> : Place
    {
        private const int Most = 3;

        public int Depth { get; set; } = 4;

        public int Width
        {
            get { return width; }
            set => width = value;
        }

        public Harbour(int depth) : base(depth)
        {
            Depth = depth;
        }

        [Fact]
        [Trait("a", "b")]
        public new async Task<int> Rise(int[] hours)
        {
            if (hours.Length == 0)
                return 0;
            else if (hours.Length > Most)
            {
                throw new Exception();
            }
            else
                Wait();
            foreach (var hour in hours)
                if (hour > 0)
                    Wait();
                else
                    Go();
            using (Open())
            using (Close())
            {
                Go();
            }
            await foreach (var a in Seas())
            {
                Go(a);
            }
            do
            {
                Go();
            } while (true);
            switch (hours[0])
            {
                case 1:
                case 2 when Most > 1:
                    Go();
                    break;
                case 3:
                {
                    Go();
                    break;
                }
                default:
                    return 1;
            }
            try
            {
                Go();
            }
            catch (Exception e) when (e.Message == "}")
            {
                Go();
            }
            finally
            {
                Go();
            }
            var sea = new Sea
            {
                Name = "a",
                Ports = new[]
                {
                    1,
                    2,
                },
            };
            var kind = hours[0] switch
            {
                1 => "one",
                > 2 and < 4 => "three",
                _ => throw new Exception(),
            };
            Seas().Each(x =>
            {
                Go(x);
            });
            int[] all =
            [
                1,
                2,
            ];
            var f = delegate (int a)
            {
                return a;
            };
            return hours.Length;

            int Local(int a)
            {
                return a;
            }
        }
    }

    public enum Kind
    {
        // One.
        [Obsolete]
        Small,
        Large = 2,
    }

    public record Point(int X, int Y);

    interface IDrawn
    {
        void Draw();
    }
}
"#;

#[test]
fn a_file_by_level_comes_from_flat_text() {
    goes(BY_LEVEL, BY_LEVEL);
    let flat: Vec<_> = BY_LEVEL.split('\n').map(str::trim_start).collect();
    goes(&flat.join("\n"), BY_LEVEL);
    // A `{` right after its label stands with it, or one level in.
    let text = "switch (a)\n{\n    case 1:\n        {\n            b();\n        }\n}\n";
    goes(text, text);
    // And with a `{` at its line's end.
    let text = "class A {\n    void M() {\n        if (a) {\n            b();\n        } else {\n            c(x => {\n                d();\n            });\n        }\n        var e = new F {\n            G = 1,\n        };\n    }\n}\n";
    goes(text, text);
    let flat: Vec<_> = text.split('\n').map(str::trim_start).collect();
    goes(&flat.join("\n"), text);
}

/// A line that goes on keeps its distance from its statement's first, and goes with it.
#[test]
fn what_goes_on_keeps_its_shape() {
    goes(
        "class A\n{\n  void M()\n  {\n      var a = b\n                 .C()\n                 .D(x =>\n                 {\n                   e();\n                 })\n             + f;\n      G(1,\n        2);\n      H(\n          i\n      );\n      var q = from s in t\n              where s\n              select s;\n  }\n}\n",
        "class A\n{\n    void M()\n    {\n        var a = b\n                   .C()\n                   .D(x =>\n                   {\n                       e();\n                   })\n               + f;\n        G(1,\n          2);\n        H(\n            i\n        );\n        var q = from s in t\n                where s\n                select s;\n    }\n}\n",
    );
    // One that stands no deeper goes one level in.
    goes(
        "class A : B\nwhere C : D\n{\nint E =>\nf(\ng,\nh);\n}\n",
        "class A : B\n    where C : D\n{\n    int E =>\n        f(\n            g,\n            h);\n}\n",
    );
}

/// Strings over lines, with the lines that end them, and directives.
#[test]
fn strings_and_directives_stay() {
    for kept in [
        "@\"a\n  {\n \"\"b\n      \"",
        "\"\"\"\n  a { \"\"\n    b\n  \"\"\"",
        "$\"\"\"\"\n  a \"\"\" {c}\n \"\"\"\"",
        "$$\"\"\"\n  a { {{c(\"}\")}}\n \"\"\"",
        "$@\"a {b}\n  {{ {c[\"{\"]}\n\"",
        "/* a\n  {\n*/ 1",
    ] {
        let head = "class A\n{\n    void M()\n    {\n";
        let text = format!("{head}        var a = {kept};\n        b();\n    }}\n}}\n");
        if kept.starts_with("/*") {
            assert!(moved(&text).ends_with("1;\n        b();\n    }\n}\n"));
        } else {
            goes(&text, &text);
        }
    }
    for one in [
        "'{'",
        "'\\''",
        "'\\\\'",
        "\"{\"",
        "\"\\\"{\"",
        "@\"{\\\"",
        "\"\"",
        "$\"{a[\"{\"]} {{\"",
        "@class",
    ] {
        let text = format!("class A\n{{\n    B c = {one};\n    D e;\n}}\n");
        goes(&text, &text);
    }
    let text = "void M()\n{\n    a();\ntop:\n    b();\n  end: c();\n}\n";
    goes(text, text);
    let text = "#if A\nclass A {\n#else\nclass B {\n#endif\n    void M()\n    {\n#region r\n        if (a)\n#if B\n        {\n#elif C\n            b();\n#endif\n            c();\n        }\n    #endregion\n    }\n}\n";
    goes(text, text);
}

#[test]
fn a_new_line_goes_where_the_rules_say() {
    for (text, at) in [
        ("class A\n{|", 4),
        ("class A\n{|}", 0),
        ("class A\n{\n    void M()|", 8),
        ("class A\n{\n    void M()|{", 4),
        ("class A\n{\n    void M()\n    {|", 8),
        ("if (a)|", 4),
        ("if (a)\n    b();|", 0),
        ("if (a)\n    b();|else", 0),
        ("switch (a)\n{|", 4),
        ("switch (a)\n{\n    case 1:|", 8),
        ("switch (a)\n{\n    case 1:\n        b();|", 8),
        ("switch (a)\n{\n    case 1:\n        b();|case", 4),
        ("switch (a)\n{\n    case 1:\n        b();|}", 0),
        ("var a = b switch\n{\n    1 => 2,|", 4),
        ("var a =|", 4),
        ("var a = b\n  .C()|", 2),
        ("f(a,|", 4),
        ("f(a,\n  b,|", 2),
        ("f(a, x =>|{", 0),
        ("[A]|", 0),
        ("var a = new B\n{\n    C = 1,|", 4),
        ("var a = @\"\n   b|", 3),
        ("a();|", 0),
    ] {
        let at_text = text.find('|').unwrap();
        let rope = Rope::from(text.replace('|', "").as_str());
        let answer = csharp(&rope, four(), &[Line::New(at_text)], &mut Budget::new())[0];
        assert_eq!(answer, Answer::Column(at), "{text:?}");
    }
}

#[test]
fn a_long_text_is_read_in_time() {
    for (case, text) in [
        ("blocks", "a {\n  b(c,\n d);\n}\n".repeat(20_000)),
        ("steps", "{\n".repeat(80_000)),
        ("braces", "{".repeat(1 << 20)),
        ("quotes", "\"".repeat(1 << 20)),
        ("holes", "$\"{".repeat(300_000)),
        (
            "ifs",
            format!(
                "{}{}",
                "{\n".repeat(60),
                "#if A\n#else\n#endif\n".repeat(20_000)
            ),
        ),
        ("open ifs", "#if A\n{\n".repeat(50_000)),
        ("else", "if (a) b; else ".repeat(60_000)),
    ] {
        within(Duration::from_secs(5), case, || answers(&text));
    }
}

proptest! {
    /// Whatever a file holds, a second save moves nothing, and a save changes blanks at lines' starts alone.
    #[test]
    fn a_second_time_moves_nothing(
        lines in prop::collection::vec((0..7usize, prop::sample::select(vec![
            "class A", "{", "}", "a();", "a(", ")", "b,", "", "// c", "if (a)", "else", "else {", "switch (a) {", "case 1:", "default: b();", "var a = b", ".c()", "x => {",
            "x =>", "});", "};", "new A {", "[A]", "@\"a", "\"", "\"\"\"", "$\"{", "#if A", "#else", "#endif", "/* d", "*/", "using (a)", "enum E {", "+ 1;", "a switch", "1 => 2,", "return", ") {", "e:",
        ])), 0..30)
    ) {
        let text: Vec<_> = lines.iter().map(|(blanks, line)| " ".repeat(*blanks) + line).collect();
        let text = text.join("\n");
        let once = moved(&text);
        prop_assert_eq!(moved(&once), once.clone());
        prop_assert!(once.split('\n').map(str::trim_start).eq(text.split('\n').map(str::trim_start)));
    }
}
