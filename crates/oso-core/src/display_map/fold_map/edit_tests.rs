//! Tests of how a fold follows an edit by its kind (ADR 0229, 4), against what Emacs's
//! overlays do.
//!
//! Must not depend on: the editor or windows.

use super::EditKind;
use super::tests::Doc;

/// A replacement keeps a fold over the text that replaced its own, as Emacs's `replace-match`
/// does (Emacs 32, `emacs -Q --batch`: an overlay over `DE_` in `AB_x_CDE_FGH_IJ`, with the
/// insertion types of a fold).
#[test]
fn a_replacement_moves_a_fold_as_emacss_replace_match() {
    let cases = [
        ("all of it", 6..9, "Z", Some(6..7)),
        ("all of it, longer", 6..9, "WXYZ", Some(6..10)),
        ("inside it", 7..8, "ZZ", Some(6..10)),
        ("from its start", 6..8, "Z", Some(6..8)),
        ("to its end", 7..9, "Z", Some(6..8)),
        ("across its start", 5..7, "Z", Some(5..8)),
        ("across its end", 8..10, "Z", Some(6..8)),
        ("around it", 5..10, "Z", None),
        ("an empty match at its start", 6..6, "Z", Some(7..10)),
        ("an empty match at its end", 9..9, "Z", Some(6..9)),
        ("an empty match inside it", 7..7, "Z", Some(6..10)),
        ("all of it, with nothing", 6..9, "", None),
    ];
    for (what, range, with, after) in cases {
        let mut doc = Doc::new("AB_x_CDE_FGH_IJ");
        assert!(doc.map.fold(6..9, "~"));
        doc.replace_as(range, with, EditKind::Replaced);
        assert_eq!(doc.folds().first().cloned(), after, "{what}");
    }
}

/// A deletion and then an insertion, as typing over a region or an undo makes, moves a fold
/// as Emacs's primitives do: what replaces its edge or all of it shows.
#[test]
fn a_splice_moves_a_fold_as_a_deletion_and_an_insertion() {
    let cases = [
        ("all of it", 6..9, "Z", None),
        ("from its start", 6..8, "Z", Some(7..8)),
        ("to its end", 7..9, "Z", Some(6..7)),
        ("across its start", 5..7, "Z", Some(6..8)),
    ];
    for (what, range, with, after) in cases {
        let mut doc = Doc::new("AB_x_CDE_FGH_IJ");
        assert!(doc.map.fold(6..9, "~"));
        doc.replace_as(range, with, EditKind::Spliced);
        assert_eq!(doc.folds().first().cloned(), after, "{what}");
    }
}
