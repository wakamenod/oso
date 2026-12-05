; oso's highlight query for Emacs Lisp (ADR 0228).
;
; Written from the highlights query of tree-sitter-elisp 1.7.2
; (https://github.com/Wilfred/tree-sitter-elisp), MIT, Copyright (c) 2021 Wilfred Hughes, and
; widened toward what Emacs's own Lisp mode colours: the grammar knows only its special forms,
; so the common macros and definers at the head of a list are keywords too, by name, and so is
; any head that starts with `cl-def`, `define-` or `with-`. Cut to oso's highlight classes: each
; capture names one, and what has none (other symbols, quotes, brackets, parameters) stays
; plain. A docstring is a string. Where two patterns capture the same node, the first one wins;
; an inner node's capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(comment) @comment

(string) @string

; What a definition names: a function's or a macro's name, and a variable's.

(function_definition
  name: (symbol) @function)
(macro_definition
  name: (symbol) @function)
(special_form
  ["defvar" "defconst"]
  .
  (symbol) @property)
(list
  .
  (symbol) @keyword
  .
  (symbol) @function
  (#any-of? @keyword
    "cl-defun" "cl-defmacro" "cl-defsubst" "cl-defgeneric" "cl-defmethod" "define-inline"
    "define-minor-mode" "define-derived-mode" "define-globalized-minor-mode"
    "define-advice" "defun*" "defmacro*"))
(list
  .
  (symbol) @keyword
  .
  (symbol) @property
  (#any-of? @keyword
    "defcustom" "defvar-local" "defface" "defgroup" "defvar-keymap" "defconst-1"))
(list
  .
  (symbol) @keyword
  .
  (quote
    (symbol) @function)
  (#any-of? @keyword "defalias" "define-obsolete-function-alias"))
(list
  .
  (symbol) @keyword
  .
  (quote
    (symbol) @constant)
  (#any-of? @keyword "require" "provide"))

; Keywords: the special forms the grammar knows, `defun` and its kin, and the head of a list
; that names a common macro.

[
  "and"
  "catch"
  "cond"
  "condition-case"
  "defconst"
  "defvar"
  "function"
  "if"
  "interactive"
  "lambda"
  "let"
  "let*"
  "or"
  "prog1"
  "prog2"
  "progn"
  "quote"
  "save-current-buffer"
  "save-excursion"
  "save-restriction"
  "setq"
  "setq-default"
  "unwind-protect"
  "while"
] @keyword

(function_definition
  ["defun" "defsubst"] @keyword)
(macro_definition
  "defmacro" @keyword)

(list
  .
  (symbol) @keyword
  (#any-of? @keyword
    "when" "unless" "dolist" "dotimes" "pcase" "pcase-let" "pcase-let*" "pcase-dolist"
    "pcase-exhaustive" "pcase-setq" "let-alist" "if-let" "if-let*" "when-let" "when-let*"
    "and-let*" "while-let" "named-let" "letrec" "dlet" "seq-let" "setf" "setq-local" "push"
    "pop" "cl-incf" "cl-decf" "incf" "decf" "cl-loop" "cl-case" "cl-ecase" "cl-typecase"
    "cl-etypecase" "cl-flet" "cl-flet*" "cl-labels" "cl-letf" "cl-letf*" "cl-block"
    "cl-return" "cl-return-from" "cl-destructuring-bind" "cl-defstruct" "ignore-errors"
    "ignore-error" "condition-case-unless-debug" "save-match-data" "save-mark-and-excursion"
    "save-window-excursion" "eval-when-compile" "eval-and-compile" "declare" "declare-function"
    "require" "provide" "use-package" "leaf" "defalias" "add-hook" "remove-hook" "advice-add"
    "advice-remove" "error" "user-error" "signal" "throw" "defcustom" "defvar-local" "defface"
    "defgroup" "defvar-keymap" "defclass" "defgeneric" "defmethod" "defadvice" "defhydra"
    "defun*" "defmacro*" "defsetf" "deftheme"))
(list
  .
  (symbol) @keyword
  (#match? @keyword "^(cl-def[a-z]+|define-[a-z-]+|with-[a-z-]+)$"))

; Constants: `nil` and `t`, keywords such as `:ensure`, numbers and characters. `&optional` and
; `&rest` are types, as Emacs colours them.

[
  "nil"
  "t"
] @constant

((symbol) @constant
  (#match? @constant "^:"))

((symbol) @type
  (#match? @type "^&"))

[
  (integer)
  (float)
  (char)
] @constant

; A sharp-quoted symbol names a function: `#'car`.

(function_quote
  (symbol) @function)
