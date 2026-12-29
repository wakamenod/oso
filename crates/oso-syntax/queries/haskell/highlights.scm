; oso's highlight query for Haskell (ADR 0375).
;
; Written from the node types of tree-sitter-haskell 0.24.1
; (https://github.com/tree-sitter/tree-sitter-haskell), MIT. In oso's highlight classes: each
; capture names one, and what has none (variables, parameters, modules, punctuation, operators)
; stays plain. Of two captures with the same span the first pattern wins, a parent's and its
; child's too; otherwise an inner node's capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Comments. Nothing inside a comment may be captured (ADR 0111, step 6).

[
  (comment)
  (haddock)
] @comment
((cpp) @comment
 (#match? @comment "^#!"))

; What the compiler and the preprocessor read first. The grammar takes an `#else` with all the code
; up to its `#endif` for one node and reads none of it, so that stays plain.

((cpp) @plain
 (#match? @plain "^#[ \\t]*el"))

[
  (cpp)
  (pragma)
] @macro

; Declarations. A name bound without parameters is a function's only outside of `let` and `where`. No
; pattern starts at the node of all declarations: it would look at every one again for each piece
; (ADR 0111).

(signature name: (variable) @function)
(signature names: (binding_list (variable) @function))
(function name: (variable) @function)
(function (infix operator: (infix_id (variable) @function)))
(local_binds (bind name: (variable) @plain))
(bind name: (variable) @function)
(field_name (variable) @property)

; Calls.

(apply function: (variable) @function)
(apply function: (qualified id: (variable) @function))
(infix_id (variable) @function)
(infix_id (qualified id: (variable) @function))

; Template Haskell and quasi-quotes.

(quoter) @macro
(quasiquote_body) @string

; Types and the constructors that make their values.

((constructor) @constant
 (#any-of? @constant "True" "False"))
[
  (constructor)
  (name)
  (star)
] @type

; Literals.

[
  (char)
  (string)
] @string
[
  (float)
  (integer)
] @constant

; Keywords.

[
  (calling_convention)
  "anyclass"
  "as"
  "case"
  "cases"
  "class"
  "data"
  "default"
  "deriving"
  "do"
  "else"
  "export"
  "family"
  "forall"
  "foreign"
  "hiding"
  "if"
  "import"
  "in"
  "infix"
  "infixl"
  "infixr"
  "instance"
  "let"
  "mdo"
  "module"
  "newtype"
  "of"
  "pattern"
  "qualified"
  "rec"
  "role"
  "stock"
  "then"
  "type"
  "via"
  "where"
] @keyword
