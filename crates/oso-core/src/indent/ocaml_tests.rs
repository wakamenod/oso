//! Tests of OCaml's indentation rules (ADR 0378): text as `ocamlformat` writes it reindents to itself, and
//! so does the same text with its indentation taken away; and where a new line goes.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use super::pass::{Lexer, fallback, measure};
use super::{Answer, Budget, LINE_COST, LINE_LOOKBACK, Line, Settings, Style, ocaml};
use crate::display_map::TabWidth;
use crate::indent::ocaml::Ocaml;
use crate::rope::Rope;
use crate::test_time::costs_its_length;

fn two() -> Settings {
    Settings::new(2, Style::Spaces, 8).unwrap()
}

/// The answer for every line of `text`, asked in one pass.
fn answers(settings: Settings, text: &str) -> Vec<Answer> {
    let rope = Rope::from(text);
    let lines: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
    let mut budget = Budget::with_limit(rope.len() + lines.len() * LINE_COST + LINE_LOOKBACK);
    let answers = ocaml(&rope, settings, &lines, &mut budget);
    assert!(!budget.is_spent(), "the budget ran out");
    answers
}

/// `text` with each line indented as the rules answer, in one pass as `indent-region` does.
fn reindent(settings: Settings, text: &str) -> String {
    text.split('\n')
        .zip(answers(settings, text))
        .map(|(line, answer)| match answer {
            Answer::Column(column) if !measure(line, TabWidth::default()).blank => {
                " ".repeat(column) + line.trim_start_matches([' ', '\t'])
            }
            _ => line.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `text` with the indentation of each line the rules answer a column for taken away.
fn flattened(text: &str) -> String {
    text.split('\n')
        .zip(answers(two(), text))
        .map(|(line, answer)| match answer {
            Answer::Column(_) => line.trim_start_matches([' ', '\t']),
            Answer::Keep => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Asserts that `text` reindents to itself.
#[track_caller]
fn kept(text: &str) {
    assert_eq!(reindent(two(), text), text);
}

/// Asserts that `text` reindents to itself, and so does it flattened.
#[track_caller]
fn fixed(text: &str) {
    kept(text);
    assert_eq!(reindent(two(), &flattened(text)), text, "flattened");
}

/// The columns of new lines at each `¦` of `marked`, which the text holds without them.
#[track_caller]
fn new_lines(marked: &str) -> Vec<usize> {
    let text = marked.replace('¦', "");
    let mark = '¦'.len_utf8();
    let marks = marked.match_indices('¦').enumerate();
    let lines: Vec<_> = marks.map(|(n, (at, _))| Line::New(at - n * mark)).collect();
    let rope = Rope::from(text.as_str());
    ocaml(&rope, two(), &lines, &mut Budget::new())
        .into_iter()
        .map(|answer| match answer {
            Answer::Column(column) => column,
            Answer::Keep => panic!("{marked:?} keeps a line"),
        })
        .collect()
}

#[test]
fn items_modules_and_types() {
    fixed(
        "\
open Base

module Shore = struct
  type t =
    { name : string
    ; mutable depth : int
    ; tides : (int * int) list
    }

  type kind =
    | Sand
    | Rock of int
    | Reef of
        { fish : int
        ; coral : string
        }

  exception Dry of string

  let empty = { name = \"\"; depth = 0; tides = [] }
end

module type Sea = sig
  type t

  val depth : t -> int

  val name
    :  t
    -> string
end

module Make (M : Sea) = struct
  include M

  let twice t = 2 * depth t
end

let rec even n =
  n = 0 || odd (n - 1)

and odd n =
  n <> 0 && even (n - 1)
;;

let () = print_endline \"done\"
",
    );
}

#[test]
fn matches_and_functions() {
    // Flattened, nothing tells that the arms' bodies were one level in.
    kept(
        "\
let rec up = function
  | [] -> 0
  | x :: rest ->
    let tail = up rest in
    x + tail
  | exception Not_found
    when true ->
    1

let wave x y =
  match x with
  | Some z when z > y ->
    print_endline \"up\";
    z
  | Some _ ->
    (match y with
     | 0 -> 1
     | _ -> 2)
  | None ->
    try find y with
    | Not_found -> 0

let run list =
  List.iter list ~f:(fun x ->
    print_int x;
    print_newline ());
  List.map list ~f:(function
    | 0 -> 1
    | n -> n)

let chain x =
  x
  >>= fun y ->
  y
  |> List.map ~f:(fun z ->
    z + 1)
  |> List.length
",
    );
}

#[test]
fn conditions_loops_and_blocks() {
    fixed(
        "\
let f a b =
  let c =
    if a then
      1
    else if b then
      2
    else
      3
  in
  let d = c
  and e = 4 in
  if d > e then begin
    print_int d;
    print_int e
  end;
  for i = 0 to 9 do
    print_int i
  done;
  while !go do
    step ()
  done;
  if a then
    1
  else (
    print_int 1;
    2
  )
",
    );
}

/// The first arm or constructor may have no bar: it leaves the place for one.
#[test]
fn a_first_arm_or_constructor_may_have_no_bar() {
    fixed(
        "\
type kind =
    Sand
  | Rock of int

type path = Shore.t

type size = Shore.size =
    Small
  | Big

let f x =
  match x with
    0 -> 1
  | _ -> 2

let g = function
    0 -> 1
  | _ -> 2

let h x =
  if x then 0
  else match x with
  | 0 -> 1
  | _ -> 2
",
    );
    fixed("type alias =\n  Shore.t\n");
}

#[test]
fn a_type_before_the_equals_moves_no_body() {
    fixed(
        "\
module Make (S : Sea) : Deep with type key = S.t = struct
  let x = 1
end

let f
  : type a.
    a
    -> a
  =
  fun x ->
  g x
",
    );
}

#[test]
fn an_early_way_out_keeps_the_column() {
    fixed("let f x =\n  if x < 0 then 0 else\n  let y = x + 1 in\n  y\n");
}

/// An arm's body is two levels in from its `|`, and one where the arms before it are.
#[test]
fn an_arms_body_follows_the_arms_before_it() {
    let four = "let f x =\n  match x with\n  | 0 ->\n      1\n  | _ ->\n      2\n";
    let two_in = "let f x =\n  match x with\n  | 0 ->\n    1\n  | _ ->\n    2\n";
    kept(four);
    kept(two_in);
    // A `match` with no body on a line of its own yet.
    assert_eq!(new_lines("let f x =\n  match x with\n  | 0 ->¦"), [6]);
    assert_eq!(
        new_lines("let f x =\n  match x with\n  | 0 ->\n    1\n  | _ ->¦"),
        [4]
    );
    // The one around says nothing, nor does one that ended.
    let nested = "let f x =\n  match x with\n  | 0 ->\n    (match y with\n     | 1 ->¦";
    assert_eq!(new_lines(nested), [9]);
    // Moved with what is around it, it keeps its shape.
    let moved = "module M = struct\nlet f x =\n  match x with\n  | 0 ->\n    1\nend\n";
    let right = "module M = struct\n  let f x =\n    match x with\n    | 0 ->\n      1\nend\n";
    assert_eq!(reindent(two(), moved), right);
}

#[test]
fn a_new_line_goes_where_the_rules_say() {
    let cases: &[(&str, &[usize])] = &[
        ("let f x =¦", &[2]),
        ("let f x =\n  g x¦", &[2]),
        ("let f x =\n  let y = 1 in¦", &[2]),
        ("let f x =\n  let y =¦", &[4]),
        ("let f x =\n  g x;¦", &[2]),
        ("let x = [¦", &[2]),
        ("let x = f (¦", &[2]),
        ("let x =\n  { a = 1¦", &[2]),
        ("module M = struct¦\nend", &[2]),
        ("module M = struct\n  let x = 1¦", &[2]),
        ("module M : sig¦\nend", &[2]),
        ("let f x = match x with¦", &[2]),
        ("let f = function¦", &[2]),
        ("let f x =\n  if x then¦", &[4]),
        ("let f x =\n  if x then 1 else¦", &[2]),
        ("let f x =\n  if x then\n    1\n  else¦", &[4]),
        ("let f x =\n  begin¦", &[4]),
        ("let f x =\n  for i = 0 to 1 do¦", &[4]),
        ("let f x =\n  List.iter (fun y ->¦", &[4]),
        ("let f x =\n  g x >>= fun y ->¦", &[2]),
        ("type t =¦", &[2]),
        ("type t =\n  | A¦", &[2]),
        // With text after the cursor, by what that starts with.
        ("module M = struct\n  let x = 1¦end", &[0]),
        ("let f x =\n  match x with\n  | 0 -> 1¦| _ -> 2", &[2]),
        ("let f x =\n  let y = 1¦in y", &[2]),
        ("let x = [\n  1¦]", &[0]),
        ("", &[]),
    ];
    for (marked, expected) in cases {
        assert_eq!(new_lines(marked), *expected, "{marked:?}");
    }
}

#[test]
fn a_level_is_what_the_settings_say() {
    let text = "let f x =\n  match x with\n  | 0 ->\n      1\n  | _ -> 2\n";
    let wide = "let f x =\n    match x with\n    | 0 ->\n            1\n    | _ -> 2\n";
    let four = Settings::new(4, Style::Spaces, 8).unwrap();
    assert_eq!(reindent(four, &flattened(text)), wide);
}

#[test]
fn strings_comments_and_directives_keep_their_lines() {
    let keep = |text: &str| -> Vec<usize> {
        let answers = answers(two(), text).into_iter().enumerate();
        answers
            .filter(|(_, answer)| *answer == Answer::Keep)
            .map(|(row, _)| row)
            .collect()
    };
    assert_eq!(keep("let x = \"a\n  end\n b\"\nlet y = 1\n"), [1, 2]);
    assert_eq!(keep("let x = {|a\n  end \" (*\n |}\nlet y = 1\n"), [1, 2]);
    assert_eq!(
        keep("let x = {%sql a|\n  |} |b}\n |a}\nlet y = 1\n"),
        [1, 2]
    );
    // A comment holds comments, and strings with a comment's end in them.
    assert_eq!(
        keep("(* a (* b *)\n c \"*)\" '\"'\n d *)\nlet y = 1\n"),
        [1, 2]
    );
    assert_eq!(keep("let x =\n# 12 \"parser.mly\"\n  1\n"), [1]);
    // A character that is a quote, and a type's variable, open nothing.
    fixed("let f (x : 'a) =\n  if c = '\"' then\n    1\n  else\n    2\n");
}

#[test]
fn a_new_line_in_a_comment_goes_under_the_one_before() {
    assert_eq!(new_lines("let x = 1\n  (* one¦"), [2]);
    assert_eq!(new_lines("  (* one\n     two¦"), [5]);
}

#[test]
fn anchors_are_items_at_the_lines_start() {
    for line in ["let x = 1", "module M", "type t", "val f : int", "class c"] {
        assert!(Ocaml::is_anchor(line.as_bytes()), "{line}");
    }
    for line in ["let x = 1 in", "letter", "let'", " let x", "and y", "end"] {
        assert!(!Ocaml::is_anchor(line.as_bytes()), "{line}");
    }
}

#[test]
fn past_the_budget_a_line_follows_the_one_before() {
    let at = |marked: &str| {
        let offset = marked.find('¦').unwrap();
        let rope = Rope::from(marked.replace('¦', "").as_str());
        fallback::<Ocaml>(&rope, two(), Line::New(offset), &mut Budget::new())
    };
    assert_eq!(at("  x¦"), Answer::Column(2));
    assert_eq!(at("  let x =¦"), Answer::Column(4));
    assert_eq!(at("  if x then¦"), Answer::Column(4));
    assert_eq!(at("  | x ->¦"), Answer::Column(4));
    assert_eq!(at("  x¦end"), Answer::Column(0));
}

/// Openers past the deepest kept: the lines in them keep their indentation, and the next item is told again.
#[test]
fn more_open_than_is_kept_ends_with_the_next_item() {
    let text = format!("let x =\n  {}\n   y\nlet z =\n  1\n", "(".repeat(1000));
    let answers = answers(two(), &text);
    assert_eq!(answers[2], Answer::Keep);
    // It stands at the line's start, which is what tells it.
    assert_eq!(answers[3], Answer::Keep);
    assert_eq!(answers[4], Answer::Column(2));
}

/// Comments nested as deep as a line's reach allows, and a region of a mebibyte, stay in time.
#[test]
fn long_and_deep_text_is_read_in_time() {
    let deep = |part| {
        let comments = "(*".repeat((LINE_LOOKBACK / 2 - 8) / part);
        Rope::from((comments + "\n x").as_str())
    };
    let open = costs_its_length(Duration::from_millis(200), "deep", deep, |rope| {
        ocaml(rope, two(), &[Line::New(rope.len())], &mut Budget::new())
    });
    assert_eq!(open.len(), 1);
    let nested = "let f x =\n  match x with\n  | 0 -> (fun y -> begin y end)\n";
    let long = |part| {
        let rope = Rope::from(nested.repeat((1 << 20) / nested.len() / part).as_str());
        let rows: Vec<_> = (0..rope.line_count()).map(Line::Row).collect();
        (rope, rows)
    };
    let all = costs_its_length(Duration::from_secs(3), "long", long, |(rope, rows)| {
        ocaml(rope, two(), rows, &mut Budget::with_limit(usize::MAX))
    });
    assert_eq!(all.len(), long(1).1.len());
}
