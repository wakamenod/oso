; oso's definitions query for Rust (ADR 0190, step 7): the defuns C-M-a, C-M-e and imenu go by.
;
; Written from the tags query of tree-sitter-rust 0.24.2
; (https://github.com/tree-sitter/tree-sitter-rust), MIT, Copyright (c) 2017 Maxim Sokolov.
; Cut to definitions. Each pattern captures the whole item as @definition.<kind> and its name as
; @name. Where two patterns capture the same node, the first one wins, so an `impl`'s or a
; trait's function is a method. `impl` blocks are oso's own: Emacs's rust-ts-mode counts them.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(impl_item
  body: (declaration_list
    (function_item
      name: (identifier) @name) @definition.method))

(trait_item
  body: (declaration_list
    [
      (function_item
        name: (identifier) @name)
      (function_signature_item
        name: (identifier) @name)
    ] @definition.method))

(function_item
  name: (identifier) @name) @definition.function

(function_signature_item
  name: (identifier) @name) @definition.function

(struct_item
  name: (type_identifier) @name) @definition.class

(enum_item
  name: (type_identifier) @name) @definition.class

(union_item
  name: (type_identifier) @name) @definition.class

(type_item
  name: (type_identifier) @name) @definition.class

(trait_item
  name: (type_identifier) @name) @definition.interface

(impl_item
  type: (_) @name) @definition.implementation

(mod_item
  name: (identifier) @name) @definition.module

(macro_definition
  name: (identifier) @name) @definition.macro

(const_item
  name: (identifier) @name) @definition.constant

(static_item
  name: (identifier) @name) @definition.constant
