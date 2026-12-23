; oso's highlight query for Python (ADR 0347).
;
; Written from the node types of tree-sitter-python 0.25.0
; (https://github.com/tree-sitter/tree-sitter-python), MIT. In oso's highlight classes: each
; capture names one, and what has none (variables, parameters, `self`, punctuation, operators)
; stays plain. Of two captures with the same span the first pattern wins, a parent's and its
; child's too; otherwise an inner node's capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Decorators: `@` and the name, not the arguments.

(decorator "@" @macro)
(decorator [
  (identifier) @macro
  (attribute attribute: (identifier) @macro)
  (call function: [
    (identifier) @macro
    (attribute attribute: (identifier) @macro)
  ])
])

; Declarations.

(function_definition name: (identifier) @function)
(class_definition name: (identifier) @type)

; Argument names, before the conventions.

(keyword_argument name: (identifier) @property)

; Types, where one is written as such: `x: int`, `-> a.B`, `list[int]`, `int | None`.

(type [
  (identifier) @type
  (attribute attribute: (identifier) @type)
  (binary_operator (identifier) @type)
])
(generic_type (identifier) @type)
(member_type (identifier) @type)

; Naming conventions: all-caps names are constants, other capitalised ones types, called too:
; `Path("a")` makes one.

((identifier) @constant
 (#match? @constant "^_*[A-Z][A-Z\\d_]+$"))
((identifier) @type
 (#match? @type "^_*[A-Z]"))

; Calls, and what is read of a value.

(call function: [
  (identifier) @function
  (attribute attribute: (identifier) @function)
])
(attribute attribute: (identifier) @property)

; Comments. Nothing inside a comment may be captured: C-e takes a comment's run for the whole
; comment (ADR 0111, step 6), and a test checks.

(comment) @comment

; Literals. A string's text and quotes are a string, and the code in an f-string's `{…}` is code.

[
  (string_start)
  (string_content)
  (string_end)
] @string

[
  (integer)
  (float)
  (true)
  (false)
  (none)
  (ellipsis)
] @constant

; Keywords. `match`, `case`, `type`, `print` and `exec` are these only where the grammar reads
; them so, and names elsewhere.

[
  "and"
  "as"
  "assert"
  "async"
  "await"
  "break"
  "case"
  "class"
  "continue"
  "def"
  "del"
  "elif"
  "else"
  "except"
  "exec"
  "finally"
  "for"
  "from"
  "global"
  "if"
  "import"
  "in"
  "is"
  "is not"
  "lambda"
  "match"
  "nonlocal"
  "not"
  "not in"
  "or"
  "pass"
  "print"
  "raise"
  "return"
  "try"
  "type"
  "while"
  "with"
  "yield"
] @keyword
