; oso's definitions query for PHP (ADR 0366; ADR 0190, step 7).
;
; Written from the node types of tree-sitter-php 0.26.0
; (https://github.com/tree-sitter/tree-sitter-php), MIT: classes, traits, enums and interfaces
; and their methods, with a body or without, and functions. Each pattern captures the whole
; definition as @definition.<kind> and its name as @name. Attributes are inside these nodes. Where
; two patterns capture the same node, the first one wins. A namespace is none: one with no braces
; ends at once, and holds nothing.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

[
  (class_declaration name: (name) @name)
  (enum_declaration name: (name) @name)
  (trait_declaration name: (name) @name)
] @definition.class

(interface_declaration name: (name) @name) @definition.interface

(function_definition name: (name) @name) @definition.function

(method_declaration name: (name) @name) @definition.method
