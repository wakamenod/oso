; oso's definitions query for Python (ADR 0347; ADR 0190, step 7).
;
; Written from the node types of tree-sitter-python 0.25.0
; (https://github.com/tree-sitter/tree-sitter-python), MIT: classes, and functions at any depth,
; one of a class's body a method. Each pattern captures the whole definition as
; @definition.<kind> and its name as @name. Decorators are outside these nodes, so a definition
; starts at its `async`, `def` or `class`.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(class_definition
  name: (identifier) @name) @definition.class

(class_definition
  body: (block [
    (function_definition name: (identifier) @name) @definition.method
    (decorated_definition
      definition: (function_definition name: (identifier) @name) @definition.method)
  ]))

(function_definition
  name: (identifier) @name) @definition.function

; A test (ADR 0361): a mark beside its function's definition, from its decorators on, by the start of its
; name, as unittest and pytest go by. Which of them runs a class's is not told here.
((function_definition
  name: (identifier) @name) @definition.test
  (#match? @name "^test"))

((decorated_definition
  definition: (function_definition
    name: (identifier) @name)) @definition.test
  (#match? @name "^test"))
