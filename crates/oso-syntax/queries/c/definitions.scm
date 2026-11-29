; oso's definitions query for what C and C++ share (ADR 0192; ADR 0190, step 7): the defuns
; C-M-a, C-M-e and imenu go by. C's query is this part, C++'s the cpp part and this one. Every
; pattern here compiles in both grammars.
;
; Written from the tags query of tree-sitter-c 0.24.2
; (https://github.com/tree-sitter/tree-sitter-c), MIT, Copyright (c) 2014 Max Brunsfeld. Cut to
; definitions: a function only where it is defined, its whole definition from its return type,
; a pointer's too; a struct, union or enum only with its body; a typedef as a whole. A declarator's layers
; around a function's (`*`) are matched by any node, as naming each costs more to compile
; in C++'s grammar (ADR 0192, step 2a). Each pattern
; captures the whole definition as @definition.<kind> and its name as @name. Where two patterns
; capture the same node, the first one wins.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(function_definition
  declarator: [
    (function_declarator
      declarator: (identifier) @name)
    (_
      (function_declarator
        declarator: (identifier) @name))
    (_
      (_
        (function_declarator
          declarator: (identifier) @name)))
  ]) @definition.function

[
  (struct_specifier
    name: (type_identifier) @name
    body: (_))
  (union_specifier
    name: (type_identifier) @name
    body: (_))
  (enum_specifier
    name: (type_identifier) @name
    body: (_))
] @definition.class

(type_definition
  declarator: (type_identifier) @name) @definition.type
