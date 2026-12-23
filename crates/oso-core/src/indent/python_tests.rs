//! Tests of Python's rules (ADR 0347): where a new line goes, the lines that go on with a
//! statement, that no line that starts one ever moves, the places `TAB` and `DEL` go through,
//! clauses, strings, and the answer past the budget.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::pass::{Lexer, MAX_COLUMN, fallback};
use super::python::Python;
use super::tests::{misindented, reindented};
use super::{Answer, Budget, Line, Settings, python, python_places};
use crate::rope::Rope;

/// The answer for a new line where `|` is in `marked`.
fn new_line(marked: &str) -> Answer {
    let at = marked.find('|').unwrap();
    let rope = Rope::from(marked.replacen('|', "", 1).as_str());
    python(
        &rope,
        Settings::default(),
        &[Line::New(at)],
        &mut Budget::new(),
    )[0]
}

#[track_caller]
fn goes_to(cases: &[(&str, usize)]) {
    for (text, column) in cases {
        assert_eq!(new_line(text), Answer::Column(*column), "{text}");
    }
}

/// The stops, levels and clause places of the last line of `text`.
fn places(text: &str) -> Option<(Vec<usize>, Vec<usize>, Vec<usize>)> {
    let rope = Rope::from(text);
    let row = rope.line_count() - 1;
    let found = python_places(&rope, Settings::default(), &[row], &mut Budget::new());
    let found = found.into_iter().next().unwrap()?;
    Some((found.stops, found.levels, found.clause))
}

fn stops(text: &str) -> Vec<usize> {
    places(text).unwrap().0
}

#[test]
fn a_new_line_follows_the_statement_before() {
    goes_to(&[
        ("|", 0),
        ("x = 1|", 0),
        ("def f():|", 4),
        ("def f():  # note:|", 4),
        ("async def f():|", 4),
        ("def f():\n    x = 1|", 4),
        ("def f():\n    x = 1\n\n|", 4),
        ("if a: b()|", 0),
        ("x: int = 1|", 0),
        ("x = a[1:]|", 0),
        ("x = '#:'|", 0),
        ("x = 1  # a:|", 0),
        // Out to the block around, wherever it is.
        ("def f():\n    return 1|", 0),
        ("class A:\n    def f(self):\n        pass|", 4),
        ("if a:\n  for b in c:\n        break|", 2),
        ("while a:\n    if b:\n        continue|", 4),
        ("def f():\n    raise E(\n        1,\n    )|", 0),
        ("return 1|", 0),
        // Only the statement's own first word.
        ("def f():\n    if a: return|", 4),
        ("def f():\n    returned = 1|", 4),
        ("def f():\n    pass_ = 1|", 4),
    ]);
}

#[test]
fn a_new_line_after_a_comment_follows_it_where_a_statement_could_be() {
    goes_to(&[
        ("def f():\n    x = 1\n# note|", 0),
        ("def f():\n    return\n    # note|", 4),
        ("def f():\n    # note|", 4),
        ("def f():\n# note|", 4),
        ("x = 1\n        # far in|", 0),
        ("def f():\n    # one\n    x = 1\n    y = 2|", 4),
    ]);
}

#[test]
fn lines_in_brackets_and_after_a_backslash() {
    goes_to(&[
        ("def f(|", 4),
        ("def f(\n    a,|", 4),
        ("def f(\n    a,\n|)", 0),
        ("    x = [  # note|", 8),
        ("foo(a,|", 4),
        ("foo(\"é\", b(c,|", 11),
        ("foo(bar(|", 4),
        ("foo(\n    bar(|", 8),
        ("foo(\n    bar(\n        1,\n    ),|", 4),
        ("foo(\n    1,\n)(|", 4),
        ("x = a + \\|", 4),
        ("x = a + \\\n    b + \\|", 4),
        ("x = a + \\\n    b|", 0),
        ("with a as b, \\\n    c as d:|", 4),
        ("x = \\\n\n|", 0),
        // Across a string over lines, the opener's line is the statement's.
        ("  foo(\"\"\"\na\n\"\"\", [|", 6),
    ]);
    assert_eq!(new_line("x = '''a|"), Answer::Keep);
    assert_eq!(new_line("x = 'a\\|"), Answer::Keep);
    // One a line leaves open ends with it.
    goes_to(&[("def f():\n    x = 'a|", 4)]);
}

