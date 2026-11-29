; oso's definitions query for what C++ has beyond C (ADR 0192; ADR 0190, step 7), before the c
; part.
;
; Written from the tags query of tree-sitter-cpp 0.23.4
; (https://github.com/tree-sitter/tree-sitter-cpp), MIT, Copyright (c) 2014 Max Brunsfeld. Cut
; to definitions: a function defined in a class, or by a qualified name (`Box::run`), is a
; method, a destructor and an operator too, behind a `*` or `&` too, matched by any node; a
; function returning a reference is a function; a
; class only with its body; a namespace a module. A template's defun is what it declares, from
; after its `template<…>`, as JavaScript's `export` is left out. Each pattern captures the whole
; definition as @definition.<kind> and its name as @name.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(function_definition
  declarator: [
    (function_declarator
      declarator: [
        (field_identifier)
        (destructor_name)
        (operator_name)
        (qualified_identifier)
      ] @name)
    (_
      (function_declarator
        declarator: [
          (field_identifier)
          (operator_name)
          (qualified_identifier)
        ] @name))
  ]) @definition.method

(function_definition
  declarator: (reference_declarator
    (function_declarator
      declarator: (identifier) @name))) @definition.function

(class_specifier
  name: (_) @name
  body: (_)) @definition.class

(namespace_definition
  name: (_) @name) @definition.module
