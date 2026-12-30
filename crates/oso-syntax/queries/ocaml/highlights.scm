; oso's highlight query for OCaml, implementations and interfaces (ADR 0378).
;
; Written from the highlights query of tree-sitter-ocaml 0.26.0
; (https://github.com/tree-sitter/tree-sitter-ocaml), MIT. In oso's highlight classes: each
; capture names one, and what has none (variables, parameters, modules in a path, punctuation,
; operators) stays plain. Of two captures with the same span the first pattern wins, a parent's and
; its child's too; otherwise an inner node's capture paints over an outer one's. Both grammars have
; every node named here; `implementation.scm` has what an interface's lacks.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Comments. Nothing inside a comment may be captured (ADR 0111, step 6).

(comment) @comment

; Attributes, extensions, and what the toplevel is told.

(attribute ["[@" "]"] @macro)
(item_attribute ["[@@" "]"] @macro)
(floating_attribute ["[@@@" "]"] @macro)
(extension ["[%" "]"] @macro)
(item_extension ["[%%" "]"] @macro)
[
  (attribute_id)
  (directive)
  (line_number_directive)
] @macro

; What is defined, and what is called.

(let_binding
  pattern: (value_name) @function
  (parameter))
(let_binding
  pattern: (value_name) @function
  body: [
    (fun_expression)
    (function_expression)
  ])
(value_specification (value_name) @function type: (function_type))
(external (value_name) @function)
(method_name) @function
(application_expression
  function: (value_path (value_name) @function))
(infix_expression
  left: (value_path (value_name) @function)
  operator: (concat_operator) @_operator
  (#eq? @_operator "@@"))
(infix_expression
  operator: (rel_operator) @_operator
  right: (value_path (value_name) @function)
  (#eq? @_operator "|>"))

; Types, the constructors that make their values, and modules where they are defined.

[
  (type_constructor)
  (class_name)
  (class_type_name)
  (constructor_name)
  (tag)
  (module_type_name)
] @type
(module_binding (module_name) @type)

; Fields and labels.

[
  (field_name)
  (instance_variable_name)
  (label_name)
] @property

; Literals.

[
  (character)
  (quoted_string)
  (quoted_string_content)
  (string)
] @string
[
  (boolean)
  (number)
  (signed_number)
] @constant

; Keywords, and the operators that bind as `let` does.

[
  (let_and_operator)
  (let_operator)
  (match_operator)
  "and"
  "as"
  "assert"
  "begin"
  "class"
  "constraint"
  "do"
  "done"
  "downto"
  "effect"
  "else"
  "end"
  "exception"
  "external"
  "for"
  "fun"
  "function"
  "functor"
  "if"
  "in"
  "include"
  "inherit"
  "initializer"
  "lazy"
  "let"
  "match"
  "method"
  "module"
  "mutable"
  "new"
  "nonrec"
  "object"
  "of"
  "open"
  "private"
  "rec"
  "sig"
  "struct"
  "then"
  "to"
  "try"
  "type"
  "val"
  "virtual"
  "when"
  "while"
  "with"
] @keyword
