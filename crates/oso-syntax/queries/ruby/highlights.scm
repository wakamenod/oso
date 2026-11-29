; oso's highlight query for Ruby (ADR 0192).
;
; Written from the highlights query of tree-sitter-ruby 0.23.1
; (https://github.com/tree-sitter/tree-sitter-ruby), MIT, Copyright (c) 2016 Rob Rix.
; Cut to oso's highlight classes: each capture names one, and what has none (variables,
; parameters, punctuation, operators, an interpolation's delimiters) stays plain. A bare name
; stays plain too: with no locals query, a call is told from a variable only by a receiver or
; arguments. A string's text and delimiters are strings, so that the code in its interpolations
; is code. Of two captures with the same span the first pattern wins, a parent's and its
; child's too; otherwise an inner node's capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Visibility, before calls: `private def x` and `private_constant :X` are calls too, and of two
; patterns on one node the first wins.

((identifier) @keyword
  (#any-of? @keyword "private" "protected" "public" "private_constant" "module_function"))

; Method definitions and calls, before constants.

(method
  name: [(identifier) (constant) (operator) (setter)] @function)
(singleton_method
  name: [(identifier) (constant) (operator) (setter)] @function)
(alias
  name: [(identifier) (constant) (operator) (setter)] @function)
(alias
  alias: [(identifier) (constant) (operator) (setter)] @function)
(call
  method: [(identifier) (constant)] @function)

; Keywords

[
  "BEGIN"
  "END"
  "alias"
  "and"
  "begin"
  "break"
  "case"
  "class"
  "def"
  "defined?"
  "do"
  "else"
  "elsif"
  "end"
  "ensure"
  "for"
  "if"
  "in"
  "module"
  "next"
  "not"
  "or"
  "redo"
  "rescue"
  "retry"
  "return"
  "then"
  "undef"
  "unless"
  "until"
  "when"
  "while"
  "yield"
] @keyword

[
  (self)
  (super)
] @keyword

; Constants: all-caps ones of two characters or more are constants, others (`C` among them)
; name classes and modules.

((constant) @constant
  (#match? @constant "^[A-Z][A-Z0-9_]+$"))
(constant) @type

; Variables that are not local.

[
  (instance_variable)
  (class_variable)
  (global_variable)
] @property

; Symbols, and a hash's `key:`.

(hash_key_symbol) @property
[
  (simple_symbol)
  (bare_symbol)
] @constant
(delimited_symbol ":\"" @constant)
(delimited_symbol "\"" @constant)
(delimited_symbol (string_content) @constant)
(delimited_symbol (escape_sequence) @constant)

; Literals

[
  (integer)
  (float)
  (complex)
  (rational)
  (nil)
  (true)
  (false)
  (file)
  (line)
  (encoding)
] @constant

; tree-sitter-ruby 0.23.1 parses these as identifiers, not as its `file`, `line` and `encoding`
; nodes above.
((identifier) @constant
  (#any-of? @constant "__FILE__" "__LINE__" "__ENCODING__"))

; Strings, regular expressions, backtick commands and word arrays: their delimiters and text.

(string "\"" @string)
(subshell "`" @string)
(regex "/" @string)
(string_array "%w(" @string)
(string_array ")" @string)
(symbol_array "%i(" @constant)
(symbol_array ")" @constant)
(string_content) @string
(escape_sequence) @string
(character) @string
(heredoc_beginning) @string
(heredoc_content) @string
(heredoc_end) @string

; Comments, `=begin` blocks among them. Nothing inside a comment may be captured: C-e takes a
; comment's run for the whole comment (ADR 0111, step 6), and a test checks.

(comment) @comment
