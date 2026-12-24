; oso's highlight query for Makefiles (ADR 0349).
;
; Written from the node types of tree-sitter-make at 70613f3d
; (https://github.com/tree-sitter-grammars/tree-sitter-make), MIT.
; Each capture names one of oso's highlight classes, and what has none (values, prerequisites,
; operators, `$(` and `)`, a recipe's text) stays plain: Bash's grammar paints the recipes
; (`document/shell/recipe.rs`). `$$` is the shell's `$`, so what follows it is not Make's. Where
; two patterns capture the same node, the first one wins; an inner node's capture paints over an
; outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Directives.

[
  "define"
  "endef"
  "else"
  "endif"
  "export"
  "ifdef"
  "ifeq"
  "ifndef"
  "ifneq"
  "include"
  "-include"
  "sinclude"
  "override"
  "private"
  "undefine"
  "unexport"
  "vpath"
] @keyword

; Targets, those with a meaning to make first.

(targets
  (word) @keyword
  (#match? @keyword "^\\.[A-Z_]+$"))
(targets
  (word) @function)
(targets
  (concatenation
    (word) @function))

; The names given values, and the variables and functions asked for.

(define_directive
  name: (word) @function)
(variable_assignment
  name: (word) @property)
(shell_assignment
  name: (word) @property)
[
  "VPATH"
  ".RECIPEPREFIX"
] @property
(undefine_directive
  variable: (word) @property)
(ifdef_directive
  variable: (word) @property)
(ifndef_directive
  variable: (word) @property)
(export_directive
  variables: (list
    (word) @property))
(unexport_directive
  variables: (list
    (word) @property))
(variable_reference
  "$"
  (word) @property)
(substitution_reference
  "$"
  text: (word) @property)
(automatic_variable
  "$") @property
(function_call
  "$"
  function: _ @function)
(shell_function
  "$"
  function: _ @function)

(string) @string

(comment) @comment
