//! The rules of the languages of brackets and tags (ADR 0164), Ruby's, C++'s and Bash's
//! (ADR 0215), Dart's (ADR 0343), Swift's (ADR 0346) and Python's (ADR 0347), in 2 MiB files: `RET` at one cursor and at 1000, every line as `indent-region` asks,
//! files with no anchor past their first line, and crafted nesting.
//!
//! Must not depend on: crate internals; it uses only the public API, and the timing helpers
//! of `text_perf`.

use std::time::{Duration, Instant};

use oso_core::indent::{self, Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style};
use oso_core::rope::Rope;

use super::super::{Lcg, MB, percentiles};

type Rules = fn(&Rope, Settings, &[Line], &mut Budget) -> Vec<Answer>;

/// A unit of each language as its formatter writes it, with anchors at column 0.
const CSS: &str = "/* Cards */\n.card > .title:hover,\n.card::after {\n  color: var(--accent);\n  background: url(\"a{.png\");\n}\n\n@media (min-width: 600px) {\n  .card {\n    padding: 0 calc(1rem + 2px);\n  }\n}\n\n";
const JSON_ITEM: &str = "    {\n      \"name\": \"item { [\",\n      \"values\": [1, 2, 3],\n      \"nested\": {\n        \"ok\": true\n      }\n    },\n";
const TSX: &str = "export function Card({ items }: Props) {\n  const total = items\n    .map((i) => i.value)\n    .reduce((a, b) => a + b, 0);\n  switch (total) {\n    case 0:\n      return null;\n    default:\n      break;\n  }\n  return (\n    <div className=\"card\">\n      {items.map((i) => (\n        <Item key={i.id} onClick={() => go(`/${i.id}`)} />\n      ))}\n      <p>Don't {total}</p>\n    </div>\n  );\n}\n\n";
const GO: &str = "func compute(items []Item) (int, error) {\n\ttotal := 0\n\tfor _, i := range items {\n\t\tswitch i.Kind {\n\t\tcase 1:\n\t\t\ttotal += i.Value\n\t\tdefault:\n\t\t\treturn 0, fmt.Errorf(`raw {\n%d`, i.Kind)\n\t\t}\n\t}\n\treturn total, nil\n}\n\n";
pub(super) const RUBY: &str = "class Solver < Base\n  attr_reader :items, :memo\n\n  def initialize(items)\n    @items = items\n    @memo = Hash.new { |h, k|\n      h[k] = k * 2\n    }\n  end\n\n  def solve(n)\n    return 0 if n.zero?\n    total = items\n              .select(&:even?)\n              .sum\n    case total\n    when 0 then nil\n    else\n      puts format(\"%d end\", total),\n           <<~EOS\n        done #{total}\n      EOS\n    end\n    total.times do |i|\n      memo[i] ||= i / 2 + %w[a b].size\n    end\n  end\nend\n\n";
const CPP: &str = "namespace solve {\ntemplate <typename T>\nclass Grid : public Base\n{\npublic:\n  Grid(int w)\n    : w_(w)\n  {\n  }\n  int area() const {\n    return w_ * w_;\n  }\nprivate:\n  T w_;\n};\n}\n\nint\nmain(int argc, char** argv)\n{\n  /* a {\n   * comment */\n  std::vector<int> v = {1, 2,\n                        3};\n  for (int i = 0; i < argc; i++)\n    if (i % 2 == 0)\n      v.push_back(i);\n    else\n      v.pop_back();\n  auto f = [&](int x) {\n    return x * 2;\n  };\n  switch (argc) {\n  case 1:\n    std::cout << \"one {\"\n              << f(1);\n    break;\n  }\n  return 0;\n}\n\n";
const BASH: &str = "build() {\n  local target=$1\n  if [ -z \"$target\" ]; then\n    echo \"no target {\" >&2\n    return 1\n  fi\n  for f in src/*.c; do\n    case \"$f\" in\n      *_test.c) continue ;;\n      *)\n        cc -c \"$f\" \\\n           -o \"${f%.c}.o\"\n        ;;\n    esac\n  done\n  find . -name '*.o' |\n    xargs ar rcs \"lib$target.a\"\n}\n\n";
const DART: &str = "class Card extends StatelessWidget {\n  const Card({required this.items, super.key})\n    : assert(items != null),\n      total = 0;\n\n  @override\n  Widget build(BuildContext context) {\n    final names = items\n        .where((i) => i.value > 1)\n        .map((i) => '${i.name} {')\n        .toList();\n    final paint = Paint()\n      ..color = Colors.red\n      ..width =\n          one +\n          two;\n    switch (names.length) {\n      case 0:\n        return const Empty();\n      default:\n        break;\n    }\n    return Column(\n      children: [\n        if (wide) const Bar(),\n        for (final name in names)\n          Text(\n            name.isEmpty\n                ? 'none'\n                : name,\n          ),\n      ],\n    );\n  }\n}\n\n";
const SWIFT: &str = "struct Card: View {\n  @State private var names: [String] = []\n\n  var body: some View {\n    let total = items\n      .filter { $0.value > 1 }\n      .map { \"\\($0.name) {\" }\n    VStack(alignment: .leading) {\n      ForEach(total, id: \\.self) { name in\n        Text(name)\n          .padding()\n      }\n      if let first = names.first,\n        first.isEmpty\n      {\n        Text(\"none\")\n      }\n    }\n    .task {\n      switch total.count {\n      case 0:\n        return\n      default:\n        await load(\n          names: names,\n          text: \"\"\"\n            one {\n            \"\"\"\n        )\n      }\n    }\n  }\n}\n\n";
const PYTHON: &str = "class Card(Base):\n    \"\"\"A card.\n\n    class of its own\n    \"\"\"\n\n    @property\n    def total(self, items: dict[str, int]) -> int:\n        names = [\n            f\"{i.name} {{\"\n            for i in items  # (\n            if i.value > 1\n        ]\n        try:\n            return sum(len(name) for name in names,\n                       start=1)\n        except (KeyError, ValueError) as error:\n            raise Missing('it\\'s') from error\n        else:\n            total = one + \\\n                two\n        match total:\n            case 0:\n                return None\n            case _:\n                pass\n\n\n";
const HTML_ITEM: &str = "    <section class=\"card\">\n      <h2>Title &amp; more</h2>\n      <img src=\"a.png\">\n      <ul>\n        <li>One</li>\n        <li><a href=\"#\">Two</a></li>\n      </ul>\n      <!-- a comment -->\n    </section>\n";

