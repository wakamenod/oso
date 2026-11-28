; oso's definitions query for what JavaScript, TypeScript and TSX share (ADR 0190, step 7): the
; defuns C-M-a, C-M-e and imenu go by. TypeScript's and TSX's query is the typescript part and
; this one. Every pattern here compiles in all three grammars.
;
; Written from the tags query of tree-sitter-javascript 0.25.0
; (https://github.com/tree-sitter/tree-sitter-javascript), MIT, Copyright (c) 2014 Max
; Brunsfeld. Cut to definitions. Each pattern captures the whole definition as
; @definition.<kind> and its name as @name; a function held in a variable is its whole
; declaration, so that it starts at `const`. Where two patterns capture the same node, the first
; one wins.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(method_definition
  name: (_) @name) @definition.method

(class_declaration
  name: (_) @name) @definition.class

(class
  name: (_) @name) @definition.class

[
  (function_declaration
    name: (identifier) @name)
  (generator_function_declaration
    name: (identifier) @name)
] @definition.function

[
  (lexical_declaration
    (variable_declarator
      name: (identifier) @name
      value: [(arrow_function) (function_expression)]))
  (variable_declaration
    (variable_declarator
      name: (identifier) @name
      value: [(arrow_function) (function_expression)]))
] @definition.function
