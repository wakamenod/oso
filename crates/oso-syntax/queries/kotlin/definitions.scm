; oso's definitions query for Kotlin (ADR 0359; ADR 0190, step 7).
;
; Written from the node types of tree-sitter-kotlin-codanna 0.4.0
; (https://github.com/bartolli/tree-sitter-kotlin), MIT.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; A function with `@Preview` is a preview (ADR 0360), before the functions, as the earlier pattern
; wins. One with several of them is one definition, and each of them a mark, which only the list of
; previews reads: by its `name`, the first argument, if that is a string. So is each of the four
; annotations of Google's that stand for several previews; the list knows which.
(function_declaration
  (modifiers
    (annotation
      (constructor_invocation
        (user_type (type_identifier) @_preview .)
        (value_arguments . (value_argument . (string_literal) @name .)))) @definition.mark)
  (#eq? @_preview "Preview"))
(function_declaration
  (modifiers
    (annotation
      (constructor_invocation
        (user_type (type_identifier) @_preview .)
        (value_arguments
          (value_argument . (simple_identifier) @_label . (string_literal) @name .)))) @definition.mark)
  (#eq? @_preview "Preview")
  (#eq? @_label "name"))
(function_declaration
  (modifiers
    (annotation
      [
        (user_type (type_identifier) @_preview .)
        (constructor_invocation (user_type (type_identifier) @_preview .))
      ]) @definition.mark)
  (#any-of? @_preview
    "Preview" "PreviewLightDark" "PreviewDynamicColors" "PreviewScreenSizes" "PreviewFontScale"))
; The same on an annotation class, whose previews are those of each function that has it. Any other
; annotation on either may be such a class of the project's.
(class_declaration
  (modifiers
    (annotation
      (constructor_invocation
        (user_type (type_identifier) @_preview .)
        (value_arguments . (value_argument . (string_literal) @name .)))) @definition.mark
    (class_modifier "annotation"))
  (#eq? @_preview "Preview"))
(class_declaration
  (modifiers
    (annotation
      (constructor_invocation
        (user_type (type_identifier) @_preview .)
        (value_arguments
          (value_argument . (simple_identifier) @_label . (string_literal) @name .)))) @definition.mark
    (class_modifier "annotation"))
  (#eq? @_preview "Preview")
  (#eq? @_label "name"))
(class_declaration
  (modifiers
    (annotation
      [
        (user_type (type_identifier) @_preview .)
        (constructor_invocation (user_type (type_identifier) @_preview .))
      ]) @definition.mark
    (class_modifier "annotation"))
  (#any-of? @_preview
    "Preview" "PreviewLightDark" "PreviewDynamicColors" "PreviewScreenSizes" "PreviewFontScale"))
(function_declaration
  (modifiers (annotation) @definition.annotation))
(class_declaration
  (modifiers (annotation) @definition.annotation (class_modifier "annotation")))
(function_declaration
  (modifiers
    (annotation
      [
        (user_type (type_identifier) @_preview .)
        (constructor_invocation (user_type (type_identifier) @_preview .))
      ]))
  (simple_identifier) @name
  (#any-of? @_preview
    "Preview" "PreviewLightDark" "PreviewDynamicColors" "PreviewScreenSizes" "PreviewFontScale")) @definition.preview

(class_declaration "interface" . (type_identifier) @name) @definition.interface
(class_declaration "class" . (type_identifier) @name) @definition.class
(object_declaration "object" . (type_identifier) @name) @definition.class
(type_alias "typealias" . (type_identifier) @name) @definition.type

; `@top` keeps a match only where its node stands directly in the file. A pattern that starts at the
; file itself would look at every node there again for each piece (ADR 0111).

(function_declaration (simple_identifier) @name) @definition.function @top
(function_declaration (simple_identifier) @name) @definition.method

; The properties of a file or a class, not a function's variables. A `var` comes before the others,
; as the earlier pattern wins.

(property_declaration
  (binding_pattern_kind "var")
  (variable_declaration . (simple_identifier) @name)) @definition.variable @top
(property_declaration
  (variable_declaration . (simple_identifier) @name)) @definition.constant @top
(class_body
  (property_declaration
    (binding_pattern_kind "var")
    (variable_declaration . (simple_identifier) @name)) @definition.variable)
(class_body
  (property_declaration
    (variable_declaration . (simple_identifier) @name)) @definition.constant)
(class_body (secondary_constructor "constructor" @name) @definition.method)
(enum_class_body
  (property_declaration
    (binding_pattern_kind "var")
    (variable_declaration . (simple_identifier) @name)) @definition.variable)
(enum_class_body
  (property_declaration
    (variable_declaration . (simple_identifier) @name)) @definition.constant)
(enum_class_body (secondary_constructor "constructor" @name) @definition.method)

; A test (ADR 0361), as a mark beside its function's definition: one that an annotation of JUnit's,
; TestNG's or `kotlin.test`'s is on, by its short name or its whole one.
((function_declaration
  (modifiers
    (annotation
      [
        (user_type (type_identifier) @_test .)
        (constructor_invocation (user_type (type_identifier) @_test .))
      ]))
  (simple_identifier) @name) @definition.test
  (#any-of? @_test "Test" "ParameterizedTest" "RepeatedTest" "TestFactory" "TestTemplate"))