fn two() -> Settings {
    Settings::new(2, Style::Spaces, 8).unwrap_or_default()
}

fn tabs() -> Settings {
    Settings::new(8, Style::Tabs, 8).unwrap_or_default()
}

/// One JSON document of about `bytes`: an array of objects, no anchor past its first line.
fn json_file(bytes: usize) -> String {
    format!(
        "{{\n  \"items\": [\n{}    {{}}\n  ]\n}}\n",
        JSON_ITEM.repeat(bytes / JSON_ITEM.len() + 1)
    )
}

/// One HTML page of about `bytes`: everything inside `<html>`, no anchor past its first lines.
fn html_file(bytes: usize) -> String {
    format!(
        "<!doctype html>\n<html>\n  <body>\n{}  </body>\n</html>\n",
        HTML_ITEM.repeat(bytes / HTML_ITEM.len() + 1)
    )
}

fn timed(
    rules: Rules,
    settings: Settings,
    rope: &Rope,
    lines: &[Line],
    budget: &mut Budget,
) -> Duration {
    let started = Instant::now();
    let _ = rules(rope, settings, lines, budget);
    started.elapsed()
}

/// `RET` at one cursor at random line ends, at 1000 spread cursors, and every line, in `text`.
fn costs(label: &str, rules: Rules, settings: Settings, text: &str) {
    let rope = Rope::from(text);
    let rows = rope.line_count();
    let mut rng = Lcg(23);
    let mut one: Vec<Duration> = (0..2000)
        .map(|_| {
            let at = rope.line_end(rng.below(rows));
            timed(rules, settings, &rope, &[Line::New(at)], &mut Budget::new())
        })
        .collect();
    let (p50, p99) = percentiles(&mut one);
    let most = one.iter().max().copied().unwrap_or_default();
    println!("{label:<14} RET at 1        p50 {p50:>9.2?}  p99 {p99:>9.2?}  max {most:>9.2?}");
    let lines: Vec<_> = (0..1000)
        .map(|index| Line::New(rope.line_end(index * rows / 1000)))
        .collect();
    let mut spent = false;
    let mut many: Vec<Duration> = (0..20)
        .map(|_| {
            let mut budget = Budget::new();
            let elapsed = timed(rules, settings, &rope, &lines, &mut budget);
            spent |= budget.is_spent();
            elapsed
        })
        .collect();
    let (p50, p99) = percentiles(&mut many);
    println!("{label:<14} RET at 1000     p50 {p50:>9.2?}  p99 {p99:>9.2?}  spent {spent}");
    let every: Vec<_> = (0..rows).map(Line::Row).collect();
    let needed = rope.len() + rows * LINE_COST + LINE_LOOKBACK;
    let mut region: Vec<Duration> = (0..5)
        .map(|_| {
            timed(
                rules,
                settings,
                &rope,
                &every,
                &mut Budget::with_limit(needed),
            )
        })
        .collect();
    let (p50, _) = percentiles(&mut region);
    println!("{label:<14} every line      p50 {p50:>9.2?}  ({rows} lines)");
}

