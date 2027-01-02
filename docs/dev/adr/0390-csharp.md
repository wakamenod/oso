# 0390. C#

- Status: Accepted (the author, 2027-01-02). Steps 1 and 2 are built.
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

### Steps

1. The grammar, with its repairs.
2. The mode, its icon, colours, the outline and fences.
3. Indentation.

A language server is not decided.

### The mode and colours, as built (step 2, 2027-01-02)

- **`Mode::CSharp`,** `C#` in the modeline, `csharp` in the configuration, for `.cs` and `.csx`. `csharp-mode` sets it by hand (reach `Look`). `.csproj`, `.props` and `.slnx` are XML already; `.sln`, `.razor` and `.cshtml` stay Fundamental.
- **The icon** is C#'s logo, Devicon's `csharp-plain`, in magenta (the author, 2027-01-01, by pictures; [ADR 0355](0355-marks-and-icons.md)).
- **Comments** are `//`. `'` and `"` pair.
- **Colours:** the code in a string's `{…}` is code, and every form of string is a string throughout. An attribute's name is a macro's. What starts with a capital before a `.` is a type: a property there reads the same, and only a server could tell.
  A word such as `record`, `from` or `when` is a keyword only where C# reads it as one. A directive's words are a macro's.
- **The outline** has the namespaces, types and delegates, methods, constructors, operators and indexers, properties, events with a body, and functions within functions. Each starts after its attributes. Fields are none.
- **Until a file is highlighted, the moves by defun** go by its lines: a type, a namespace or a delegate after its modifiers, and a method or a constructor that has a modifier and whose `(` is on the line. Others the tree finds.
- **Fences** tagged `csharp`, `cs` or `c#`, and Org blocks tagged `csharp` or `cs`.

## Consequences

- A checkout has 30 MB more text.
- The grammar is C, which runs in oso's process on files nobody checked, as the others do ([ADR 0012](0012-tree-sitter.md)).
- A file whose parse takes too long is stopped by the parse limits, as in every language, and stays plain.
- The repair in tree-sitter changes only how a text that ends in more than 64 readings is finished. At a bump of tree-sitter it is looked at with the others.
- Of an `#if`'s branches, the grammar reads the first as code. What follows an `#else` stays plain.
