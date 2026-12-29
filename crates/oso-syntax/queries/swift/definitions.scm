; oso's definitions query for Swift (ADR 0346; ADR 0190, step 7).
;
; Written from the node types of tree-sitter-swift 0.7.4
; (https://github.com/alex-pinkus/tree-sitter-swift), MIT: types, protocols, extensions,
; functions at any depth, and a type's methods, initializers, subscripts and computed
; properties; and previews (ADR 0360), before the types, as a `PreviewProvider` is a type too and
; the earlier pattern wins. Each pattern captures the whole definition as @definition.<kind> and its name as
; @name. Attributes are inside these nodes, so `defuns` starts a definition after them.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(macro_invocation
  . (simple_identifier) @_macro
  (call_suffix
    (value_arguments
      . (value_argument
        !name
        value: (line_string_literal) @name))?)
  (#eq? @_macro "Preview")) @definition.preview
(class_declaration
  name: (type_identifier) @name
  (inheritance_specifier
    inherits_from: (user_type (type_identifier) @_provider .))
  (#eq? @_provider "PreviewProvider")) @definition.preview

(class_declaration
  declaration_kind: ["class" "struct" "enum" "actor"]
  name: (type_identifier) @name) @definition.class
(class_declaration
  declaration_kind: "extension"
  . name: _ @name) @definition.implementation
(protocol_declaration
  name: (type_identifier) @name) @definition.interface
(typealias_declaration
  . name: (type_identifier) @name) @definition.type
(macro_declaration
  (simple_identifier) @name) @definition.macro

; `@top` keeps a match only where its node stands directly in the file. A pattern that starts at the
; file itself would look at every node there again for each piece (ADR 0111).

(function_declaration "func" . name: _ @name) @definition.function @top
(statements (function_declaration "func" . name: _ @name) @definition.function)

(class_body
  [
    (function_declaration "func" . name: _ @name)
    (init_declaration name: "init" @name)
    (deinit_declaration "deinit" @name)
    (subscript_declaration "subscript" @name)
    (property_declaration
      name: (pattern bound_identifier: (simple_identifier) @name)
      computed_value: (computed_property))
  ] @definition.method)
(enum_class_body
  [
    (function_declaration "func" . name: _ @name)
    (init_declaration name: "init" @name)
    (subscript_declaration "subscript" @name)
    (property_declaration
      name: (pattern bound_identifier: (simple_identifier) @name)
      computed_value: (computed_property))
  ] @definition.method)
(protocol_body
  [
    (protocol_function_declaration "func" . name: _ @name)
    (init_declaration name: "init" @name)
    (subscript_declaration "subscript" @name)
  ] @definition.method)

; A test (ADR 0361), as a mark beside its function's definition: one that `@Test` is on, or XCTest's, a
; method of a class or an extension whose name starts with `test` and that takes nothing. Whether the
; class is a test case is not told here, as its own superclass may be in another file.
((function_declaration
  (modifiers
    (attribute
      (user_type
        (type_identifier) @_test .)))
  "func" . name: _ @name) @definition.test
  (#eq? @_test "Test"))

((class_declaration
  declaration_kind: "class"
  (inheritance_specifier)
  body: (class_body
    (function_declaration
      "func" . name: (simple_identifier) @name
      . "(" . ")") @definition.test))
  (#match? @name "^test"))

((class_declaration
  declaration_kind: "extension"
  body: (class_body
    (function_declaration
      "func" . name: (simple_identifier) @name
      . "(" . ")") @definition.test))
  (#match? @name "^test"))
