; oso's definitions query for Dart (ADR 0343; ADR 0190, step 7).
;
; Written from the node types of tree-sitter-dart 0.3.0
; (https://github.com/nielsenko/tree-sitter-dart), MIT: types and typedefs, functions at any
; depth, and a type's methods, getters, setters, operators and constructors, with a body or
; without. Each pattern captures the whole definition as @definition.<kind> and its name as
; @name; a named constructor's name has two parts, `Point.origin`. Annotations are inside these
; nodes, so `defuns` starts a definition after them.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(class_declaration
  name: (identifier) @name) @definition.class
(class_declaration
  (mixin_application_class . (identifier) @name)) @definition.class
(mixin_declaration
  name: (identifier) @name) @definition.class
(enum_declaration
  name: (identifier) @name) @definition.class
(extension_type_declaration
  name: (extension_type_name . (identifier) @name)) @definition.class
(type_alias
  (type_identifier) @name) @definition.type

; An extension goes by its own name, or by the type it extends.

(extension_declaration
  name: (identifier) @name) @definition.implementation
(extension_declaration
  !name
  class: (type) @name) @definition.implementation

[
  (function_declaration signature: (_ name: (identifier) @name))
  (getter_declaration signature: (_ name: (identifier) @name))
  (setter_declaration signature: (_ name: (identifier) @name))
  (external_function_declaration signature: (_ name: (identifier) @name))
  (external_getter_declaration signature: (_ name: (identifier) @name))
  (external_setter_declaration signature: (_ name: (identifier) @name))
  (local_function_declaration (function_signature name: (identifier) @name))
] @definition.function

; A named constructor, before the class's name alone.

(method_declaration
  signature: (method_signature
    [
      (constructor_signature
        name: (identifier) @name . name: "." . name: _ @name)
      (factory_constructor_signature
        name: (identifier) @name . name: "." . name: _ @name)
    ])) @definition.method
(declaration
  [
    (constructor_signature
      name: (identifier) @name . name: "." . name: _ @name)
    (constant_constructor_signature
      name: (identifier) @name . name: "." . name: _ @name)
    (factory_constructor_signature
      name: (identifier) @name . name: "." . name: _ @name)
    (redirecting_factory_constructor_signature
      name: (identifier) @name . name: "." . name: _ @name)
  ]) @definition.method

(method_declaration
  signature: (method_signature
    [
      (function_signature name: (identifier) @name)
      (getter_signature name: (identifier) @name)
      (setter_signature name: (identifier) @name)
      (operator_signature operator: _ @name)
      (constructor_signature . name: (identifier) @name)
      (factory_constructor_signature "factory" . name: (identifier) @name)
    ])) @definition.method
(declaration
  [
    (function_signature name: (identifier) @name)
    (getter_signature name: (identifier) @name)
    (setter_signature name: (identifier) @name)
    (operator_signature operator: _ @name)
    (constructor_signature . name: (identifier) @name)
    (constant_constructor_signature "const" . name: (identifier) @name)
    (factory_constructor_signature "factory" . name: (identifier) @name)
    (redirecting_factory_constructor_signature "factory" . name: (identifier) @name)
  ]) @definition.method
