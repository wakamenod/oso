; oso's definitions query for Haskell (ADR 0375; ADR 0190, step 7).
;
; Written from the node types of tree-sitter-haskell 0.24.1
; (https://github.com/tree-sitter/tree-sitter-haskell), MIT.
;
; The grammar has a node for a function's signature and one for each of its equations. `defuns` makes
; them one, and drops those in a `let` or `where`: a pattern that says so would start at the node of
; all declarations, and look at every one again for each piece (ADR 0111).
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

(data_type name: (_) @name) @definition.type
(newtype name: (_) @name) @definition.type
(type_synonym name: (_) @name) @definition.type
(type_family name: (_) @name) @definition.type
(data_family name: (_) @name) @definition.type
(class name: (_) @name) @definition.interface
(instance name: (_) @name patterns: (_)? @name) @definition.implementation

(signature) @definition.function
(function) @definition.function
(bind) @definition.function
