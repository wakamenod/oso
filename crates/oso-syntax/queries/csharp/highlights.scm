; oso's highlight query for C# (ADR 0390).
;
; Written from the node types of tree-sitter-c-sharp 0.25.2
; (https://github.com/tree-sitter/tree-sitter-c-sharp), MIT. In oso's highlight classes: each
; capture names one, and what has none (variables, parameters, namespaces, punctuation, operators)
; stays plain. Of two captures with the same span the first pattern wins, a parent's and its
; child's too; otherwise an inner node's capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Attributes: the name, not the brackets nor the arguments.

(attribute name: (identifier) @macro)
(attribute name: (generic_name (identifier) @macro))
(attribute name: (qualified_name name: (identifier) @macro))
(attribute_argument name: (identifier) @property)

; Declarations. A constructor's name is its class's.

(class_declaration name: (identifier) @type)
(struct_declaration name: (identifier) @type)
(interface_declaration name: (identifier) @type)
(enum_declaration name: (identifier) @type)
(record_declaration name: (identifier) @type)
(union_declaration name: (identifier) @type)
(delegate_declaration name: (identifier) @type)
(constructor_declaration name: (identifier) @type)
(destructor_declaration name: (identifier) @type)
(type_parameter name: (identifier) @type)

(method_declaration name: (identifier) @function)
(local_function_statement name: (identifier) @function)

(enum_member_declaration name: (identifier) @constant)
(field_declaration
  (modifier "const")
  (variable_declaration (variable_declarator name: (identifier) @constant)))
(local_declaration_statement
  (modifier "const")
  (variable_declaration (variable_declarator name: (identifier) @constant)))

(property_declaration name: (identifier) @property)
(record_declaration
  (parameter_list (parameter name: (identifier) @property)))
(event_declaration name: (identifier) @property)
(field_declaration
  (variable_declaration (variable_declarator name: (identifier) @property)))
(event_field_declaration
  (variable_declaration (variable_declarator name: (identifier) @property)))

; Calls, by themselves and after a `.` or a `?.`. `nameof` is a word of the language, though it is read as a name.

((invocation_expression function: (identifier) @keyword)
 (#eq? @keyword "nameof"))
(invocation_expression function: (identifier) @function)
(invocation_expression function: (generic_name (identifier) @function))
(invocation_expression
  function: (member_access_expression name: (identifier) @function))
(invocation_expression
  function: (member_access_expression name: (generic_name (identifier) @function)))
(invocation_expression
  function: (member_binding_expression name: (identifier) @function))
(invocation_expression
  function: (member_binding_expression name: (generic_name (identifier) @function)))

; Types, where the grammar takes only one.

(_ type: (identifier) @type)
(_ returns: (identifier) @type)
(base_list (identifier) @type)
(primary_constructor_base_type type: (identifier) @type)
(type_argument_list (identifier) @type)
(generic_name . (identifier) @type)
(as_expression right: (identifier) @type)
(is_expression right: (identifier) @type)
(type_parameter_constraints_clause . (identifier) @type)
(union_case_list (identifier) @type)
(using_directive name: (identifier) @type)

(_ type: (qualified_name name: (identifier) @type))
(_ returns: (qualified_name name: (identifier) @type))
(base_list (qualified_name name: (identifier) @type))
(type_argument_list (qualified_name name: (identifier) @type))
(_ type: (alias_qualified_name name: (identifier) @type))

(predefined_type) @type

; What follows a `.`, and the names of an object that is made or matched.

(member_access_expression name: (identifier) @property)
(member_binding_expression name: (identifier) @property)
(initializer_expression
  (assignment_expression left: (identifier) @property))
(with_initializer (identifier) @property)
(subpattern (identifier) @property)
(labeled_statement . (identifier) @property)
(goto_statement (identifier) @property)

; What stands before a `.` and starts with a capital is nearly always a type, or a property that reads like one.

((member_access_expression expression: (identifier) @type)
 (#match? @type "^_*[A-Z]"))

; Comments. Nothing inside a comment may be captured: C-e takes a comment's run for the whole
; comment (ADR 0111, step 6), and a test checks. What an `#else` holds is one token that no one reads.

[
  (comment)
  (documentation_comment)
] @comment

; Literals. In an interpolated string its text alone, and what formats a value.

[
  (character_literal)
  (raw_string_literal)
  (string_literal)
  (verbatim_string_literal)
  (interpolation_start)
  (interpolation_quote)
  (string_content)
  (interpolation_format_clause)
] @string
(interpolated_string_expression "\"" @string)
(interpolated_string_expression (escape_sequence) @string)

[
  (boolean_literal)
  (integer_literal)
  (null_literal)
  (real_literal)
] @constant

; Directives: the `#` with its word. The names that `#define` and `#if` take are constants.

"#" @macro
(preproc_if "if" @macro)
(preproc_endif "endif" @macro)
(preproc_region "region" @macro)
(preproc_endregion "endregion" @macro)
(preproc_define "define" @macro)
(preproc_undef "undef" @macro)
(preproc_error "error" @macro)
(preproc_warning "warning" @macro)
(preproc_line ["line" "hidden"] @macro)
(preproc_pragma ["pragma" "warning" "disable" "restore" "checksum"] @macro)
(preproc_nullable
  ["nullable" "enable" "disable" "restore" "annotations" "warnings"] @macro)
(preproc_define (preproc_arg) @constant)
(preproc_undef (preproc_arg) @constant)
(preproc_if condition: (identifier) @constant)
(preproc_if condition: (_ (identifier) @constant))
(preproc_if condition: (_ (_ (identifier) @constant)))
(preproc_if condition: (_ (_ (_ (identifier) @constant))))
(preproc_pragma (identifier) @constant)
(shebang_directive) @comment

; Keywords. A word such as `record`, `when` or `where` is one only where the grammar reads it so; elsewhere it is an
; identifier, which may hold the same token: so these are captured in what they belong to.

[
  (modifier)
  (implicit_type)
  "this"
  "as"
  "base"
  "break"
  "case"
  "catch"
  "checked"
  "class"
  "continue"
  "default"
  "delegate"
  "do"
  "else"
  "enum"
  "event"
  "explicit"
  "extern"
  "finally"
  "for"
  "foreach"
  "goto"
  "if"
  "implicit"
  "in"
  "interface"
  "is"
  "lock"
  "namespace"
  "new"
  "operator"
  "out"
  "params"
  "ref"
  "return"
  "sizeof"
  "stackalloc"
  "static"
  "struct"
  "switch"
  "throw"
  "try"
  "typeof"
  "unchecked"
  "unsafe"
  "using"
  "while"
] @keyword

(accessor_declaration name: ["add" "get" "init" "remove" "set"] @keyword)
(and_pattern "and" @keyword)
(or_pattern "or" @keyword)
(negated_pattern "not" @keyword)
(await_expression "await" @keyword)
(foreach_statement "await" @keyword)
(using_statement "await" @keyword)
(local_declaration_statement "await" @keyword)
(extern_alias_directive "alias" @keyword)
(extension_declaration "extension" @keyword)
(fixed_statement "fixed" @keyword)
(calling_convention ["managed" "unmanaged"] @keyword)
(record_declaration "record" @keyword)
(union_declaration "union" @keyword)
(ref_type "readonly" @keyword)
(scoped_type "scoped" @keyword)
(type_parameter_constraint ["allows" "notnull" "unmanaged"] @keyword)
(type_parameter_constraints_clause "where" @keyword)
(using_directive "global" @keyword)
(when_clause "when" @keyword)
(catch_filter_clause "when" @keyword)
(with_expression "with" @keyword)
(yield_statement "yield" @keyword)

(from_clause "from" @keyword)
(group_clause ["by" "group"] @keyword)
(join_clause ["equals" "join" "on"] @keyword)
(join_into_clause "into" @keyword)
(let_clause "let" @keyword)
(order_by_clause ["ascending" "descending" "orderby"] @keyword)
(query_expression "into" @keyword)
(select_clause "select" @keyword)
(where_clause "where" @keyword)
