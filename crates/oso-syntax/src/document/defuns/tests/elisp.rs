//! Tests of the defuns Emacs Lisp's definitions query finds (ADR 0228).
//!
//! Must not depend on: the worker; these call a document directly.

use super::{Constant, Function, Macro, Type, Variable, defuns, highlighted, named, of};
use crate::language::Language;

/// Emacs Lisp's definitions at the top level, functions, macros and variables, by the grammar's
/// forms and by the common definers; a form inside another, and a call, is none (ADR 0228).
#[test]
fn emacs_lisp_definitions() {
    let text = ";;; init.el\n\
                (defvar my-count 0)\n\
                (defconst my-max 9)\n\
                (defcustom my-name \"x\" \"Doc.\" :type 'string)\n\
                (defvar-local my-own nil)\n\
                (defvar-keymap my-map)\n\
                (defface my-face '((t)) \"Doc.\")\n\
                (defgroup my-group nil \"Doc.\")\n\
                (defun my/greet (name)\n  (defvar inner)\n  (message name))\n\
                (defmacro my-with (x) x)\n\
                (cl-defun keyed (&key a) a)\n\
                (define-minor-mode my-mode \"Doc.\")\n\
                (cl-defstruct point x y)\n\
                (use-package vertico :ensure t)\n\
                (setq a 1)\n";
    let document = highlighted(Language::Elisp, text);
    assert_eq!(
        named(&document),
        of(&[
            (Variable, "my-count"),
            (Constant, "my-max"),
            (Variable, "my-name"),
            (Variable, "my-own"),
            (Variable, "my-map"),
            (Constant, "my-face"),
            (Constant, "my-group"),
            (Function, "my/greet"),
            (Macro, "my-with"),
            (Function, "keyed"),
            (Function, "my-mode"),
            (Type, "point"),
        ])
    );
    let (_, _, head) = &defuns(&document)[7];
    assert!(head.starts_with("(defun my/gr"), "{head:?}");
}
