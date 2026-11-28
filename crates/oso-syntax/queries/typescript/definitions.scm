; oso's definitions query for what TypeScript and TSX have beyond JavaScript (ADR 0190, step 7),
; before the ecma part.
;
; Written from the tags query of tree-sitter-typescript 0.23.2
; (https://github.com/tree-sitter/tree-sitter-typescript), MIT, Copyright (c) 2017 Max
; Brunsfeld. Cut to definitions. Each pattern captures the whole definition as @definition.<kind> and its
; name as @name.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(interface_declaration
  name: (_) @name) @definition.interface

(abstract_class_declaration
  name: (_) @name) @definition.class

(type_alias_declaration
  name: (_) @name) @definition.class

(enum_declaration
  name: (_) @name) @definition.class

[
  (internal_module
    name: (_) @name)
  (module
    name: (_) @name)
] @definition.module

[
  (method_signature
    name: (_) @name)
  (abstract_method_signature
    name: (_) @name)
] @definition.method

(function_signature
  name: (identifier) @name) @definition.function