#[test]
fn a_bracket_left_open_does_not_take_in_the_statements_below() {
    goes_to(&[
        ("class A:\n    x = foo(\n\n    def f(self):|", 8),
        ("class A:\n    x = foo(\n    return_=1,|", 8),
        ("from a \\\n    import b|", 0),
    ]);
}

/// Text as a formatter or a person writes it: no line moves, asked as `indent-region` asks.
#[test]
fn written_text_is_a_fixed_point() {
    let texts = [
        "class A(\n    B,\n    metaclass=C,\n):\n    \"\"\"Doc.\n\n  deeper\n    \"\"\"\n\n    x: dict[str, int] = {\n        \"a\": 1,\n        \"b\": [\n            2,\n        ],\n    }\n",
        "def f(\n    a,\n    *,\n    b=(1, 2),\n) -> dict[\n    str, int\n]:\n    return foo(a)(\n        b\n    )\n",
        "x = foo(a,\n        b,\n        c)\ny = [1, 2,\n     3]\n",
        "if a and \\\n    b:\n    c()\nelse:\n    d()\n",
        "v = (\n    a\n    if b\n    else c\n)\n",
        "t = (\n    'one '\n    f\"{x[\"a\"]} ( \"\n    r'\\')'\n)\nz = 1\n",
        "@d(\n    1,\n)\nasync def g():\n    async with a as b:\n        pass\n",
    ];
    for text in texts {
        assert_eq!(misindented(python, text), [], "{text}");
    }
}

#[test]
fn a_line_that_starts_a_statement_never_moves() {
    let text = "if a:\n b()\n   c()\nelse:\n      d()\n  # far\n\nfoo(\n1,\n   )\n";
    let kept = [
        None,
        None,
        None,
        None,
        None,
        None,
        // A blank line starts none.
        Some(2),
        None,
        Some(4),
        Some(0),
        Some(0),
    ];
    assert_eq!(reindented(python, text), kept);
}

#[test]
fn tab_goes_through_the_levels_the_line_could_have() {
    let class = "class A:\n    def f(self):\n        if a:\n";
    assert_eq!(stops(class), [12, 8, 4, 0]);
    assert_eq!(stops(&format!("{class}            x\n")), [12, 8, 4, 0]);
    let returned = format!("{class}            return\n");
    assert_eq!(stops(&returned), [12, 8, 4, 0]);
    assert_eq!(stops("x = 1\n"), [0]);
    assert_eq!(stops(""), [0]);
    // The levels are the text's own, not the setting's.
    assert_eq!(stops("if a:\n  if b:\n     c\n"), [5, 2, 0]);
    // One place in a bracket or after a backslash, and none in a string.
    assert_eq!(stops("if a:\n    foo(\n"), [8]);
    assert_eq!(stops("if a:\n    foo(\n        1\n)"), [4]);
    assert_eq!(stops("if a:\n    x = \\\n"), [8]);
    assert_eq!(places("x = '''\n"), None);
}

#[test]
fn del_goes_back_through_the_levels_around_too() {
    let levels = |text| places(text).unwrap().1;
    assert_eq!(levels("if a:\n    b\n"), [4, 0]);
    // From a bracket's place, back past its statement.
    assert_eq!(levels("if a:\n    foo(\n"), [8, 4, 0, 0]);
    // Whatever the line starts with.
    let clause = "if a:\n    if b:\n        c\n        else:";
    assert_eq!(levels(clause), [8, 4, 0]);
}

