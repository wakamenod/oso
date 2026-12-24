; oso's definitions query for Dockerfiles (ADR 0349): the stages, each named by its `AS`, or by
; its image if it has none. A stage's node is its `FROM` line: `document/defuns.rs` says where it
; ends.

(from_instruction
  as: (image_alias) @name) @definition.module
(from_instruction
  (image_spec) @name) @definition.module
