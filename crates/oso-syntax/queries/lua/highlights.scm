; oso's highlight query for Lua (ADR 0228).
;
; Written from the highlights query of tree-sitter-lua 0.5.0
; (https://github.com/tree-sitter-grammars/tree-sitter-lua), MIT, Copyright (c) 2021 Munif
; Tanjim. Cut to oso's highlight classes: each capture names one, and what has none (variables,
; parameters, punctuation, operators) stays plain. A string's and a comment's delimiters are
; theirs, `[[` and `]]` among them. Where two patterns capture the same node, the first one wins;
; an inner node's capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(comment) @comment
(hash_bang_line) @comment

(string) @string

; Keywords. `and`, `or` and `not` are words, so keywords too, and `self` is the receiver a
; method's `:` names.

[
  "and"
  "do"
  "else"
  "elseif"
  "end"
  "for"
  "function"
  "global"
  "goto"
  "if"
  "in"
  "local"
  "not"
  "or"
  "repeat"
  "return"
  "then"
  "until"
  "while"
] @keyword

(break_statement) @keyword

((identifier) @keyword
  (#eq? @keyword "self"))

(attribute
  (identifier) @keyword)

; Functions: the names declared, and the names called.

(function_declaration
  name: [
    (identifier) @function
    (dot_index_expression
      field: (identifier) @function)
    (method_index_expression
      method: (identifier) @function)
  ])

(assignment_statement
  (variable_list
    .
    name: [
      (identifier) @function
      (dot_index_expression
        field: (identifier) @function)
    ])
  (expression_list
    .
    value: (function_definition)))

(field
  name: (identifier) @function
  value: (function_definition))

(function_call
  name: [
    (identifier) @function
    (dot_index_expression
      field: (identifier) @function)
    (method_index_expression
      method: (identifier) @function)
  ])

; A table's fields.

(field
  name: (identifier) @property)

(dot_index_expression
  field: (identifier) @property)

; Constants: `nil`, the booleans, numbers, `...`, a label, and a name in capitals.

[
  (nil)
  (true)
  (false)
  (number)
  (vararg_expression)
] @constant

(label_statement
  (identifier) @constant)
(goto_statement
  (identifier) @constant)

((identifier) @constant
  (#match? @constant "^[A-Z][A-Z_0-9]*$"))
