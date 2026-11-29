; oso's highlight query for Bash, zsh's files too (ADR 0192).
;
; Written from the highlights query of tree-sitter-bash 0.25.1
; (https://github.com/tree-sitter/tree-sitter-bash), MIT, Copyright (c) 2017 Max Brunsfeld.
; Cut to oso's highlight classes: each capture names one, and what has none (words, options
; such as `-f`, operators, a substitution's `$(` and `)`, an expansion's `${`, `}` and
; operators) stays plain. Where two patterns capture the same node, the first one wins; an
; inner node's capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Keywords, the declaration commands among them.

[
  "case"
  "do"
  "done"
  "elif"
  "else"
  "esac"
  "fi"
  "for"
  "function"
  "if"
  "in"
  "select"
  "then"
  "until"
  "while"
  "declare"
  "export"
  "local"
  "readonly"
  "typeset"
  "unset"
  "unsetenv"
] @keyword

; Commands and the functions defined.

(command_name) @function
(function_definition
  name: (word) @function)

; Variables: `$x`, `${x}`, `x=` and `$1`, `$@`, `$?`. In arithmetic the grammar reads a hex
; number (`$(( 0x1f ))`) as a variable's name, which none can be: it is a number, and comes
; first so that it wins.

((variable_name) @constant
  (#match? @constant "^0[xX][0-9a-fA-F]+$"))
(variable_name) @property
(special_variable_name) @property

; Literals. A double-quoted string's text is a string, and the code in its `$(…)`, `${…}`
; and `$x` is code. A heredoc's body is a string throughout, as the grammar hides the text
; before its first `$` in no node of its own: the commands and variables in its code are drawn
; over it.

(string
  "\"" @string)
(string
  (string_content) @string)
(translated_string
  "$" @string)
(raw_string) @string
(ansi_c_string) @string
(heredoc_start) @string
(heredoc_end) @string
(heredoc_body) @string

[
  (number)
  (file_descriptor)
] @constant

(comment) @comment
