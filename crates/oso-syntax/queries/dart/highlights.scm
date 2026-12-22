; oso's highlight query for Dart (ADR 0343).
;
; Written from the node types of tree-sitter-dart 0.3.0
; (https://github.com/nielsenko/tree-sitter-dart), MIT. In oso's highlight classes: each capture
; names one, and what has none (variables, parameters, punctuation, operators, an import's
; prefix, a string's `$`) stays plain. Of two captures with the same span the first pattern wins,
; a parent's and its child's too; otherwise an inner node's capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Annotations: `@` and the name, not the arguments.

(annotation "@" @macro)
(annotation name: (identifier) @macro)
(annotation name: (qualified_name (_) @macro))

; Declarations. A constructor's class is a type, and its own name a function.

(class_declaration name: (identifier) @type)
(mixin_application_class . (identifier) @type)
(mixin_declaration name: (identifier) @type)
(enum_declaration name: (identifier) @type)
(extension_declaration name: (identifier) @type)
(extension_type_name . (identifier) @type)
(type_alias (type_identifier) @type)
(type_parameter name: (type_identifier) @type)

(constructor_signature . name: (identifier) @type)
(constructor_signature name: (identifier) @function)
(constant_constructor_signature "const" . name: (identifier) @type)
(constant_constructor_signature name: (identifier) @function)
(factory_constructor_signature "factory" . name: (identifier) @type)
(factory_constructor_signature name: (identifier) @function)
(redirecting_factory_constructor_signature "factory" . name: (identifier) @type)
(redirecting_factory_constructor_signature name: (identifier) @function)
(redirecting_factory_constructor_signature target_constructor: (identifier) @function)
(primary_constructor name: (identifier) @function)
(extension_type_name (identifier) @function)

(function_signature name: (identifier) @function)
(getter_signature name: (identifier) @function)
(setter_signature name: (identifier) @function)

(enum_entry name: (identifier) @constant)

; Calls. A capitalised name called is a constructor's class.

((call_expression
  function: [
    (identifier) @type
    (instantiation_expression function: (identifier) @type)
  ])
 (#match? @type "^_*[A-Z]"))

(call_expression
  function: [
    (identifier) @function
    (member_expression property: (identifier) @function)
    (null_aware_member_expression property: (identifier) @function)
    (static_member_shorthand (identifier) @function)
    (instantiation_expression
      function: [
        (identifier) @function
        (member_expression property: (identifier) @function)
        (null_aware_member_expression property: (identifier) @function)
      ])
  ])
(cascade_call_expression property: (identifier) @function)
(constructor_invocation constructor: (identifier) @function)

; Fields and named arguments, before the conventions below.

(label (identifier) @property)
(super_formal_parameter name: (identifier) @property)
(field_formal_parameter name: (identifier) @property)
(field_initializer name: (identifier) @property)
(extension_type_representation name: (identifier) @property)
(declaration
  (initialized_identifier_list
    (initialized_identifier name: (identifier) @property)))
(declaration (identifier_list (identifier) @property))

; Naming conventions: all-caps names are constants, other capitalised ones types. A type in lower
; case is a built-in one, or an import's prefix, which stays plain.

((identifier) @constant
 (#match? @constant "^_*[A-Z][A-Z\\d_]+$"))

((identifier) @type
 (#match? @type "^_*[A-Z]"))

((type_identifier) @type
 (#match? @type "^_*[A-Z]"))
((type_identifier) @type
 (#any-of? @type "int" "double" "num" "bool" "dynamic"))
(void_type) @type
(type "Function" @type)
(function_type "Function" @type)

; Fields, after the conventions: `Limits.MAX` is a constant.

(declaration
  (static_final_declaration_list
    (static_final_declaration name: (identifier) @property)))
(member_expression property: (identifier) @property)
(null_aware_member_expression property: (identifier) @property)
(assignable_expression property: (identifier) @property)
(cascade_selector (identifier) @property)
(static_member_shorthand (identifier) @property)
(constant_pattern (identifier) "." (identifier) @property)

; Comments. Nothing inside a comment may be captured: C-e takes a comment's run for the whole
; comment (ADR 0111, step 6), and a test checks.

(comment) @comment
(documentation_comment) @comment
(script_tag) @comment

; Literals. A string's text and quotes are a string, and the code in its `${…}` or after its `$`
; is code; a raw string has none.

(string_literal_single_quotes
  ["'" "\"" (template_chars_single_single) (escape_sequence)] @string)
(string_literal_double_quotes
  ["'" "\"" (template_chars_double_single) (escape_sequence)] @string)
(string_literal_single_quotes_multiple
  ["'''" "'" "\"" (template_chars_single) (escape_sequence)] @string)
(string_literal_double_quotes_multiple
  ["\"\"\"" "'" "\"" (template_chars_double) (escape_sequence)] @string)
[
  (raw_string_literal_single_quotes)
  (raw_string_literal_double_quotes)
  (raw_string_literal_single_quotes_multiple)
  (raw_string_literal_double_quotes_multiple)
] @string

[
  (decimal_integer_literal)
  (hex_integer_literal)
  (decimal_floating_point_literal)
  (true)
  (false)
  (null_literal)
  (symbol_literal)
] @constant

; Keywords that are never names.

[
  "assert"
  "async"
  "async*"
  "break"
  "case"
  "catch"
  "class"
  "const"
  "continue"
  "default"
  "do"
  "else"
  "enum"
  "extends"
  "final"
  "finally"
  "for"
  "if"
  "in"
  "is"
  "new"
  "of"
  "rethrow"
  "return"
  "super"
  "switch"
  "sync*"
  "this"
  "throw"
  "try"
  "var"
  "while"
  "with"
] @keyword

; Keywords that may also be names, as `type` and `on` often are. The grammar gives such a name
; the same token inside its identifier, so each is a keyword only in the nodes that make it one.

(class_declaration
  ["abstract" "augment" "base" "inline" "interface" "mixin" "sealed"] @keyword)
(mixin_declaration ["augment" "base" "mixin" "on"] @keyword)
(enum_declaration "augment" @keyword)
(extension_declaration ["augment" "extension" "on"] @keyword)
(extension_type_declaration ["augment" "extension" "type"] @keyword)
(type_alias "typedef" @keyword)
(interfaces "implements" @keyword)
(variance_modifier ["inout" "out"] @keyword)

(library_name ["augment" "library"] @keyword)
(import_specification ["as" "deferred" "import"] @keyword)
(library_export "export" @keyword)
(combinator ["hide" "show"] @keyword)
(part_directive "part" @keyword)
(part_of_directive "part" @keyword)

(function_declaration "augment" @keyword)
(getter_declaration "augment" @keyword)
(setter_declaration "augment" @keyword)
(external_function_declaration "augment" @keyword)
(external_getter_declaration "augment" @keyword)
(external_setter_declaration "augment" @keyword)
(external_variable_declaration "augment" @keyword)
(member_declaration "augment" @keyword)
(method_declaration "augment" @keyword)
(top_level_variable_declaration ["augment" "late"] @keyword)
(declaration ["abstract" "covariant" "external" "late" "static"] @keyword)
(external "external" @keyword)
(native "native" @keyword)
(method_signature "static" @keyword)
(factory_constructor_signature "factory" @keyword)
(redirecting_factory_constructor_signature "factory" @keyword)
(getter_signature "get" @keyword)
(setter_signature "set" @keyword)
(operator_signature "operator" @keyword)

(formal_parameter ["covariant" "late"] @keyword)
(field_formal_parameter "late" @keyword)
(super_formal_parameter "late" @keyword)
(optional_formal_parameters "required" @keyword)
(named_parameter_types "required" @keyword)
(initialized_variable_declaration ["covariant" "late"] @keyword)

(for_statement ["await" "covariant" "late"] @keyword)
(for_element ["await" "covariant" "late"] @keyword)
(await_expression "await" @keyword)
(yield_statement "yield" @keyword)
(yield_each_statement "yield" @keyword)
(try_statement "on" @keyword)
(if_statement "when" @keyword)
(if_element "when" @keyword)
(switch_statement_case "when" @keyword)
(switch_expression_case "when" @keyword)
(type_cast "as" @keyword)
(cast_pattern "as" @keyword)
