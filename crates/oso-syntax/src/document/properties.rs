//! Properties of documents under random edits, on texts of several rope chunks (ADR 0111).
//!
//! Must not depend on: the worker; these call a document directly.
//!
//! tree-sitter does not promise that an incremental parse gives the tree a fresh one gives once
//! error recovery is involved. So a document is compared with the parse of the same history fed
//! one contiguous string, which must match it always, and with a fresh parse only where neither
//! tree holds an error.

use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Splice;
use proptest::prelude::*;
use tree_sitter::{Parser, Tree};

use super::tests::{LONG, apply, cases, nodes, parsed};
use super::{Document, Parsed, wall};
use crate::edit::input_edits;
use crate::language::Language;

/// Pieces that edits insert: tokens of each language, line breaks, text of several bytes a
/// character, so that points count bytes, a capital, which makes a Rust name a type with the
/// same tree, a fence and its languages, which change how its content is highlighted, a long
/// one, so that an edit spans chunks, Go's fence and a token of it, TSX's fence, a tag and a
/// template's code, and HTML's elements of embedded code, a `type` that changes their language,
/// YAML's item and key, and HTML's fence, C++'s template and raw string, C's directive and the
/// C++ fence, Ruby's interpolation, heredoc, its word again, a block's end and Ruby's fence,
/// Bash's command substitution, heredoc, its word line and fence, Dart's long string,
/// interpolation, type arguments, an unclosed comment and its fence, Swift's raw string,
/// interpolation, a raw one's, directive and fence, Python's f-string, deeper block, joined
/// line and fence, a Dockerfile's command, heredoc, its end, comment and stage, and a
/// Makefile's rule, recipe line, shell call, conditional and fence, and Java's text block,
/// annotation and fence, and Kotlin's template, backtick and fence. New pieces go at the end,
/// as do new seeds, so that each keeps its index.
const PIECES: [&str; 78] = [
    "fn ",
    "{",
    "}",
    "\n",
    "\"",
    "//",
    " ",
    "x",
    "Q",
    "日本",
    "# ",
    "*",
    "`",
    "[a]",
    " = ",
    "1",
    "é",
    "```",
    "rust",
    "toml\n",
    "let long_name = \"a string of some length to cross a chunk of the rope\"; // 日本語の文\n",
    "go\n",
    "func ",
    "tsx\n",
    "<a>",
    "${",
    "<script>",
    "</script>",
    "<style>",
    " type=\"importmap\"",
    "- ",
    ": ",
    "html\n",
    "template<",
    "#if X\n",
    "R\"(",
    "::",
    "cpp\n",
    "#{",
    "<<~A ",
    "\nA\n",
    "end\n",
    "ruby\n",
    "$(",
    "<<A\n",
    "A\n",
    "bash\n",
    "'''",
    "'$x ${",
    "a<b>",
    "/*",
    "dart\n",
    "#\"",
    "\\(",
    "\\#(",
    "#if ",
    "swift\n",
    "f'{",
    ":\n    ",
    "\\\n",
    "python\n",
    "RUN ",
    "<<A\n",
    "\nA\n",
    "# b\n",
    "FROM a\n",
    "a: ",
    "\n\t",
    "$(shell ",
    "$(",
    "ifdef A\n",
    "make\n",
    "\"\"\"",
    "@A(",
    "java\n",
    "\"${",
    "`",
    "kotlin\n",
];

/// One edit as drawn: where it starts, as a fraction of the text in ten-thousandths, how many
/// bytes it replaces, and the pieces of its new text.
pub(super) type Drawn = (u32, usize, Vec<usize>);

