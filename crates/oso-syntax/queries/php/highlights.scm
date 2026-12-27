; oso's highlight query for PHP (ADR 0366), for a file and for a fence with no `<?php`.
;
; Written from the node types of tree-sitter-php 0.26.0
; (https://github.com/tree-sitter/tree-sitter-php), MIT. In
; oso's highlight classes: each capture names one, and what has none (variables, parameters,
; namespaces, punctuation, operators, the HTML around the PHP) stays plain. Of two captures with
; the same span the first pattern wins, a parent's and its child's too; otherwise an inner node's
; capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Attributes: `#[`, the name and `]`, not the arguments.

(attribute_group "#[" @macro)
(attribute_group "]" @macro)
(attribute (name) @macro)
(attribute (qualified_name (name) @macro))
(attribute (relative_name (name) @macro))

; A namespace is no constant, though `DB` in `DB\Query` is written as one.

(namespace_name (name) @plain)

; Declarations.

(class_declaration name: (name) @type)
(interface_declaration name: (name) @type)
(trait_declaration name: (name) @type)
(enum_declaration name: (name) @type)
(enum_case name: (name) @constant)
(function_definition name: (name) @function)
(method_declaration name: (name) @function)
(const_element . (name) @constant)
(property_hook (name) @function)

; Properties, where they are declared.

(property_element name: (variable_name) @property)
(property_promotion_parameter name: (variable_name) @property)

; Types: where the grammar reads one, whatever its case.

[
  (bottom_type)
  (cast_type)
  (primitive_type)
] @type
(named_type (name) @type)
(named_type (qualified_name (name) @type))
(named_type (relative_name (name) @type))
(object_creation_expression (name) @type)
(object_creation_expression (qualified_name (name) @type))
(object_creation_expression (relative_name (name) @type))
(base_clause (name) @type)
(base_clause (qualified_name (name) @type))
(base_clause (relative_name (name) @type))
(class_interface_clause (name) @type)
(class_interface_clause (qualified_name (name) @type))
(class_interface_clause (relative_name (name) @type))
(use_declaration (name) @type)
(use_declaration (qualified_name (name) @type))

; `use function a\f;` and `use const A\B;`, before a use's other names, which are types.

(namespace_use_clause type: "function" (name) @function)
(namespace_use_clause type: "function" (qualified_name (name) @function))
(namespace_use_clause type: "const" (name) @constant)
(namespace_use_clause type: "const" (qualified_name (name) @constant))
(namespace_use_clause (name) @type)
(namespace_use_clause (qualified_name (name) @type))

; What an operator or arguments tell of the name beside them. These patterns name no expression
; around the two: one that did would wait in every link of a long chain at once, and cost the
; square of its length.

((name) @function . (arguments))
(function_call_expression function: (qualified_name (name) @function))
(function_call_expression function: (relative_name (name) @function))
("->" . (name) @property)
("?->" . (name) @property)
("::" . (variable_name) @property)
(("::" . (name) @keyword)
 (#eq? @keyword "class"))
("::" . (name) @constant)
((name) @type . "::")
((qualified_name (name) @type) . "::")
("instanceof" . (name) @type)
("instanceof" . (qualified_name (name) @type))

; Labels and named arguments.

(named_label_statement (name) @property)
(goto_statement (name) @property)
(argument name: (name) @property)

; Naming conventions, for a name read as a value: `PHP_EOL`, `E_ALL`.

((name) @constant
 (#match? @constant "^_*[A-Z][A-Z\\d_]*$"))

; Comments. Nothing inside a comment may be captured: C-e takes a comment's run for the whole
; comment (ADR 0111, step 6), and a test checks.

(comment) @comment

; Literals. The code in a string stays code.

[
  (escape_sequence)
  (heredoc_end)
  (heredoc_start)
  (nowdoc_string)
  (string)
  (string_content)
] @string
(encapsed_string "\"" @string)
(shell_command_expression "`" @string)

[
  (boolean)
  (float)
  (integer)
  (null)
] @constant

; Keywords. A word such as `enum`, `match` or `readonly` is one only where the grammar reads it so;
; elsewhere it is a name.

((variable_name) @keyword
 (#eq? @keyword "$this"))

[
  (abstract_modifier)
  (final_modifier)
  (php_end_tag)
  (php_tag)
  (readonly_modifier)
  (relative_scope)
  (static_modifier)
  (var_modifier)
  (visibility_modifier)
  "abstract"
  "and"
  "array"
  "as"
  "break"
  "case"
  "catch"
  "class"
  "clone"
  "const"
  "continue"
  "declare"
  "default"
  "do"
  "echo"
  "else"
  "elseif"
  "enddeclare"
  "endfor"
  "endforeach"
  "endif"
  "endswitch"
  "endwhile"
  "enum"
  "exit"
  "extends"
  "finally"
  "fn"
  "for"
  "foreach"
  "function"
  "global"
  "goto"
  "if"
  "implements"
  "include"
  "include_once"
  "instanceof"
  "insteadof"
  "interface"
  "list"
  "match"
  "namespace"
  "new"
  "or"
  "print"
  "require"
  "require_once"
  "return"
  "static"
  "switch"
  "throw"
  "trait"
  "try"
  "unset"
  "use"
  "while"
  "xor"
  "yield"
  "yield from"
] @keyword