/// Crafted nesting past the depth kept, and a line of tags, in 2 MiB.
fn crafted() {
    let cases: [(&str, Rules, String); 16] = [
        ("{ x 2 MiB", indent::css, "{\n".repeat(MB)),
        (
            "[ x 2 MiB",
            indent::json,
            "[".repeat(2 * MB / 8000).repeat(8000),
        ),
        ("<a> x 2 MiB", indent::html, "<a>\n".repeat(MB / 2)),
        ("${` x 2 MiB", indent::javascript, "`${\n".repeat(MB / 2)),
        ("<a {x}", indent::javascript, "x = <a b={(\n".repeat(MB / 6)),
        (
            "do |x| x 2 MiB",
            indent::ruby,
            "a.each do |x|\n".repeat(MB / 7),
        ),
        ("C++ { x 2 MiB", indent::cpp, "f() {\n".repeat(MB / 3)),
        ("C++ if x 2 MiB", indent::cpp, "if (a)\n".repeat(MB / 4)),
        ("Bash { x 2 MiB", indent::bash, "f() {\n".repeat(MB / 3)),
        (
            "Bash if x 2 MiB",
            indent::bash,
            "if a; then\n".repeat(MB / 6),
        ),
        ("Dart { x 2 MiB", indent::dart, "f() {\n".repeat(MB / 3)),
        ("Dart = x 2 MiB", indent::dart, "a =\n".repeat(MB / 2)),
        ("Swift { x 2 MiB", indent::swift, "f() {\n".repeat(MB / 3)),
        ("Swift .a 2 MiB", indent::swift, ".a\n".repeat(2 * MB / 3)),
        ("Python if 2 MiB", indent::python, "if a:\n".repeat(MB / 3)),
        ("Python ( 2 MiB", indent::python, "f(\n".repeat(2 * MB / 3)),
    ];
    for (label, rules, text) in cases {
        let rope = Rope::from(text.as_str());
        let mut samples: Vec<Duration> = (0..200)
            .map(|index| {
                let at = rope.line_end(index * rope.line_count() / 200);
                timed(rules, two(), &rope, &[Line::New(at)], &mut Budget::new())
            })
            .collect();
        let (p50, p99) = percentiles(&mut samples);
        println!("crafted {label:<12} RET p50 {p50:>9.2?}  p99 {p99:>9.2?}");
    }
    crafted_lines();
}

