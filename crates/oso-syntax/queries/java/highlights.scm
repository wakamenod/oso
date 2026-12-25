; oso's highlight query for Java (ADR 0356).
;
; Written from the node types of tree-sitter-java 0.23.5
; (https://github.com/tree-sitter/tree-sitter-java), MIT. In
; oso's highlight classes: each capture names one, and what has none (variables, parameters,
; packages, punctuation, operators) stays plain. Of two captures with the same span the first
; pattern wins, a parent's and its child's too; otherwise an inner node's capture paints over an
; outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Annotations: `@` and the name, not the arguments.

(marker_annotation "@" @macro)
(annotation "@" @macro)
(marker_annotation name: (identifier) @macro)
(annotation name: (identifier) @macro)
(marker_annotation name: (scoped_identifier name: (identifier) @macro))
(annotation name: (scoped_identifier name: (identifier) @macro))

; Declarations. A constructor's name is its class's.

(class_declaration name: (identifier) @type)
(interface_declaration name: (identifier) @type)
(enum_declaration name: (identifier) @type)
(record_declaration name: (identifier) @type)
(annotation_type_declaration name: (identifier) @type)
(constructor_declaration name: (identifier) @type)
(compact_constructor_declaration name: (identifier) @type)
(record_pattern . (identifier) @type)

(method_declaration name: (identifier) @function)
(annotation_type_element_declaration name: (identifier) @function)
(enum_constant name: (identifier) @constant)

; Calls.

(method_invocation name: (identifier) @function)
(method_reference "::" (identifier) @function)

; Labels and an annotation's named arguments, before the conventions below.

(labeled_statement . (identifier) @property)
(break_statement (identifier) @property)
(continue_statement (identifier) @property)
(element_value_pair key: (identifier) @property)

; `var` is a type's place, and a word of the language.

((type_identifier) @keyword
 (#eq? @keyword "var"))

; The grammar reads the `default` of `case null, default` as a name, which it can never be.

((identifier) @keyword
 (#eq? @keyword "default"))

; Naming conventions: all-caps names are constants, other capitalised ones types. A name written
; as a type is one, but for a package's before it, in lower case.

((identifier) @constant
 (#match? @constant "^_*[A-Z][A-Z\\d_]+$"))

((identifier) @type
 (#match? @type "^_*[A-Z]"))

((type_identifier) @type
 (#match? @type "^[^a-z]"))
(type_parameter . (type_identifier) @type)

[
  (boolean_type)
  (floating_point_type)
  (integral_type)
  (void_type)
] @type

; Fields, after the conventions: `Limits.MAX` is a constant.

(field_declaration
  declarator: (variable_declarator name: (identifier) @property))
(constant_declaration
  declarator: (variable_declarator name: (identifier) @property))
(record_declaration
  parameters: (formal_parameters
    (formal_parameter name: (identifier) @property)))
(field_access field: (identifier) @property)

; Comments. Nothing inside a comment may be captured: C-e takes a comment's run for the whole
; comment (ADR 0111, step 6), and a test checks.

[
  (block_comment)
  (line_comment)
] @comment

; Literals.

[
  (character_literal)
  (string_literal)
] @string

[
  (binary_integer_literal)
  (decimal_floating_point_literal)
  (decimal_integer_literal)
  (false)
  (hex_floating_point_literal)
  (hex_integer_literal)
  (null_literal)
  (octal_integer_literal)
  (true)
] @constant

; Keywords. A word such as `record`, `when` or `to` is one only where the grammar reads it so;
; elsewhere it is an identifier.

[
  (super)
  (this)
  "@interface"
  "abstract"
  "assert"
  "break"
  "case"
  "catch"
  "class"
  "continue"
  "default"
  "do"
  "else"
  "enum"
  "exports"
  "extends"
  "final"
  "finally"
  "for"
  "if"
  "implements"
  "import"
  "instanceof"
  "interface"
  "module"
  "native"
  "new"
  "non-sealed"
  "open"
  "opens"
  "package"
  "permits"
  "private"
  "protected"
  "provides"
  "public"
  "record"
  "requires"
  "return"
  "sealed"
  "static"
  "strictfp"
  "switch"
  "synchronized"
  "throw"
  "throws"
  "to"
  "transient"
  "transitive"
  "try"
  "uses"
  "volatile"
  "when"
  "while"
  "with"
  "yield"
] @keyword
