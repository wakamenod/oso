; oso's definitions query for Justfiles (ADR 0349): the recipes. `document/defuns.rs` says where
; one starts, after its attributes, and ends.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(recipe
  name: (identifier) @name) @definition.function
