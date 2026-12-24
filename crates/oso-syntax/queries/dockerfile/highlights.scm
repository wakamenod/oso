; oso's highlight query for Dockerfiles (ADR 0349).
;
; Written from the node types of tree-sitter-containerfile 0.9.2
; (https://github.com/wharflab/tree-sitter-containerfile), MIT.
; Each capture names one of oso's highlight classes, and what has none (paths, options such as
; `--from`, unquoted values, a shell command's text) stays plain: Bash's grammar paints the
; commands (`document/shell.rs`). Where two patterns capture the same node, the first one wins;
; an inner node's capture paints over an outer one's.
;
; Predicates: only #eq?, #match? and #any-of? (a unit test checks).

; Instructions.

[
  "FROM"
  "AS"
  "RUN"
  "CMD"
  "LABEL"
  "EXPOSE"
  "ENV"
  "ADD"
  "COPY"
  "ENTRYPOINT"
  "VOLUME"
  "USER"
  "WORKDIR"
  "ARG"
  "ONBUILD"
  "STOPSIGNAL"
  "HEALTHCHECK"
  "NONE"
  "SHELL"
  "MAINTAINER"
  "CROSS_BUILD"
] @keyword

; What a stage starts from, and its name.

(image_name) @type
[
  (image_tag)
  (image_digest)
] @constant
(image_alias) @function

; The names given values, a quoted label's too, and variables.

(arg_pair
  name: (_) @property)
(env_pair
  name: (_) @property)
(label_pair
  key: (_) @property)
(variable) @property

; Literals.

[
  (double_quoted_string)
  (single_quoted_string)
  (json_string)
] @string

(expose_port) @constant

; Heredocs. The body is a string, but for one that is a RUN's whole command, which is a script:
; the command then has text besides its marker. A command too long for a predicate reads as empty.

(heredoc_marker) @string
(heredoc_end) @string
(copy_instruction
  (heredoc_block
    (heredoc_content) @string))
(add_instruction
  (heredoc_block
    (heredoc_content) @string))
(run_instruction
  (shell_command) @_command
  (heredoc_block
    (heredoc_content) @string)
  (#match? @_command "^($|[^<]|<[^<]|<<\\S+\\s+\\S)"))

(comment) @comment
