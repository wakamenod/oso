; oso's definitions query for Go (ADR 0190, step 7): the defuns C-M-a, C-M-e and imenu go by.
;
; Written from the tags query of tree-sitter-go 0.25.0
; (https://github.com/tree-sitter/tree-sitter-go), MIT, Copyright (c) 2014 Max Brunsfeld.
; Cut to definitions. Each pattern captures the whole declaration as @definition.<kind> and its
; name as @name; a type is its whole `type` declaration, so that it starts at `type`. Where two
; patterns capture the same node, the first one wins.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(function_declaration
  name: (identifier) @name) @definition.function

(method_declaration
  name: (field_identifier) @name) @definition.method

(type_declaration
  (type_spec
    name: (type_identifier) @name
    type: (interface_type))) @definition.interface

(type_declaration
  [
    (type_spec
      name: (type_identifier) @name)
    (type_alias
      name: (type_identifier) @name)
  ]) @definition.class

; A test (ADR 0361): a mark beside its function's definition, by the rule of Go's `testing`: a name
; that goes on after the word with anything but a small letter. Whether the file is one that
; `go test` reads is told by its name, not here.
((function_declaration
  name: (identifier) @name
  parameters: (parameter_list
    .
    (parameter_declaration
      type: (pointer_type
        (qualified_type
          name: (type_identifier) @_type)))
    .)) @definition.test
  (#match? @name "^(?:Test|Fuzz)(?:[^\\p{Ll}]|$)")
  (#any-of? @_type "T" "F"))

((function_declaration
  name: (identifier) @name
  parameters: (parameter_list
    .
    ")")) @definition.test
  (#match? @name "^Example(?:[^\\p{Ll}]|$)"))
