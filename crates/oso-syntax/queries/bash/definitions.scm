; oso's definitions query for Bash, zsh's files too (ADR 0190, step 7; ADR 0192): the defuns
; C-M-a, C-M-e and imenu go by.
;
; oso's own: tree-sitter-bash 0.25.1 has no tags query. A function, `function NAME` or
; `NAME()`, with whatever body it has, is captured whole as @definition.function and its name
; as @name.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(function_definition
  name: (word) @name) @definition.function