/// Texts of a few kilobytes, so that the rope's chunks of 1008 bytes split them.
pub(super) const SEEDS: [(Language, &str, usize); 36] = [
    (
        Language::Rust,
        "fn main() {\n    let s = \"日本\"; // note\n    if s.is_empty() { return; }\n}\n",
        40,
    ),
    (
        Language::Markdown,
        "# Title\n\n- item *one* and `code`\n\n```rust\nx\n```\n\n> quote\n",
        50,
    ),
    (
        Language::Markdown,
        "- item\n\n  ```rust\n  fn f() { /* c */ }\n  ```\n\n~~~toml\na = \"s\" # c\n~~~\n> ```rs\n> x\n",
        40,
    ),
    (
        Language::Toml,
        "[package]\nname = \"oso\" # é\n[[bin]]\nlist = [1, 2]\n",
        60,
    ),
    (
        Language::Go,
        "func (p *P) F(s string) int {\n\tr := `日本` // note\n\treturn len(s) + 'x'\n}\n",
        40,
    ),
    (
        Language::Markdown,
        "Text.\n\n```go\nfunc f() { /* c */ }\n```\n\n- item\n\n  ```golang\n  var s = `x`\n  ```\n",
        40,
    ),
    (
        Language::JavaScript,
        "const App = () => <div className=\"a\">{`日本 ${n}`}</div>; // note\nApp(1);\n",
        40,
    ),
    (
        Language::TypeScript,
        "interface P<T> { x: T }\nconst f = (p: P<number>): string => `${p.x}`; // 日本\n",
        40,
    ),
    (
        Language::Tsx,
        "export const C = ({ t }: { t: string }) => <p a={t}>日本 {t}</p>; /* c */\n",
        40,
    ),
    (
        Language::Html,
        "<p class=\"a\">日本 &amp; x</p><!-- c -->\n<script>let s = `x`; // c\n</script>\n<style>p { color: red; } /* c */</style>\n",
        30,
    ),
    (
        Language::Css,
        "@media (min-width: 1px) {\n  a:hover, .x > #y::before { --c: #fff; color: var(--c) !important; } /* 日本 */\n}\n",
        30,
    ),
    (
        Language::Json,
        "{\n  // c\n  \"a\": [1, -2.5e3, true, null, \"日本\\n\"],\n  \"b\": {\"c\": false}\n}\n",
        40,
    ),
    (
        Language::Yaml,
        "# c\nkey: 日本\nlist:\n  - 1\n  - {x: \"y\", z: [a, b]}\nanchor: &a !!str s\nblock: |\n  text\n",
        40,
    ),
    (
        Language::Markdown,
        "Text.\n\n```html\n<p a=\"b\">x</p><script>f()</script>\n```\n\n```yaml\nk: v\n```\n\n```json\n{\"a\": 1}\n```\n",
        30,
    ),
    (
        Language::C,
        "#include <stdio.h>\n#define N 2 /* 日本 */\nstatic int f(struct p *q) { return q->x + 'c'; } // c\n",
        40,
    ),
    (
        Language::Cpp,
        "template <class T> struct A : B<T> { auto f() const -> T { return R\"x(日本)x\"; } }; // c\n",
        40,
    ),
    (
        Language::Markdown,
        "Text.\n\n```c\nint x = 1; /* c */\n```\n\n```cpp\nnamespace n { auto s = R\"(y)\"; }\n```\n",
        40,
    ),
    (
        Language::Ruby,
        "class C < B # 日本\n  def f(x) = \"a #{x.y(1)} b\" + <<~A + %w[c d].join\n    t #{:s}\n  A\n  @v ||= {k: /r/}\nend\n",
        40,
    ),
    (
        Language::Markdown,
        "Text.\n\n```ruby\ndef f = \"#{1}\"\n```\n\n- item\n\n  ```rb\n  x = <<~A\n    y\n  A\n  ```\n",
        40,
    ),
    (
        Language::Bash,
        "f() {\n  local s=\"日本 $(date +%s) ${x:-y}\" # note\n  cat <<E\n$s\nE\n  case $1 in a) :;; esac\n}\n",
        40,
    ),
    (
        Language::Markdown,
        "Text.\n\n```sh\necho \"$(ls)\" <<'E'\nraw\nE\n```\n\n```zsh\nexport A=1\n```\n",
        30,
    ),
    (
        Language::Elisp,
        ";;; 日本\n(defun f (x &optional y)\n  \"Doc.\"\n  (when-let ((z ?a)) `(,x ,@y #'car [1 2.5] :k)))\n",
        40,
    ),
    (
        Language::Lua,
        "--[==[ 日本 ]] ]==]\nlocal function f(a, ...)\n  return [[s]] .. 'q' .. a:b{c = 1} -- x\nend\n",
        40,
    ),
    (
        Language::Markdown,
        "Text.\n\n```emacs-lisp\n(setq a \"(\") ; c\n```\n\n```lua\nlocal s = [[\n]] -- c\n```\n",
        30,
    ),
    (
        Language::Dart,
        "@a\nclass C<T> extends B {\n  const C(this.x, {super.key}) : y = 1;\n  T f(int n) => g<T>('日本 $n ${x[1]}', k: r'\\'); /* c /* d */ */\n}\n",
        30,
    ),
    (
        Language::Markdown,
        "Text.\n\n```dart\nvar s = '''a\n$b'''; // c\n```\n\n- item\n\n  ```dart\n  f(a<b>(c));\n  ```\n",
        30,
    ),
    (
        Language::Swift,
        "@A(1)\nfinal class C<T: P>: B {\n  @S private var x: Int? = 1\n  func f(_ n: Int) async throws -> T { g(\"日本 \\(n) \\(x[1])\", k: #\"\\n\\#(n)\"#) /* c /* d */ */ }\n}\n#if DEBUG\nlet s = \"\"\"\n  a\n  \"\"\"\n#endif\n",
        25,
    ),
    (
        Language::Markdown,
        "Text.\n\n```swift\nlet s = \"\"\"\n  a \\(b)\n  \"\"\" // c\n```\n\n- item\n\n  ```swift\n  f { $0 }\n  ```\n",
        30,
    ),
    (
        Language::Python,
        "@a.b(1)\nasync def f(x: int = 1, *y) -> A[b]:\n    \"\"\"日本\n    c \"\"\"\n    if x:\n        return f\"{x!r:>{y}} \\n\" + \\\n            g(k=[1,\n  2])\n# d\n    # e\nclass C(B): pass\n",
        30,
    ),
    (
        Language::Markdown,
        "Text.\n\n```python\ns = \"\"\"a\nb\"\"\"  # c\n```\n\n- item\n\n  ```py\n  if a:\n      f(b)\n  ```\n",
        30,
    ),
    (
        Language::Dockerfile,
        "FROM a:$B AS c\nRUN make 日本 \\\n  # d\n\n  && if e; then f \"g\"; fi\nRUN <<H\nset -e\nH\nRUN cat <<I > j\nk $l\nI\nCOPY --from=c m n\nCMD [\"o\"]\n",
        30,
    ),
    (
        Language::Markdown,
        "Text.\n\n```dockerfile\nFROM a\nRUN b \\\n  c\n```\n\n- item\n\n  ```docker\n  ENV D=\"e\"\n  ```\n",
        30,
    ),
    (
        Language::Make,
        "A := $(shell ls 日本 | $(B)) # c\nifdef A\n.PHONY: d\nd: e.o $(F) | g\n\t@if [ $$x ]; then \\\n\t  $(CC) -o $@ \"$(A:.c=.o)\"; fi\n\n\t-rm $< # h\nelse\ndefine i\n\techo $(1)\nendef\nendif\n%.o: %.c\n\t$(call i,x)",
        30,
    ),
    (
        Language::Markdown,
        "Text.\n\n```make\na: b\n\tc $(D)\n```\n\n- item\n\n  ```makefile\n  E = f\n  ```\n",
        30,
    ),
    (
        Language::Just,
        "set a := `b 日本 | c`\n[d]\ne f='g' +h: (i j) && k\n    @if [ $x ]; then \\\n      {{ l }} -o \"{{m / 'n'}}\"; fi\n\n    -rm o\np:\n    #!/usr/bin/env python3\n    def q():\n        return {{r}}\n\ns := if t == u { v } else { f'w{{x}}' }\n",
        30,
    ),
    (
        Language::Markdown,
        "Text.\n\n```just\na: b\n    c {{d}}\n```\n\n- item\n\n  ```justfile\n  e := 'f'\n  ```\n",
        30,
    ),
];

