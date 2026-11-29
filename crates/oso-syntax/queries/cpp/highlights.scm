; oso's highlight query for what C++ has beyond C (ADR 0192), before the c part: C++'s query is
; this part and that one.
;
; Written from the highlights query of tree-sitter-cpp 0.23.4
; (https://github.com/tree-sitter/tree-sitter-cpp), MIT, Copyright (c) 2014 Max Brunsfeld.
; Cut to oso's highlight classes: each capture names one, and what has none (variables,
; namespaces, punctuation, operators) stays plain; upstream's capitalized namespaces as types
; go, as namespaces stay plain like Go's packages. Of two captures with the same span the first
; pattern wins, a parent's and its child's too; otherwise an inner node's capture paints over an
; outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Functions: qualified names, templates, destructors and operators, called or declared.

(call_expression
  function: (qualified_identifier
    name: (identifier) @function))
(call_expression
  function: (qualified_identifier
    name: (qualified_identifier
      name: (identifier) @function)))
(template_function
  name: (identifier) @function)
(template_method
  name: (field_identifier) @function)
(function_declarator
  declarator: (qualified_identifier
    name: (identifier) @function))
(function_declarator
  declarator: (qualified_identifier
    name: (qualified_identifier
      name: (identifier) @function)))
[
  (destructor_name)
  (operator_name)
] @function

; Types

(auto) @type

; Keywords, `this` among them.

(this) @keyword

[
  "catch"
  "class"
  "co_await"
  "co_return"
  "co_yield"
  "concept"
  "consteval"
  "constinit"
  "decltype"
  "delete"
  "explicit"
  "final"
  "friend"
  "mutable"
  "namespace"
  "new"
  "noexcept"
  "override"
  "private"
  "protected"
  "public"
  "requires"
  "static_assert"
  "template"
  "throw"
  "try"
  "typename"
  "using"
  "virtual"
] @keyword

; Strings: a raw string, its delimiters too.

(raw_string_literal) @string
