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

; A test (ADR 0361), as a mark: a call with a name and a function, or one that holds some. Its name is
; its literal's. One with a name that is made as it runs, as those of `it.each`, has none.
((call_expression
  function: [
    (identifier) @_test
    (member_expression
      object: (identifier) @_test
      property: (property_identifier) @_how)
  ]
  arguments: (arguments
    .
    [
      (string)
      (template_string)
    ] @name
    .
    (_))) @definition.case
  (#any-of? @_test "test" "it")
  (#any-of? @_how "only" "skip" "concurrent" "sequential" "failing" "fails"))

((call_expression
  function: [
    (identifier) @_test
    (member_expression
      object: (identifier) @_test
      property: (property_identifier) @_how)
  ]
  arguments: (arguments
    .
    (_)
    [
      (arrow_function)
      (function_expression)
    ])) @definition.case
  (#any-of? @_test "test" "it")
  (#any-of? @_how "only" "skip" "concurrent" "sequential" "failing" "fails"))

((call_expression
  function: (call_expression
    function: (member_expression
      object: [
        (identifier) @_test
        (member_expression
          object: (identifier) @_test)
      ]
      property: (property_identifier) @_each))
  arguments: (arguments
    .
    (_)
    .
    (_))) @definition.case
  (#any-of? @_test "test" "it")
  (#eq? @_each "each"))

((call_expression
  function: [
    (identifier) @_suite
    (member_expression
      object: (identifier) @_suite
      property: (property_identifier) @_how)
  ]
  arguments: (arguments
    .
    [
      (string)
      (template_string)
    ] @name
    .
    (_))) @definition.suite
  (#any-of? @_suite "describe" "suite")
  (#any-of? @_how "only" "skip" "concurrent" "sequential" "failing" "fails"))

((call_expression
  function: [
    (identifier) @_suite
    (member_expression
      object: (identifier) @_suite
      property: (property_identifier) @_how)
  ]
  arguments: (arguments
    .
    (_)
    [
      (arrow_function)
      (function_expression)
    ])) @definition.suite
  (#any-of? @_suite "describe" "suite")
  (#any-of? @_how "only" "skip" "concurrent" "sequential" "failing" "fails"))

((call_expression
  function: (call_expression
    function: (member_expression
      object: [
        (identifier) @_suite
        (member_expression
          object: (identifier) @_suite)
      ]
      property: (property_identifier) @_each))
  arguments: (arguments
    .
    (_)
    .
    (_))) @definition.suite
  (#any-of? @_suite "describe" "suite")
  (#eq? @_each "each"))
