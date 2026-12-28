; oso's definitions query for Ruby (ADR 0190, step 7; ADR 0192): the defuns C-M-a, C-M-e and imenu go by.
;
; Written from the tags query of tree-sitter-ruby 0.23.1
; (https://github.com/tree-sitter/tree-sitter-ruby), MIT, Copyright (c) 2016 Rob Rix.
; Cut to definitions: methods, `def self.x` among them, classes and modules, each captured whole
; as @definition.<kind> with its name as @name; of `A::B`, the name is `B`. A `class << self`
; holds methods but has no name of its own, so it is none.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(method
  name: (_) @name) @definition.method

(singleton_method
  name: (_) @name) @definition.method

(class
  name: [
    (constant) @name
    (scope_resolution
      name: (_) @name)
  ]) @definition.class

(module
  name: [
    (constant) @name
    (scope_resolution
      name: (_) @name)
  ]) @definition.module

; A test (ADR 0361), as a mark: a method by minitest's rule for its name, or a call with a block that
; is one, or that holds some. A call's name is its literal's or constant's; with none, it has none.
((method
  name: (identifier) @name) @definition.test
  (#match? @name "^test_"))

((call
  !receiver
  method: (identifier) @_test
  arguments: (argument_list
    .
    (string) @name)
  block: (_)) @definition.case
  (#any-of? @_test "it" "specify" "example" "test"))

((call
  !receiver
  method: (identifier) @_test
  block: (_)) @definition.case
  (#any-of? @_test "it" "specify" "example"))

((call
  !receiver
  method: (identifier) @_test
  arguments: (argument_list
    .
    (_))
  block: (_)) @definition.case
  (#eq? @_test "test"))

((call
  method: (identifier) @_suite
  arguments: (argument_list
    .
    [
      (string)
      (constant)
      (scope_resolution)
    ] @name)
  block: (_)) @definition.suite
  (#any-of? @_suite "describe" "context"))

((call
  method: (identifier) @_suite
  block: (_)) @definition.suite
  (#any-of? @_suite "describe" "context"))
