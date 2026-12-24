; oso's highlight query for Justfiles (ADR 0349).
;
; Written from the node types of codebook-tree-sitter-just 0.1.3
; (https://github.com/blopker/codebook-tree-sitter-just), MIT.
; Each capture names one of oso's highlight classes, and what has none (operators, brackets,
; a recipe's text, a backtick) stays plain: Bash's or a script's grammar paints those
; (`document/shell/just.rs`). A word such as `set` or `if` may be a name too, which the grammar tells.
; Where two patterns capture the same node, the first one wins; an inner node's capture paints
; over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

[
  "alias"
  "assert"
  "eager"
  "else"
  "export"
  "if"
  "import"
  "mod"
  "set"
  "unexport"
] @keyword

(recipe
  name: (identifier) @function)
(function_definition
  name: (identifier) @function)
(function_call
  name: (identifier) @function)
(alias
  name: (identifier) @function)
(module
  name: (identifier) @function)
(namepath
  (identifier) @function)

(attribute
  name: (identifier) @macro)
(keyword_argument
  name: (identifier) @property)
(setting
  name: (identifier) @property)
(assignment
  name: (identifier) @property)
(unexport
  name: (identifier) @property)
(parameter
  name: (identifier) @property)
; What is left is a variable asked for.
(identifier) @property

(boolean) @constant

(string) @string
(format_string) @string

(shebang) @comment
(comment) @comment
