; oso's highlight query for Kotlin (ADR 0359).
;
; Written from the node types of tree-sitter-kotlin-codanna 0.4.0
; (https://github.com/bartolli/tree-sitter-kotlin), MIT. In oso's highlight classes: each
; capture names one, and what has none (variables, parameters, packages, punctuation, operators)
; stays plain. Of two captures with the same span the first pattern wins, a parent's and its
; child's too; otherwise an inner node's capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Annotations: `@`, its target and the name, not the arguments.

(annotation "@" @macro (use_site_target)? @macro)
(annotation (user_type (type_identifier) @macro))
(annotation (constructor_invocation (user_type (type_identifier) @macro)))
(file_annotation "@" @macro "file" @macro)
(file_annotation (user_type (type_identifier) @macro))
(file_annotation (constructor_invocation (user_type (type_identifier) @macro)))

; Names that follow a convention, before the declarations: all-caps ones are constants.

((simple_identifier) @constant
 (#match? @constant "^_*[A-Z][A-Z\\d_]+$"))

; Declarations.

(function_declaration "fun" (simple_identifier) @function)
(enum_entry (simple_identifier) @constant)
(class_parameter (binding_pattern_kind) . (simple_identifier) @property)
(class_body
  (property_declaration (variable_declaration . (simple_identifier) @property)))
(enum_class_body
  (property_declaration (variable_declaration . (simple_identifier) @property)))

; Argument names and labels, before the conventions.

(value_argument . (simple_identifier) @property "=")
(label) @property

; A package in a type's name, and what an import calls a function, are no types.

((user_type (type_identifier) @plain . "." )
 (#match? @plain "^_*[a-z]"))
((import_alias (type_identifier) @plain)
 (#match? @plain "^_*[a-z]"))
(type_identifier) @type

; Other capitalised names are types, called too: `Point(1, 2)` makes one.

((simple_identifier) @type
 (#match? @type "^_*[A-Z]"))

; Calls.

(call_expression . (simple_identifier) @function)
(call_expression
  . (navigation_expression (navigation_suffix (simple_identifier) @function) .))
(callable_reference "::" (simple_identifier) @function)
(infix_expression (_) . (simple_identifier) @function . (_))

(navigation_suffix (simple_identifier) @property)

; Comments. Nothing inside a comment may be captured: C-e takes a comment's run for the whole
; comment (ADR 0111, step 6), and a test checks.

[
  (line_comment)
  (multiline_comment)
  (shebang_line)
] @comment

; Literals. The grammar hides a string's quotes, so a string is one whole, and the code in its
; `${…}` or after its `$` is left out of it.

[
  (character_literal)
  (string_literal)
] @string
[
  (interpolation_expression_start)
  (interpolated_expression)
  (interpolation_expression_end)
  (interpolation_identifier_start)
  (interpolated_identifier)
] @plain

[
  (bin_literal)
  (boolean_literal)
  (hex_literal)
  (integer_literal)
  (long_literal)
  (null_literal)
  (real_literal)
  (unsigned_literal)
] @constant

; Keywords.

(context_receiver "context" @keyword)

[
  (class_modifier)
  (function_modifier)
  (inheritance_modifier)
  (member_modifier)
  (parameter_modifier)
  (platform_modifier)
  (property_modifier)
  (reification_modifier)
  (variance_modifier)
  (visibility_modifier)
  (this_expression)
  (super_expression)
  "as"
  "as?"
  "break"
  "break@"
  "by"
  "catch"
  "class"
  "companion"
  "constructor"
  "continue"
  "continue@"
  "do"
  "dynamic"
  "else"
  "enum"
  "finally"
  "for"
  "fun"
  "get"
  "if"
  "import"
  "in"
  "init"
  "interface"
  "is"
  "object"
  "package"
  "return"
  "return@"
  "set"
  "super"
  "this"
  "throw"
  "try"
  "typealias"
  "val"
  "var"
  "when"
  "where"
  "while"
] @keyword