#[test]
fn a_clause_goes_with_the_blocks_that_take_it() {
    let cases: [(&str, &[usize]); 22] = [
        ("if a:\n    b\nelse:", &[0]),
        ("if a:\n    b\n    elif c:", &[0]),
        ("if a: b\nelse:", &[0]),
        ("if a:\n    b\nelif c:\n    d\nelse:", &[0]),
        // An `else` takes no other.
        ("if a:\n    b\nelse:\n    c\nelse:", &[]),
        ("if a:\n    b\nc\nelse:", &[]),
        // The nearest first, and `for` takes one but no `elif`.
        ("for a in b:\n    if c:\n        d\n        else:", &[4, 0]),
        ("for a in b:\n    if c:\n        d\n        elif e:", &[4]),
        (
            "async def f():\n    async for a in b:\n        c\n    else:",
            &[4],
        ),
        ("def f():\n    x\n    else:", &[]),
        ("try:\n    a\n    except E:", &[0]),
        ("try:\n    a\n    except* E:", &[0]),
        ("try:\n    a\n    else:", &[]),
        ("try:\n    a\nexcept E:\n    b\n    else:", &[0]),
        (
            "try:\n    a\nexcept E:\n    b\nelse:\n    c\n    finally:",
            &[0],
        ),
        ("if a:\n    b\nelse:\n    c\n    finally:", &[]),
        ("match a:\n    case 1:", &[4]),
        (
            "match a:\n    case 1:\n        b\n        case [2, _] if c:",
            &[4],
        ),
        ("match a:\n    case 1:\n        b\n        case(x):", &[4]),
        // Names, not keywords.
        ("match a:\n    case 1:\n        b\n    case_ = 1", &[]),
        ("match a:\n    case 1:\n        case (b)", &[]),
        ("match = 1\nelse_ = 2", &[]),
    ];
    for (text, expected) in cases {
        assert_eq!(places(text).unwrap().2, expected, "{text}");
    }
    // A new line that starts with one goes to the nearest.
    goes_to(&[("if a:\n    b; |else:", 0), ("if a:\n    b; |c", 4)]);
}

#[test]
fn only_a_whole_definition_is_an_anchor() {
    for line in [
        "def f(",
        "async def f(a):",
        "class A:",
        "class A(B):",
        "def f[T](",
    ] {
        assert!(Python::is_anchor(line.as_bytes()), "{line}");
    }
    for line in [
        "def ",
        "define(",
        "class of things: a",
        "class A",
        "def f",
        "x = 1",
    ] {
        assert!(!Python::is_anchor(line.as_bytes()), "{line}");
    }
    // So prose at the margin of a docstring far down leaves the string known.
    let prose = "class of its own\n".repeat(300);
    assert_eq!(
        new_line(&format!("def f():\n    '''\n{prose}|")),
        Answer::Keep
    );
}

#[test]
fn past_the_budget_a_new_line_goes_by_the_one_before() {
    let cases = [
        ("    if a:|", 8),
        ("    foo(|", 8),
        ("        return x|", 4),
        ("        x|", 8),
        ("        x\n        |else:", 4),
        ("        1,\n|)", 4),
    ];
    let settings = Settings::default();
    for (marked, column) in cases {
        let at = marked.find('|').unwrap();
        let rope = Rope::from(marked.replacen('|', "", 1).as_str());
        let answer = fallback::<Python>(&rope, settings, Line::New(at), &mut Budget::new());
        assert_eq!(answer, Answer::Column(column), "{marked}");
    }
    let rope = Rope::from("if a:\n    b\n");
    let spent = python_places(&rope, settings, &[2], &mut Budget::with_limit(3));
    assert_eq!(spent, [None]);
}

/// More brackets and blocks than are kept, and a column past the deepest answered.
#[test]
fn deep_nesting_is_bounded() {
    let rope = Rope::from(format!("x = {}\n", "(".repeat(300)).as_str());
    let deep = python_places(&rope, Settings::default(), &[1], &mut Budget::new());
    assert_eq!(deep, [None]);
    let blocks: String = (0..300)
        .map(|depth| format!("{}if a:\n", " ".repeat(depth)))
        .collect();
    let stops = stops(&blocks);
    assert_eq!((stops.len(), stops[0], stops[1]), (257, 303, 255));
    let far = format!("{}if a:\n", " ".repeat(MAX_COLUMN));
    assert!(places(&far).unwrap().0.iter().all(|&at| at <= MAX_COLUMN));
}
