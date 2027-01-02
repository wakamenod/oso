# 0390. C#

- Status: Accepted (the author, 2027-01-02). The grammar is in oso's tree, and no mode uses it yet.
- Date: 2027-01-02

## Context

The author asked for C#. A `.cs` file opens in Fundamental mode. C# is a large language: strings in strings (`$"{a["b"]}"`), raw strings with any number of quotes, a `<` that compares or opens a list of types, and `#if`.
A reader of oso's own, as GraphQL and Perl have, would do worst at just these.

**The published grammar,** `tree-sitter-c-sharp` 0.25.2 (MIT, of 2026-12-31), is kept by tree-sitter's own organisation. It was tried in a sandbox before it came into oso:

- It reads 614 files of three public projects, 6.9 MB, without an error.
- It adds 5.7 MB to the program.
- It needs two small repairs, below.

## Decision

- **C# gets its colours from `tree-sitter-c-sharp` 0.25.2,** built from oso's copy in `patches/`, with two repairs (the author, 2027-01-02). The author chose the grammar over a reader of oso's own.
  - **In its scanner:** what it reads ahead to tell a token ends after 512 characters.
  - **In oso's copy of tree-sitter,** and so for every grammar: at the text's end, the readings that are finished count toward its limit of 64, as the open ones do.
- **The rest of C# is steps of its own:** the mode with comments, pairs, moves and its logo in magenta as the icon; colours, outline and fences; indentation. A language server is not decided.

## Consequences

- A checkout has 30 MB more text.
- The grammar is C, which runs in oso's process on files nobody checked, as the others do ([ADR 0012](0012-tree-sitter.md)).
- A file whose parse takes too long is stopped by the parse limits, as in every language, and stays plain.
- The repair in tree-sitter changes only how a text that ends in more than 64 readings is finished. At a bump of tree-sitter it is looked at with the others.
- Of an `#if`'s branches, the grammar reads the first as code. What follows an `#else` stays plain.
