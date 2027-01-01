//! Tests of the highlighting and the outline of HCL (ADR 0387): each piece in its face,
//! the texts nested in Markdown and Org, and edits that give what a fresh read gives.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::sum_tree::Bias;
use oso_core::syntax::Highlight::{Comment, Constant, Function, Keyword, Property, String as Str};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::super::highlight_tests::{assert_plain, assert_runs, highlighted, runs};
use super::super::line_reader::STRIDE;
use super::super::tests::{LONG, apply, cases};
use super::super::{Document, Highlighted, Parsed, wall};
use super::*;
use crate::language::Language;
use crate::queries::Queries;

const TEXT: &str = "\
# Two harbours.
resource \"aws_instance\" \"web\" {
  ami   = lookup(var.amis, \"x-${var.region}\")
  count = 2
  tags  = { Name = true }
  user_data = <<-EOT
    echo ${self.id} {
  EOT
}
locals {
  a = [for k in var.b : k]
}
";

/// The definitions: each name, and its range.
fn definitions(document: &Document) -> Vec<(String, Range<usize>)> {
    let text = document.text.to_string();
    let defuns = document.defuns().iter();
    defuns
        .map(|one| (text[one.name.clone()].to_owned(), one.range.clone()))
        .collect()
}

/// `count` blocks, each over some lines.
fn long(count: usize) -> String {
    let each = |at| {
        format!("resource \"a\" \"b{at}\" {{\n  c = \"${{d.e{at}}}\"\n  f {{ g = 1 }}\n}}\n\n")
    };
    (0..count).map(each).collect()
}

fn edit(document: &mut Document, start: usize, old_len: usize, new: &str) {
    let splice = Splice {
        start,
        old_len,
        new_len: new.len(),
    };
    let after = apply(&document.text.clone(), &[(splice, new.to_owned())]);
    document.edit(&[splice], &after);
}

fn settle(document: &mut Document) {
    assert_eq!(document.parse(LONG, wall), Parsed::Done);
    let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
}

fn assert_as_fresh(document: &Document) {
    let fresh = highlighted(Language::Terraform, &document.text.to_string());
    assert_eq!(definitions(document), definitions(&fresh));
    assert_eq!(runs(document), runs(&fresh));
}

#[test]
fn each_piece_has_its_face() {
    let document = highlighted(Language::Terraform, TEXT);
    let found = runs(&document);
    assert_runs(
        &found,
        &[
            ("# Two harbours.", Comment),
            ("resource", Keyword),
            ("\"aws_instance\"", Str),
            ("ami", Property),
            ("lookup", Function),
            ("\"x-", Str),
            ("2", Constant),
            ("true", Constant),
            ("<<-EOT", Str),
            ("    echo ", Str),
            (" {", Str),
            ("locals", Keyword),
            ("for", Keyword),
        ],
    );
    assert_plain(&found, "region");
    let names: Vec<_> = (definitions(&document).into_iter())
        .map(|one| one.0)
        .collect();
    assert_eq!(names, ["resource \"aws_instance\" \"web\"", "locals"]);
}

#[test]
fn fences_and_org_blocks_are_coloured() {
    let faces = [("locals", Keyword), ("aa", Property)];
    let document = highlighted(
        Language::Markdown,
        "# T\n\n```hcl\nlocals { aa = b }\n```\n",
    );
    assert_runs(&runs(&document), &faces);
    let document = highlighted(
        Language::Org,
        "#+begin_src terraform\nlocals { aa = b }\n#+end_src\n",
    );
    assert_runs(&runs(&document), &faces);
}

/// A key costs what it changes.
#[test]
fn an_edit_far_in_a_long_file_reads_a_little() {
    let mut document = highlighted(Language::Terraform, &long(1_000));
    assert_eq!(document.defuns().iter().count(), 1_000);
    let middle = document
        .text
        .to_string()
        .find("resource \"a\" \"b500\"")
        .unwrap();
    for (old, new) in [
        (0, "x"),
        (1, ""),
        (0, " "),
        (1, ""),
        (8, "data"),
        (4, "module"),
        (0, "a = 1\n"),
    ] {
        edit(&mut document, middle, old, new);
        assert_eq!(document.parse(LONG, wall), Parsed::Done);
        let painted: usize = document.pending.ranges().iter().map(Range::len).sum();
        assert!(painted <= 3 * STRIDE, "{painted}");
        settle(&mut document);
        assert_as_fresh(&document);
    }
}

/// What edits put in: what opens and closes a block, a string and a comment, and what ends a statement.
fn pieces() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "",
        "a",
        " ",
        "\n",
        "=",
        "{",
        "}",
        "${",
        "%{",
        "(",
        ")",
        "[",
        "/*",
        "*/",
        "//",
        "#",
        "\"",
        "\\",
        "<<E",
        "\nE\n",
        ".b",
        "data \"c\" ",
        "é",
        "\nlocals {\n  d = 1\n}\n",
        "\r\n",
        ",",
    ]);
    prop::collection::vec(piece, 0..4).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(cases(128))]

    /// After any edits, one after another or many at once, the highlights and the definitions are
    /// what a fresh read gives.
    #[test]
    fn edits_give_what_a_fresh_read_gives(
        batches in prop::collection::vec(
            (prop::collection::vec((0..14_000usize, 0..60usize, pieces()), 1..4), any::<bool>()),
            1..6,
        ),
    ) {
        let mut document = highlighted(Language::Terraform, &format!("{TEXT}{}", long(200)));
        for (mut edits, parse) in batches {
            let text = document.text.clone();
            let mut batch: Vec<(Splice, String)> = Vec::new();
            edits.sort_by_key(|(at, ..)| *at);
            for (at, old_len, new) in edits {
                let start = text.clip_offset(at.min(text.len()), Bias::Left);
                let end = text.clip_offset((start + old_len).min(text.len()), Bias::Left);
                let past = batch.last().map_or(0, |(last, _)| last.start + last.old_len + 1);
                if start >= past && start <= end {
                    let splice = Splice { start, old_len: end - start, new_len: new.len() };
                    batch.push((splice, new));
                }
            }
            let after = apply(&text, &batch);
            let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&splices, &after);
            // Some batches come before the last is read.
            if parse {
                settle(&mut document);
            }
        }
        settle(&mut document);
        let fresh = highlighted(Language::Terraform, &document.text.to_string());
        prop_assert_eq!(definitions(&document), definitions(&fresh));
        prop_assert_eq!(runs(&document), runs(&fresh));
    }
}
