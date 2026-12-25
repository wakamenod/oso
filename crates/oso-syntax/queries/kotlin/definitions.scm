; oso's definitions query for Kotlin (ADR 0359; ADR 0190, step 7).
;
; Written from the node types of tree-sitter-kotlin-codanna 0.4.0
; (https://github.com/bartolli/tree-sitter-kotlin), MIT.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(class_declaration "interface" . (type_identifier) @name) @definition.interface
(class_declaration "class" . (type_identifier) @name) @definition.class
(object_declaration "object" . (type_identifier) @name) @definition.class
(type_alias "typealias" . (type_identifier) @name) @definition.type

(source_file
  (function_declaration (simple_identifier) @name) @definition.function)
(function_declaration (simple_identifier) @name) @definition.method

; The properties of a file or a class, not a function's variables.

(source_file
  (property_declaration
    (variable_declaration . (simple_identifier) @name)) @definition.constant)
(class_body
  (property_declaration
    (variable_declaration . (simple_identifier) @name)) @definition.constant)
(class_body (secondary_constructor "constructor" @name) @definition.method)
(enum_class_body
  (property_declaration
    (variable_declaration . (simple_identifier) @name)) @definition.constant)
(enum_class_body (secondary_constructor "constructor" @name) @definition.method)
