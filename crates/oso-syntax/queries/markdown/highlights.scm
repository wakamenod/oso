; oso's highlight query for Markdown's blocks (ADR 0111). The text inside them is the inline
; grammar's, which queries/markdown_inline highlights.
;
; Written from the block highlights query of tree-sitter-md 0.5.4
; (https://github.com/tree-sitter-grammars/tree-sitter-markdown), MIT, by MDeiml, itself
; from nvim-treesitter. Cut to oso's highlight classes: each capture
; names one, and what has none stays plain. A code block's content is plain here: a fence
; whose info string names Rust or TOML is highlighted with that grammar (document/fence.rs).
;
; Predicates: none.
;
; Headings of every level are drawn bold, their marks and every other faint (ADR 0351).

(atx_heading
  (inline) @heading)

(setext_heading
  (paragraph) @heading)

; A table's first row as strong text; its pipes, and the row under it, are marks.
(pipe_table_header
  (pipe_table_cell) @strong)

(pipe_table_header
  "|" @markup)

(pipe_table_row
  "|" @markup)

(pipe_table_delimiter_row) @markup

[
  (atx_h1_marker)
  (atx_h2_marker)
  (atx_h3_marker)
  (atx_h4_marker)
  (atx_h5_marker)
  (atx_h6_marker)
  (setext_h1_underline)
  (setext_h2_underline)
] @markup

(link_title) @string

(link_destination) @link

(link_label) @link

[
  (list_marker_plus)
  (list_marker_minus)
  (list_marker_star)
  (list_marker_dot)
  (list_marker_parenthesis)
  (thematic_break)
] @markup

[
  (block_continuation)
  (block_quote_marker)
] @markup

[
  (fenced_code_block_delimiter)
  (info_string)
] @markup

(backslash_escape) @string
