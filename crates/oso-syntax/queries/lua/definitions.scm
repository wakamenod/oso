; oso's definitions query for Lua (ADR 0190, step 7; ADR 0228): the defuns C-M-a, C-M-e and
; imenu go by.
;
; Written from the tags query of tree-sitter-lua 0.5.0
; (https://github.com/tree-sitter-grammars/tree-sitter-lua), MIT, Copyright (c) 2021 Munif
; Tanjim, without its calls: a function declared (`function f`, `local function f`,
; `function M.f`, `function M:f`) or assigned (`f = function`, `local f = function`) is
; captured whole as @definition.function, or @definition.method after `:`, and its name as
; @name; `local f = function` from its name, as the grammar keeps `local` outside the
; assignment. A function in a table constructor is a defun too.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(function_declaration
  name: (method_index_expression
    method: (identifier) @name)) @definition.method

(function_declaration
  name: [
    (identifier) @name
    (dot_index_expression
      field: (identifier) @name)
  ]) @definition.function

(assignment_statement
  (variable_list
    .
    name: [
      (identifier) @name
      (dot_index_expression
        field: (identifier) @name)
    ])
  (expression_list
    .
    value: (function_definition))) @definition.function

(field
  name: (identifier) @name
  value: (function_definition)) @definition.function