/// One long line each, `RET` after it: a regular expression that never closes, a class that
/// never closes, end tags of no open element under a full stack, Ruby's literals,
/// operators, names and `end`s, C++'s brackets, `if`s and raw strings, and Bash's brackets,
/// operators and heredocs.
fn crafted_lines() {
    let lines: [(&str, Rules, String); 12] = [
        (
            "/\\ 64 KiB line",
            indent::javascript,
            format!("x = 1;\n{}", "/\\".repeat(32_000)),
        ),
        (
            "/[ 64 KiB line",
            indent::javascript,
            format!("x = 1;\n{}", "/[".repeat(32_000)),
        ),
        (
            "</> 64 KiB line",
            indent::html,
            format!("{}{}", "<a>\n".repeat(256), "</>".repeat(21_000)),
        ),
        (
            "Ruby /a 64 KiB",
            indent::ruby,
            format!("x = 1\n{}", "puts /a".repeat(9_300)),
        ),
        (
            "Ruby /[/, 64 KiB",
            indent::ruby,
            format!("x = 1\n{}", "/[/,".repeat(16_000)),
        ),
        (
            "Ruby + 64 KiB",
            indent::ruby,
            format!("x = 1\n{}", "+".repeat(64_000)),
        ),
        (
            "Ruby a 64 KiB",
            indent::ruby,
            format!("x = 1\n{}", "a ".repeat(32_000)),
        ),
        (
            "Ruby <<~A 64 KiB",
            indent::ruby,
            format!("x = 1\n{}", "<<~A ".repeat(13_000)),
        ),
        (
            "Ruby ( end 64 KiB",
            indent::ruby,
            format!("{}\n{}", "(".repeat(300), "end ".repeat(16_000)),
        ),
        (
            "C++ ( 64 KiB",
            indent::cpp,
            format!("int x;\n{}", "(".repeat(64_000)),
        ),
        (
            "C++ if else 64 KiB",
            indent::cpp,
            format!("int x;\n{}", "if (a) b; else ".repeat(4_300)),
        ),
        (
            "C++ R\"a( 64 KiB",
            indent::cpp,
            format!("int x;\n{}", "R\"a(".repeat(16_000)),
        ),
    ];
    time_lines(
        lines
            .into_iter()
            .chain(crafted_bash_lines())
            .chain(crafted_dart_lines())
            .chain(crafted_swift_lines())
            .chain(crafted_python_lines()),
    );
}

