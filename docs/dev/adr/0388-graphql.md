# 0388. GraphQL

- Status: Accepted (the author, 2027-01-01). Step 1 is built, and of step 2 the colours.
- Date: 2027-01-01

## Context

The author asked on 2027-01-01 for GraphQL, among six other kinds of files. A `.graphql` file opened in Fundamental mode.

**The published grammar,** `tree-sitter-graphql` 0.3.1 (MIT, of 2026-12-31), is one person's, begun in 2025. It was looked at and not run. The language is small, and oso already reads seven others line by line.

## Decision

- **`Mode::Graphql`** for `.graphql`, `.graphqls` and `.gql`; `graphql` in the configuration, and `graphql-mode` by hand (reach `Look`).
- **Comments:** `#`. **Pairs:** the brackets and `"`.
- **Moves by defun** stop at a definition at the line's start.
- **Colours and outline by a reader of oso's own,** `oso_core::graphql`, over the line reader that SQL and Groovy have. It adds no dependency.
  - **What a name is goes by its place:** a field before its `:` and a type after it in a schema; an argument and its value in a query. So a field may be called `type` or `on`.
  - **A definition's word** is a keyword. What it defines and every type are drawn as types, fields, arguments and `$x` as properties, `@x` as a macro, a spread fragment as a function, and an enum's values as constants.
  - **A line that starts at column 0 as a definition does** is one, whatever is still open before it, so one being typed spoils nothing below. Inside a `"""` text it is text.
  - **The outline** has the definitions by their words and names: `type Ship`, `extend type Ship`, `query Ships`, `directive @auth`. An operation with no word, `{ … }`, is not listed.
- **Indentation** by the rules in `indent/braces.rs` that SCSS and HCL have ([ADR 0386](0386-scss.md)), as Prettier writes, two columns a level. A line that starts with `|`, `&` or `@` goes one level in from what it adds to, and a description's
  lines stay. A pass may start only after a `}` at column 0: a description may start a line with `type of`.
- **Fences and Org blocks** tagged `graphql` or `gql`.
- **No server** (the author, 2027-01-01). The one there is runs the project's `graphql.config.js`, and a schema may be an address on the network.
- **The icon** is GraphQL's shape, drawn by oso with thicker lines, in magenta (the author, 2027-01-01, by pictures; [ADR 0355](0355-marks-and-icons.md)).

### Steps

1. All of the above.
2. GraphQL in JavaScript, TypeScript and TSX: its colours.

### In a script, as built (step 2, 2027-01-02)

- **Which template strings are in GraphQL:** `` gql`…` `` and `` graphql`…` ``, `` gql(`…`) `` and `` graphql(`…`) ``, and one after a comment `/* GraphQL */`. These are what the usual clients and code generators write. A name that the file gives to `gql` is not followed.
- **The colours are those of a `.graphql` file,** by the same reader, as a PHP heredoc's are of its language ([ADR 0366](0366-php.md)). The backquotes stay a string's. What a `${…}` holds keeps the script's colours.
- **One longer than 16 KB,** a fence's limit, stays a string.
- **A script with no GraphQL pays next to nothing.** The query that finds these strings would cost every script 14.6 % more work, counted in instructions over 117 files. So it runs only where `gql`, `graphql` or `GraphQL` stands in the piece or a little over 16 KB before it, and is
  compiled only then: 0.2 % is left. So a tag must start within 256 bytes before its string.
- **In `.js`, `.ts` and `.tsx` files and their kin, and in the scripts of a Vue component** (the author, 2027-01-02). In HTML's scripts and in a fence, a component's in one too, such text stays a string: what is nested there is read with no further nesting.
  - In a component they are found in the scripts' own trees ([ADR 0367](0367-vue.md)) and painted over what those give. One that its script's end cuts stays a string, and so does one in the template's expressions.
- Comments, moves, indentation and the outline are the script's own there.

## Consequences

- **Tried on public code,** 747 files and 5.0 MB of Saleor 3.22.0, graphql-js 17.2.0 and Apollo Kotlin 5.2.0, none of them in the repository: each ends outside everything, and as many definitions were found as words that start one.
  Reindenting moved none of the 44,189 lines of the first two, and 3,669 of the third's 150,564 (2.4 %), as 131 of its files fit four columns a level better. By the better of two and four for each file it would be 148; oso reads no width
  from a file's text, in any language. A second run moved none.
- The reader knows no schema, so a field that does not exist has its colour.
- `Mode::Graphql`, `sexp::Table::Graphql`, `oso_core::graphql`, `oso_core::indent::graphql`, `Language::Graphql` and `Icon::Graphql` join the public API, and `graphql` the layer of `cabal` in `guardrails/layers.txt`.

## Alternatives considered

- **`tree-sitter-graphql`:** above. Exact, and about 0.3 MB in the program.
- **A mode of its own for schemas and one for operations:** a file may hold both, and the same reader tells them apart.
