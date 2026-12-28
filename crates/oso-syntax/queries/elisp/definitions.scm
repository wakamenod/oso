; oso's definitions query for Emacs Lisp (ADR 0190, step 7; ADR 0228): the defuns C-M-a,
; C-M-e and imenu go by.
;
; Written from the tags query of tree-sitter-elisp 1.7.2
; (https://github.com/Wilfred/tree-sitter-elisp), MIT, Copyright (c) 2021 Wilfred Hughes, with
; variables and the common definers of other names added: a top-level form that defines
; something is captured whole, as @definition.<kind>, and its name as @name. Only forms at the
; top level are defuns, as in Emacs.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).
;
; `@top` keeps a match only where its node stands directly in the file. A pattern that starts at the
; file itself would look at every node there again for each piece (ADR 0111).

(function_definition
  name: (symbol) @name) @definition.function @top

(macro_definition
  name: (symbol) @name) @definition.macro @top

(special_form
  "defvar"
  .
  (symbol) @name) @definition.variable @top

(special_form
  "defconst"
  .
  (symbol) @name) @definition.constant @top

(list
  .
  (symbol) @_definer
  .
  (symbol) @name
  (#any-of? @_definer
    "cl-defun" "cl-defgeneric" "cl-defmethod" "cl-defsubst" "define-inline" "defun*"
    "define-minor-mode" "define-derived-mode" "define-globalized-minor-mode")) @definition.function @top

(list
  .
  (symbol) @_definer
  .
  (symbol) @name
  (#any-of? @_definer "cl-defmacro" "defmacro*")) @definition.macro @top

(list
  .
  (symbol) @_definer
  .
  (symbol) @name
  (#any-of? @_definer "defcustom" "defvar-local" "defvar-keymap")) @definition.variable @top

(list
  .
  (symbol) @_definer
  .
  (symbol) @name
  (#any-of? @_definer "defface" "defgroup")) @definition.constant @top

(list
  .
  (symbol) @_definer
  .
  (symbol) @name
  (#eq? @_definer "cl-defstruct")) @definition.type @top