/// Bash's long lines: closers after 256 open frames, brackets, operators and heredocs.
fn crafted_bash_lines() -> [(&'static str, Rules, String); 5] {
    [
        (
            "Bash { ;; 64 KiB",
            indent::bash,
            format!("x\n{}{}", "{ ".repeat(256), ";;".repeat(32_000)),
        ),
        (
            "Bash ( }; 64 KiB",
            indent::bash,
            format!("x\n{}{}", "( ".repeat(256), "};".repeat(32_000)),
        ),
        (
            "Bash $( 64 KiB",
            indent::bash,
            format!("x\n{}", "$(".repeat(32_000)),
        ),
        (
            "Bash a && 64 KiB",
            indent::bash,
            format!("x\n{}", "a && ".repeat(13_000)),
        ),
        (
            "Bash <<a 64 KiB",
            indent::bash,
            format!("x\n{}", "<<a ".repeat(16_000)),
        ),
    ]
}

/// Dart's long lines: brackets, types, conditionals, and values after 256 levels.
fn crafted_dart_lines() -> [(&'static str, Rules, String); 5] {
    [
        (
            "Dart ( 64 KiB",
            indent::dart,
            format!("x;\n{}", "(".repeat(64_000)),
        ),
        (
            "Dart ): 64 KiB",
            indent::dart,
            format!("x;\n{}", "):".repeat(32_000)),
        ),
        (
            "Dart a< ; 64 KiB",
            indent::dart,
            format!("x;\n{}", "a<b<c<d;".repeat(8_000)),
        ),
        (
            "Dart = = 64 KiB",
            indent::dart,
            format!("{}{}", "a =\n".repeat(400), "a = ".repeat(16_000)),
        ),
        (
            "Dart ? : 64 KiB",
            indent::dart,
            format!("{}{}", "a\n? b\n".repeat(200), "a ? b : c : ".repeat(5_300)),
        ),
    ]
}

/// Swift's long lines: brackets, types, interpolations, and `/`s and `#`s that close nothing.
fn crafted_swift_lines() -> [(&'static str, Rules, String); 6] {
    let line = |piece: &str| format!("x\n{}", piece.repeat(64_000 / piece.len()));
    [
        ("Swift ( 64 KiB", indent::swift, line("(")),
        ("Swift a< ; 64 KiB", indent::swift, line("a<b<c;")),
        ("Swift \"\\( 64 KiB", indent::swift, line("\"\\(")),
        ("Swift /a 64 KiB", indent::swift, line(" /a[")),
        ("Swift # 64 KiB", indent::swift, line("#")),
        (
            "Swift \"\\# 64 KiB",
            indent::swift,
            format!("x\n##\"{}", "\\#".repeat(32_000)),
        ),
    ]
}

/// Python's long lines: brackets, strings, and what may be a `case`.
fn crafted_python_lines() -> [(&'static str, Rules, String); 4] {
    let line = |label, text: String| (label, indent::python as Rules, format!("x\n{text}"));
    [
        line("Python ( 64 KiB", "(".repeat(64_000)),
        line("Python a, 64 KiB", format!("f({}", "é,(".repeat(16_000))),
        line("Python '' 64 KiB", "'''\\'''''''".repeat(5_800)),
        line(
            "Python case 64 KiB",
            format!("case {}", "'(' ".repeat(16_000)),
        ),
    ]
}

/// `RET` after each of `lines`, the last line of a text.
fn time_lines(lines: impl Iterator<Item = (&'static str, Rules, String)>) {
    for (label, rules, text) in lines {
        let rope = Rope::from(text.as_str());
        let mut samples: Vec<Duration> = (0..50)
            .map(|_| {
                timed(
                    rules,
                    two(),
                    &rope,
                    &[Line::New(rope.len())],
                    &mut Budget::new(),
                )
            })
            .collect();
        let (p50, p99) = percentiles(&mut samples);
        println!("crafted {label:<16} RET p50 {p50:>9.2?}  p99 {p99:>9.2?}");
    }
}

/// YAML: `RET` after a line at 1 and 1000 cursors, and `TAB`'s stops at 1000 rows, in a 2 MiB
/// workflow-shaped file and in one with a single key at column 0.
fn yaml_costs() {
    let unit = "  job:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: a@v4\n      - run: |\n          cargo test\n        # a comment\n";
    let workflow = format!("jobs:\n{}", unit.repeat(2 * MB / unit.len()));
    let one_key = format!(
        "paths:\n{}",
        unit.replace("  job", "  /path").repeat(2 * MB / unit.len())
    );
    for (label, text) in [("YAML", workflow), ("YAML one key", one_key)] {
        let rope = Rope::from(text.as_str());
        let rows = rope.line_count();
        let mut rng = Lcg(29);
        let mut one: Vec<Duration> = (0..2000)
            .map(|_| {
                let at = rope.line_end(rng.below(rows));
                timed(
                    indent::yaml,
                    two(),
                    &rope,
                    &[Line::New(at)],
                    &mut Budget::new(),
                )
            })
            .collect();
        let (p50, p99) = percentiles(&mut one);
        println!("{label:<14} RET at 1        p50 {p50:>9.2?}  p99 {p99:>9.2?}");
        let started = Instant::now();
        let mut budget = Budget::new();
        let kept = (0..1000)
            .filter(|index| {
                indent::yaml_stops(&rope, two(), index * rows / 1000, &mut budget).is_empty()
            })
            .count();
        println!(
            "{label:<14} TAB at 1000     {:>9.2?}  rows kept {kept}",
            started.elapsed()
        );
    }
}

pub(super) fn code_costs() {
    println!(
        "== Languages of brackets and tags (ADR 0164), Ruby, C++ and Bash (ADR 0215), Dart (ADR 0343), Swift (ADR 0346) and Python (ADR 0347)"
    );
    yaml_costs();
    costs("CSS", indent::css, two(), &CSS.repeat(2 * MB / CSS.len()));
    costs("JSON", indent::json, two(), &json_file(2 * MB));
    costs(
        "TSX",
        indent::javascript,
        two(),
        &TSX.repeat(2 * MB / TSX.len()),
    );
    costs("Go", indent::go, tabs(), &GO.repeat(2 * MB / GO.len()));
    costs("HTML", indent::html, two(), &html_file(2 * MB));
    costs(
        "Ruby",
        indent::ruby,
        two(),
        &RUBY.repeat(2 * MB / RUBY.len()),
    );
    costs("C++", indent::cpp, two(), &CPP.repeat(2 * MB / CPP.len()));
    costs(
        "Bash",
        indent::bash,
        two(),
        &BASH.repeat(2 * MB / BASH.len()),
    );
    costs(
        "Dart",
        indent::dart,
        two(),
        &DART.repeat(2 * MB / DART.len()),
    );
    costs(
        "Swift",
        indent::swift,
        two(),
        &SWIFT.repeat(2 * MB / SWIFT.len()),
    );
    costs(
        "Python",
        indent::python,
        Settings::default(),
        &PYTHON.repeat(2 * MB / PYTHON.len()),
    );
    crafted();
}
