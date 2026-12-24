; oso's definitions query for Makefiles (ADR 0349): the rules, each named by its targets, and the
; `define`s. A rule whose targets all are make's own, as `.PHONY`, is none; `.DEFAULT` has a
; recipe, and is one. `document/defuns.rs` says where a rule ends.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

((rule
  (targets) @name) @definition.function
  (#match? @name "(^|\\s)([^.\\s]|\\.([^A-Z\\s]|[A-Z_]+[^A-Z_\\s]|DEFAULT(\\s|$)))"))
(define_directive
  name: (word) @name) @definition.macro