/// A batch drawn as fractions, made into splices of `text`: ascending, apart, and on character
/// boundaries, as the editor's are.
pub(super) fn splices_of(text: &str, drawn: &[Drawn]) -> Vec<(Splice, String)> {
    let floor = |mut at: usize| {
        at = at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let mut starts: Vec<(usize, usize, String)> = drawn
        .iter()
        .map(|(at, old_len, pieces)| {
            let start = floor(text.len() * *at as usize / 10_000);
            let new = pieces.iter().map(|&i| PIECES[i]).collect();
            (start, *old_len, new)
        })
        .collect();
    starts.sort_by_key(|(start, ..)| *start);
    let mut out = Vec::new();
    let mut end = 0;
    for (start, old_len, new) in starts {
        let start = start.max(end);
        let old_end = floor(start + old_len).max(start);
        out.push((
            Splice {
                start,
                old_len: old_end - start,
                new_len: new.len(),
            },
            new,
        ));
        end = old_end;
    }
    out
}

pub(super) fn batches() -> impl Strategy<Value = Vec<Vec<Drawn>>> {
    let edit = (
        0u32..=10_000,
        0usize..80,
        prop::collection::vec(0..PIECES.len(), 0..6),
    );
    prop::collection::vec(prop::collection::vec(edit, 1..5), 1..6)
}

/// The same history as a document's, parsed from one contiguous string.
struct Contiguous {
    tail: &'static str,
    parser: Parser,
    tree: Tree,
}

impl Contiguous {
    fn new(language: Language, text: &str) -> Self {
        let mut parser = Parser::new();
        parser.set_language(&language.grammar().unwrap()).unwrap();
        let tail = language.tail();
        let tree = parser.parse(format!("{text}{tail}"), None).unwrap();
        Self { tail, parser, tree }
    }

    fn follow(&mut self, before: &Rope, after: &Rope, splices: &[Splice]) {
        for edit in input_edits(before, after, splices).unwrap() {
            self.tree.edit(&edit);
        }
        self.tree = self
            .parser
            .parse(format!("{after}{}", self.tail), Some(&self.tree))
            .unwrap();
    }
}

/// Compares a document's tree with a fresh parse of its text, where neither holds an error.
fn matches_fresh_where_clean(
    language: Language,
    tree: &Tree,
    text: &Rope,
) -> Result<(), TestCaseError> {
    let fresh = parsed(language, &text.to_string());
    let fresh = fresh.tree().unwrap();
    if !tree.root_node().has_error() && !fresh.root_node().has_error() {
        prop_assert_eq!(nodes(tree), nodes(fresh));
    }
    Ok(())
}

proptest! {
    #![proptest_config(cases(48))]

    /// Parsed after each batch, a document has the tree of the same history fed one string.
    #[test]
    fn a_document_parses_as_its_history_does(
        seed in 0..SEEDS.len(),
        batches in batches(),
    ) {
        let (language, unit, times) = SEEDS[seed];
        let mut text = Rope::from(unit.repeat(times).as_str());
        let mut document = parsed(language, &text.to_string());
        let mut contiguous = Contiguous::new(language, &text.to_string());
        for drawn in batches {
            let batch = splices_of(&text.to_string(), &drawn);
            let after = apply(&text, &batch);
            let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&splices, &after);
            contiguous.follow(&text, &after, &splices);
            prop_assert_eq!(document.parse(LONG, wall), Parsed::Done);
            prop_assert_eq!(nodes(document.tree().unwrap()), nodes(&contiguous.tree));
            text = after;
        }
        matches_fresh_where_clean(language, document.tree().unwrap(), &text)?;
    }

    /// Edits that come while a parse is stopped part way wait, and the tree it ends with is for
    /// the newest text.
    #[test]
    fn edits_during_a_stopped_parse_end_in_the_newest_text(
        seed in 0..SEEDS.len(),
        batches in batches(),
        stops in prop::collection::vec(any::<bool>(), 6),
    ) {
        let (language, unit, times) = SEEDS[seed];
        let mut text = Rope::from(unit.repeat(times).as_str());
        let mut document = Document::new(language, text.clone());
        for (drawn, stop) in batches.iter().zip(stops) {
            if stop {
                // 5 µs stops a parse of these texts part way (50 times in 50 when measured);
                // finishing early changes nothing here.
                let stopped = document.parse(Duration::from_micros(5), wall);
                prop_assert!(matches!(stopped, Parsed::Paused | Parsed::Done), "{stopped:?}");
            }
            let batch = splices_of(&text.to_string(), drawn);
            let after = apply(&text, &batch);
            let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&splices, &after);
            text = after;
        }
        prop_assert_eq!(document.parse(LONG, wall), Parsed::Done);
        let tree = document.tree().unwrap();
        // A tree ends where the text its parser reads does, but YAML's may end before it at an error (ADR 0157).
        let (end, root) = (tree.root_node().end_byte(), tree.root_node());
        if language == Language::Yaml && root.has_error() {
            prop_assert!(end <= text.len(), "{end} of {}", text.len());
        } else {
            prop_assert_eq!(end, text.len() + language.tail().len());
        }
        matches_fresh_where_clean(language, tree, &text)?;
    }
}
