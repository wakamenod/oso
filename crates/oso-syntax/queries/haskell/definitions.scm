; oso's definitions query for Haskell (ADR 0375; ADR 0190, step 7).
;
; Written from the node types of tree-sitter-haskell 0.24.1
; (https://github.com/tree-sitter/tree-sitter-haskell), MIT.
;
; The grammar has a node for a function's signature and one for each of its equations. `defuns` makes
; them one, and drops those in a `let` or `where`: a pattern that says so would start at the node of
; all declarations, and look at every one again for each piece (ADR 0111).
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(data_type name: (_) @name) @definition.type
(newtype name: (_) @name) @definition.type
(type_synonym name: (_) @name) @definition.type
(type_family name: (_) @name) @definition.type
(data_family name: (_) @name) @definition.type
(class name: (_) @name) @definition.interface
; Of a class with parameters and of one with none: each part of the query is asked for itself.
(instance name: (_) @name patterns: (_) @name) @definition.implementation
(instance name: (_) @name !patterns) @definition.implementation

(signature) @definition.function
(function) @definition.function
(bind) @definition.function

; A test (ADR 0361), as a mark: a call of hspec's or tasty's that is one, or that holds some, with what
; it runs after `$` or beside it. Its name is its literal's; one that is made as it runs has none.

((infix
  left_operand: (apply
    function: [
      (variable) @_test
      (qualified id: (variable) @_test)
    ]
    argument: (literal (string) @name))) @definition.case
  (#any-of? @_test
    "it" "specify" "prop" "xit" "xspecify" "xprop" "fit" "fspecify" "fprop"
    "testCase" "testCaseSteps" "testCaseInfo" "testProperty"))

((apply
  function: (apply
    function: [
      (variable) @_test
      (qualified id: (variable) @_test)
    ]
    argument: (literal (string) @name))) @definition.case
  (#any-of? @_test
    "it" "specify" "prop" "xit" "xspecify" "xprop" "fit" "fspecify" "fprop"
    "testCase" "testCaseSteps" "testCaseInfo" "testProperty"))

((infix
  left_operand: (apply
    function: [
      (variable) @_test
      (qualified id: (variable) @_test)
    ])) @definition.case
  (#any-of? @_test
    "it" "specify" "prop" "xit" "xspecify" "xprop" "fit" "fspecify" "fprop"
    "testCase" "testCaseSteps" "testCaseInfo" "testProperty"))

((apply
  function: (apply
    function: [
      (variable) @_test
      (qualified id: (variable) @_test)
    ])) @definition.case
  (#any-of? @_test
    "it" "specify" "prop" "xit" "xspecify" "xprop" "fit" "fspecify" "fprop"
    "testCase" "testCaseSteps" "testCaseInfo" "testProperty"))

((infix
  left_operand: (apply
    function: [
      (variable) @_suite
      (qualified id: (variable) @_suite)
    ]
    argument: (literal (string) @name))) @definition.suite
  (#any-of? @_suite
    "describe" "context" "xdescribe" "xcontext" "fdescribe" "fcontext" "testGroup"))

((apply
  function: (apply
    function: [
      (variable) @_suite
      (qualified id: (variable) @_suite)
    ]
    argument: (literal (string) @name))) @definition.suite
  (#any-of? @_suite
    "describe" "context" "xdescribe" "xcontext" "fdescribe" "fcontext" "testGroup"))

((infix
  left_operand: (apply
    function: [
      (variable) @_suite
      (qualified id: (variable) @_suite)
    ])) @definition.suite
  (#any-of? @_suite
    "describe" "context" "xdescribe" "xcontext" "fdescribe" "fcontext" "testGroup"))

((apply
  function: (apply
    function: [
      (variable) @_suite
      (qualified id: (variable) @_suite)
    ])) @definition.suite
  (#any-of? @_suite
    "describe" "context" "xdescribe" "xcontext" "fdescribe" "fcontext" "testGroup"))
