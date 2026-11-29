; oso's highlight query for what C and C++ share (ADR 0192): C's query is this part, C++'s the
; cpp part and this one, the more specific first. Every pattern here compiles in both grammars,
; so it leaves out what C++'s grammar lacks (`macro_type_specifier`, `variadic_parameter` and
; the storage class `auto`).
;
; Written from the highlights query of tree-sitter-c 0.24.2
; (https://github.com/tree-sitter/tree-sitter-c), MIT, Copyright (c) 2014 Max Brunsfeld.
; Cut to oso's highlight classes: each capture names one, and what has none (variables,
; parameters, labels, a macro's body, punctuation, operators) stays plain. Of two captures with
; the same span the first pattern wins, a parent's and its child's too; otherwise an inner
; node's capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; The preprocessor: its directives and the names it defines or tests, before calls and
; constants, so that a `#define`'s name is a macro wherever it is defined.

[
  "#include"
  "#define"
  "#if"
  "#ifdef"
  "#ifndef"
  "#elif"
  "#elifdef"
  "#elifndef"
  "#else"
  "#endif"
  "defined"
  (preproc_directive)
] @macro

(preproc_def
  name: (identifier) @macro)
(preproc_function_def
  name: (identifier) @macro)
(preproc_ifdef
  name: (identifier) @macro)
(preproc_elifdef
  name: (identifier) @macro)

; Attributes: `[[nodiscard]]` and `__attribute__((unused))`, as Rust's are.

[
  (attribute_declaration)
  (attribute_specifier)
] @macro

; Function calls and declarations, before constants and fields: a called `MAX` is a function.

(call_expression
  function: (identifier) @function)
(call_expression
  function: (field_expression
    field: (field_identifier) @function))
(function_declarator
  declarator: (identifier) @function)
(function_declarator
  declarator: (field_identifier) @function)

; Constants: enumerators and all-caps names.

(enumerator
  name: (identifier) @constant)
((identifier) @constant
  (#match? @constant "^[A-Z][A-Z\\d_]+$"))
((field_identifier) @constant
  (#match? @constant "^[A-Z][A-Z\\d_]+$"))

; Fields

(field_identifier) @property

; Types

[
  (primitive_type)
  (sized_type_specifier)
  (type_identifier)
] @type

; Comments. Nothing inside a comment may be captured: C-e takes a comment's run for the whole
; comment (ADR 0111, step 6), and a test checks.

(comment) @comment

; Keywords. The ones in `unsigned long` are its type's.

[
  "_Alignas"
  "_Alignof"
  "_Atomic"
  "_Generic"
  "_Noreturn"
  "__asm__"
  "__extension__"
  "alignas"
  "alignof"
  "asm"
  "break"
  "case"
  "const"
  "constexpr"
  "continue"
  "default"
  "do"
  "else"
  "enum"
  "extern"
  "for"
  "goto"
  "if"
  "inline"
  "noreturn"
  "offsetof"
  "register"
  "restrict"
  "return"
  "sizeof"
  "static"
  "struct"
  "switch"
  "thread_local"
  "typedef"
  "union"
  "volatile"
  "while"
] @keyword

; Literals

[
  (string_literal)
  (system_lib_string)
  (char_literal)
] @string

[
  (number_literal)
  (true)
  (false)
  (null)
] @constant
