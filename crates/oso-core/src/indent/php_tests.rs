//! Tests of PHP's rules (ADR 0366, step 4): PSR-12's and PER's own shapes, the HTML around the PHP,
//! what is kept, and what is being typed.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::nesting_tests::{fixed, new_line, row};
use super::{Answer, Budget, Line, Settings, php};
use crate::rope::Rope;

fn four() -> Settings {
    Settings::default()
}

#[test]
fn a_class_as_the_standard_writes_it() {
    fixed(
        php,
        four(),
        r#"<?php

declare(strict_types=1);

namespace Shop\Order;

use Shop\{
    Cart,
    Item as Thing,
};

/**
 * An order.
 */
#[Entity]
#[Table(
    name: 'orders',
)]
final class Order extends Base implements
    \ArrayAccess,
    \Countable
{
    use Named {
        name as title;
    }

    private const KINDS = [
        'a' => 1,
        'b' => ['c', 'd'],
    ];

    public string $label {
        get => $this->label;
    }

    public function __construct(
        #[Id] private readonly int $id,
        private array $items = [],
    ) {
    }

    abstract protected function total(): int;

    public static function make(int $id): static
    {
        // A `}` in a comment
        return new static($id);
    }
}

enum Suit: string
{
    case Hearts = 'H';
    case Spades = 'S';
}
"#,
    );
}

#[test]
fn control_structures() {
    fixed(
        php,
        four(),
        r"<?php
if (
    $a
    && ($b || $c)
    && (
        $d
        || $e
    )
) {
    go();
} elseif ($f) {
    go();
} else {
    go();
}
if ($a
    && $b) {
    go();
}
switch ($a) {
    // First
    case 0:
        echo 'a';
        break;
    case 1:
    default:
        go(
            1,
            2
        );
}
foreach ($a as $b)
    go();
if ($a)
    go();
else
    stop();
while (true):
    if ($a):
        go();
    else:
        stop();
    endif;
endwhile;
try {
    go();
} catch (A | B $e) {
    stop();
} finally {
    end();
}
do {
    go();
} while ($a);
{
    go();
}
go();
",
    );
}

#[test]
fn expressions_over_several_lines() {
    fixed(
        php,
        four(),
        r"<?php
$a = $b
    ? 'c'
    : 'd';
$name = $order
    ->items()
    ->map(function (Item $item) use ($a) {
        $x = 1;
        return $item->name;
    })
    ->filter(fn ($name) => $name !== '')
    ->all();
$e = match (true) {
    1, 2 => go(),
    default => stop(
        3,
    ),
};
$f = function (
    $g,
    $h,
) use (
    $i,
) {
    go();
};
$j = 'k'
    . 'l'
    . go([
        'm' => 1,
    ]);
static::make([
    'n' => 2,
])->each(function () {
    go();
});
return $a
    && $b;
",
    );
}

/// The code goes by the line of its `<?php`, what is open stays open over the HTML, whose lines are kept.
#[test]
fn html_around_the_php() {
    fixed(
        php,
        four(),
        r#"<?xml version="1.0"?>
<ul class="<?= $class ?>">
  <?php foreach ($items as $item): ?>
      <li><?= $item ?></li>
  <?php endforeach; ?>
  <?php
  $a = [
      1,
  ];
  if ($a) {
      go();
      ?>
<p>
      <?php
  }
  ?>
</ul>
<script>
  function f() {
  if (a) {
}
</script>
<?php
function g()
{
    ?>
  <b>
    <?php
    go();
}
g(); // until ?>
   text }
"#,
    );
    let html = "<p>\n<?php } ?>\n   if (a) {\nb\n";
    for at in [2, 3] {
        assert_eq!(row(php, four(), html, at), Answer::Keep);
    }
    // A script's lines after one that could be PHP's are kept, asked about alone.
    let script = "<script>\nfunction f() {\n  a\n}\n     b\nclassic\n</script>";
    assert_eq!(row(php, four(), script, 4), Answer::Keep);
}

