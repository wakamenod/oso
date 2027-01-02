; oso's definitions query for C# (ADR 0390; ADR 0190, step 7).
;
; Written from the node types of tree-sitter-c-sharp 0.25.2
; (https://github.com/tree-sitter/tree-sitter-c-sharp), MIT: namespaces, types at any depth, and their methods,
; constructors, properties, indexers and events, with a body or without. Each pattern captures the whole definition as
; @definition.<kind> and its name as @name. Attributes are inside these nodes, so `defuns` starts a definition after
; those it starts with. Where two patterns capture the same node, the first one wins.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(namespace_declaration name: (_) @name) @definition.module
(file_scoped_namespace_declaration name: (_) @name) @definition.module

[
  (class_declaration name: (identifier) @name)
  (delegate_declaration name: (identifier) @name)
  (enum_declaration name: (identifier) @name)
  (record_declaration name: (identifier) @name)
  (struct_declaration name: (identifier) @name)
  (union_declaration name: (identifier) @name)
] @definition.class

(interface_declaration name: (identifier) @name) @definition.interface

[
  (constructor_declaration name: (identifier) @name)
  (destructor_declaration name: (identifier) @name)
  (method_declaration name: (identifier) @name)
] @definition.method

(operator_declaration operator: _ @name) @definition.method
(indexer_declaration "this" @name) @definition.method

[
  (event_declaration name: (identifier) @name)
  (property_declaration name: (identifier) @name)
] @definition.variable

(local_function_statement name: (identifier) @name) @definition.function
