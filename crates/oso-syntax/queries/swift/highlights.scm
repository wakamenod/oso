; oso's highlight query for Swift (ADR 0346).
;
; Written from the node types of tree-sitter-swift 0.7.4
; (https://github.com/alex-pinkus/tree-sitter-swift), MIT. In oso's highlight classes: each
; capture names one, and what has none (variables, parameters, punctuation, operators)
; stays plain. Of two captures with the same span the first pattern wins, a parent's and its
; child's too; otherwise an inner node's capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Attributes and macros: `@` or `#` and the name, not the arguments.

(attribute "@" @macro)
(attribute (user_type (type_identifier) @macro))
(macro_invocation "#" @macro . (simple_identifier) @macro)
(external_macro_definition ["#" "externalMacro"] @macro)
["@autoclosure" "@escaping"] @macro

; Compiler directives.

(directive ["#if" "#elseif" "#else" "#endif"] @macro)
(directive (simple_identifier) @constant)
(directive ["os" "arch" "swift" "compiler" "canImport" "targetEnvironment"] @function)
(diagnostic) @macro
(availability_condition ["#" "available" "unavailable"] @macro)
(availability_condition (identifier (simple_identifier) @constant))
(selector_expression ["#" "selector"] @macro)
(key_path_string_expression ["#" "keyPath"] @macro)
(special_literal) @constant

; Declarations.

(_ "func" . (simple_identifier) @function)
(macro_declaration (simple_identifier) @function)
(operator_declaration (custom_operator) @function)
(precedence_group_declaration (simple_identifier) @type)

(enum_entry name: (simple_identifier) @constant)

(class_body
  (property_declaration name: (pattern bound_identifier: (simple_identifier) @property)))
(enum_class_body
  (property_declaration name: (pattern bound_identifier: (simple_identifier) @property)))
(protocol_property_declaration
  name: (pattern bound_identifier: (simple_identifier) @property))

; Two words the grammar reads as names. As a name each is written in backquotes.

((simple_identifier) @keyword
 (#any-of? @keyword "defer" "fallthrough"))

; Argument labels, before the conventions.

(value_argument_label (simple_identifier) @property)

; Types. The grammar gives a type's name a node of its own but where it is read as an expression.

(type_identifier) @type
["Type" "Protocol"] @type

; Naming conventions: all-caps names are constants, other capitalised ones types, called too:
; `Text("a")` is a type's initializer.

((simple_identifier) @constant
 (#match? @constant "^_*[A-Z][A-Z\\d_]+$"))
((simple_identifier) @type
 (#match? @type "^_*[A-Z]"))

; Calls. `a[0]` is a call in the grammar too, and its name no function. In `a + f(1)` the grammar
; takes the whole sum as called, so the name is its last operand.

((navigation_suffix suffix: (simple_identifier) @keyword)
 (#eq? @keyword "init"))
((prefix_expression operation: "." target: (simple_identifier) @keyword)
 (#eq? @keyword "init"))
(call_expression
  [
    (simple_identifier) @function
    (navigation_expression
      suffix: (navigation_suffix suffix: (simple_identifier) @function))
    (prefix_expression target: [
      (simple_identifier) @function
      (navigation_expression
        suffix: (navigation_suffix suffix: (simple_identifier) @function))
    ])
    (_ rhs: [
      (simple_identifier) @function
      (navigation_expression
        suffix: (navigation_suffix suffix: (simple_identifier) @function))
    ])
    (nil_coalescing_expression if_nil: (simple_identifier) @function)
    (range_expression end: (simple_identifier) @function)
  ]
  (call_suffix [(value_arguments "(") (lambda_literal)]))

; Fields: `a.b`, and `.b`, an enum's case or a type's own value.

(navigation_suffix suffix: (simple_identifier) @property)
(prefix_expression operation: "." target: (simple_identifier) @property)

; Comments. Nothing inside a comment may be captured: C-e takes a comment's run for the whole
; comment (ADR 0111, step 6), and a test checks.

(comment) @comment
(multiline_comment) @comment
(shebang_line) @comment

; Literals. A string's text and quotes are a string, and the code in its `\(…)` is code.

(line_string_literal ["\"" (line_str_text) (str_escaped_char)] @string)
(multi_line_string_literal
  ["\"\"\"" "\"" (multi_line_str_text) (str_escaped_char)] @string)
[(raw_str_part) (raw_str_end_part) (regex_literal)] @string

[
  (integer_literal)
  (hex_literal)
  (oct_literal)
  (bin_literal)
  (real_literal)
  (boolean_literal)
  (nil_literal)
] @constant

; Keywords. A name spelled as one is a `simple_identifier`, whose words the grammar keeps apart.

[
  "actor"
  "any"
  "as"
  "associatedtype"
  "async"
  "await"
  "break"
  "case"
  "class"
  "continue"
  "deinit"
  "didSet"
  "do"
  "each"
  "enum"
  "extension"
  "for"
  "func"
  "get"
  "guard"
  "if"
  "import"
  "in"
  "indirect"
  "init"
  "is"
  "let"
  "macro"
  "operator"
  "precedencegroup"
  "protocol"
  "repeat"
  "return"
  "self"
  "set"
  "some"
  "struct"
  "subscript"
  "super"
  "switch"
  "typealias"
  "var"
  "while"
  "willSet"
  "yield"
  (as_operator)
  (catch_keyword)
  (default_keyword)
  (else)
  (throw_keyword)
  (throws)
  (try_operator)
  (where_keyword)
  (visibility_modifier)
  (function_modifier)
  (inheritance_modifier)
  (member_modifier)
  (mutation_modifier)
  (ownership_modifier)
  (property_behavior_modifier)
  (property_modifier)
] @keyword
(parameter_modifier ["borrowing" "consuming" "inout"] @keyword)