#[test]
fn strings_and_heredocs_are_kept() {
    let text =
        "<?php\nif ($a) {\n$b = <<<EOT\n  x {\n   {$c['}']}\n  EOT;\n$d = 'e\n (\nf';\ng();\n}\n";
    let column = Answer::Column;
    let keep = Answer::Keep;
    for (at, answer) in [
        (2, column(4)),
        (3, keep),
        (4, keep),
        (5, keep),
        (6, column(4)),
        (7, keep),
        (8, keep),
        (9, column(4)),
        (10, column(0)),
    ] {
        assert_eq!(row(php, four(), text, at), answer, "row {at}");
    }
}

#[test]
fn a_new_line_where_code_is_being_typed() {
    for (text, column) in [
        ("<?php", 0),
        ("  <?php", 2),
        ("<?php\nfunction a()\n{", 4),
        ("<?php\nif ($a) {", 4),
        ("<?php\nif ($a)", 4),
        ("<?php\nif ($a):", 4),
        ("<?php\n$a = [", 4),
        ("<?php\n$a =", 4),
        ("<?php\n$a->b()", 4),
        ("<?php\n$a->b();", 0),
        ("<?php\nswitch ($a) {\n    case 1:", 8),
        ("<?php\n/**", 0),
        ("<p>\n   <b>", 3),
    ] {
        assert_eq!(
            new_line(php, four(), text, text.len()),
            Answer::Column(column),
            "{text:?}"
        );
    }
    // What is left open in a function moves nothing after it.
    let open = "<?php\nfunction a()\n{\n    go(\n}\n\nfunction b()\n{\n    go();\n}\n";
    assert_eq!(row(php, four(), open, 4), Answer::Column(0));
    assert_eq!(row(php, four(), open, 8), Answer::Column(4));
}

/// Past the 64 KiB looked back, a class or a function at the edge says where the code is.
#[test]
fn a_function_far_from_the_tag_is_code() {
    let filler = "// a comment\n".repeat(8_000);
    let text = format!("<?php\n{filler}function a($b)\n{{\nc();\n");
    let rows = text.lines().count();
    assert_eq!(row(php, four(), &text, rows - 1), Answer::Column(4));
}

/// Each line costs its length, whatever is open before it and however many blanks end it.
#[test]
fn crafted_lines_stay_cheap() {
    let (deep, parens) = ("{".repeat(300), "(".repeat(250));
    let blanks = " ".repeat(30_000);
    for piece in [
        "<?php ?>",
        "<?php { ?>",
        "<?php } ?>",
        "<?php if(1): ?>",
        "<?php ",
        "<?xml ",
        "{$",
        "<<<",
        "<<<A",
        "<<<'",
        "\"{$a[\"",
        "#[",
        "else ",
        "a ",
        "( ",
        "}",
    ] {
        for (open, end) in [
            (&deep, ""),
            (&parens, ""),
            (&String::new(), blanks.as_str()),
        ] {
            let text = format!(
                "<?php {open}\n{}{end}\n",
                piece.repeat(30_000 / piece.len())
            );
            let rope = Rope::from(text.as_str());
            let started = Instant::now();
            let answers = php(&rope, four(), &[Line::New(text.len())], &mut Budget::new());
            let took = started.elapsed();
            assert_eq!(answers.len(), 1);
            // Linear, a few milliseconds in a debug build.
            assert!(took < Duration::from_millis(250), "{piece:?}: {took:?}");
        }
    }
}

const PIECES: [&str; 32] = [
    "\n", "\n", "\n  ", "<?php", "<?php\n", "<?=", "?>", "{", "}", "(", ")", "[", "]", ";", ",",
    ":", "\"", "'", "<<<A\n", "A", "{$", "/*", "*/", "//", "#[", "if (", "else", "endif",
    "switch (", "case ", "->", "\u{e9}",
];

proptest! {
    /// Every line gets an answer, whatever is cut short.
    #[test]
    fn cut_files_never_panic(pieces in prop::collection::vec(prop::sample::select(&PIECES[..]), 0..60)) {
        let text = format!("<?php\n{}", pieces.concat());
        let rope = Rope::from(text.as_str());
        let rows: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
        prop_assert_eq!(php(&rope, four(), &rows, &mut Budget::new()).len(), rows.len());
        let ends: Vec<_> = (0..rope.line_count()).map(|row| Line::New(rope.line_end(row))).collect();
        prop_assert_eq!(php(&rope, four(), &ends, &mut Budget::new()).len(), ends.len());
    }
}
