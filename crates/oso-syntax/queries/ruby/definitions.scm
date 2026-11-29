; oso's definitions query for Ruby (ADR 0190, step 7; ADR 0192): the defuns C-M-a, C-M-e and imenu go by.
;
; Written from the tags query of tree-sitter-ruby 0.23.1
; (https://github.com/tree-sitter/tree-sitter-ruby), MIT, Copyright (c) 2016 Rob Rix.
; Cut to definitions: methods, `def self.x` among them, classes and modules, each captured whole
; as @definition.<kind> with its name as @name; of `A::B`, the name is `B`. A `class << self`
; holds methods but has no name of its own, so it is none.
;
; Predicates: none.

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
