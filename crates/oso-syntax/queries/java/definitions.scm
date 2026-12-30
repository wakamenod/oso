; oso's definitions query for Java (ADR 0356; ADR 0190, step 7).
;
; Written from the node types of tree-sitter-java 0.23.5
; (https://github.com/tree-sitter/tree-sitter-java), MIT: types
; at any depth, and their methods and constructors, with a body or without. Each pattern captures
; the whole definition as @definition.<kind> and its name as @name. Annotations are inside these
; nodes, among the modifiers, so `defuns` starts a definition after those it starts with. Where
; two patterns capture the same node, the first one wins.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

[
  (class_declaration name: (identifier) @name)
  (enum_declaration name: (identifier) @name)
  (record_declaration name: (identifier) @name)
] @definition.class

[
  (annotation_type_declaration name: (identifier) @name)
  (interface_declaration name: (identifier) @name)
] @definition.interface

; Outside every type, as a compact source file has them.
; `@top` keeps a match only where its node stands directly in the file. A pattern that starts at the
; file itself would look at every node there again for each piece (ADR 0111).

(method_declaration name: (identifier) @name) @definition.function @top

[
  (annotation_type_element_declaration name: (identifier) @name)
  (compact_constructor_declaration name: (identifier) @name)
  (constructor_declaration name: (identifier) @name)
  (method_declaration name: (identifier) @name)
] @definition.method

; A test (ADR 0361), as a mark beside its method's definition: one that an annotation of JUnit's or
; TestNG's is on, by its short name or its whole one.
((method_declaration
  (modifiers
    [
      (marker_annotation
        name: [
          (identifier) @_test
          (scoped_identifier name: (identifier) @_test)
        ])
      (annotation
        name: [
          (identifier) @_test
          (scoped_identifier name: (identifier) @_test)
        ])
    ])
  name: (identifier) @name) @definition.test
  (#any-of? @_test "Test" "ParameterizedTest" "RepeatedTest" "TestFactory" "TestTemplate"))
