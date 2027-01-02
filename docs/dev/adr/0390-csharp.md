# 0390. C#

- Status: Accepted (the author, 2027-01-02). Steps 1 to 4 are built.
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
4. The server, after a trial, built in and off until the person turns it on (the author, 2027-01-02).

### The mode and colours, as built (step 2, 2027-01-02)

- **`Mode::CSharp`,** `C#` in the modeline, `csharp` in the configuration, for `.cs` and `.csx`. `csharp-mode` sets it by hand (reach `Look`). `.csproj`, `.props` and `.slnx` are XML already; `.sln`, `.razor` and `.cshtml` stay Fundamental.
- **The icon** is C#'s logo, Devicon's `csharp-plain`, in magenta (the author, 2027-01-01, by pictures; [ADR 0355](0355-marks-and-icons.md)).
- **Comments** are `//`. `'` and `"` pair.
- **Colours:** the code in a string's `{…}` is code, and every form of string is a string throughout. An attribute's name is a macro's. What starts with a capital before a `.` is a type: a property there reads the same, and only a server could tell.
  A word such as `record`, `from` or `when` is a keyword only where C# reads it as one. A directive's words are a macro's.
- **The outline** has the namespaces, types and delegates, methods, constructors, operators and indexers, properties, events with a body, and functions within functions. Each starts after its attributes. Fields are none.
- **Until a file is highlighted, the moves by defun** go by its lines: a type, a namespace or a delegate after its modifiers, and a method or a constructor that has a modifier and whose `(` is on the line. Others the tree finds.
- **Fences** tagged `csharp`, `cs` or `c#`, and Org blocks tagged `csharp` or `cs`.

### Indentation, as built (step 3, 2027-01-02)

- **As .NET's own formatter writes at its default settings,** four columns a level, by rules of oso's own over the text (`oso_core::indent::csharp`). `[modes.csharp]` and EditorConfig change the width.
- **Columns where they are sure:** a block's lines, its `{` and its `}`, also where the `{` stands on a line of its own; the elements of an initializer, an `enum` and a `switch` expression; a `case`, one level in from its `switch`, and its lines; a body with no braces;
  and what an attribute is on.
- **Shape elsewhere:** a line that goes on with a statement, or stands in `(` or `[`, keeps its distance from the line the statement starts on, as in LaTeX and Perl ([ADR 0389](0389-latex.md), [ADR 0391](0391-perl.md)). The cost is the same: `TAB` does not pull back such a line that stands too deep.
- **A `{` typed first on its line goes at once to where a new line with a `{` belongs,** in C# alone, as its usual style has the `{` there. `RET` after `void F()` goes one level in, as a body with no braces may follow, and the `{` would stay there.
  - It goes under its statement: a type's, a member's, an `if`'s, and an initializer's or a `switch` expression's too.
  - In `(` or `[` it goes under the line before it there, as for a lambda's body, an initializer or a pattern in an argument.
  - One that is an element itself, as `{ 1, 2 }` in an initializer, goes one level in with the other elements.
  - In a string or a comment it stays. So does a `[`, of a collection too, as `[` is no opener of a block.
  - `electric-indent-mode` off turns it off, and it undoes with the typing. `TAB` and a save keep the distance of a value's `{` that stands deeper, as the file may be written so.
- **These never move:** the lines of a string with the one that ends it, a directive, and a `goto`'s label.
- **Each branch of an `#if`** starts from what stood before it, and what follows the `#endif` goes on from the first one. So the lines after an `#else` are indented too, though they have no colours.
- **A file's own width comes first,** read from its text ([ADR 0392](0392-the-indentation-of-a-file-from-its-own-text.md)), as C#'s rules move lines.
- **Tried on public code,** 614 files and 162,136 lines: a first save moves 74 lines (0.05 %). At four columns throughout it was 2,503, of which 2,454 were in one file written mostly with two columns; that file keeps them, and 25 of its lines move. A second save moves none, which a random test holds too.
- `oso_core::indent::csharp` and `Editor::indent_typed_opener` join the public API.

### The server, as built (step 4, 2027-01-02)

`roslyn-language-server` 5.13.0-1.26514.10 (MIT, a prerelease) was tried with .NET's SDK 10.0.405 on a small project, in a sandbox with no network.

- **It is worth having:** two seconds after its start the project was loaded, and completion, hover, definitions and errors with types came in 6 to 180 ms. It took 540 to 650 MB.
- **Seen in the trial:**
  - Loading a project runs the steps of its project file, and one of them started a program.
  - It restored a project that was not restored, by itself, and tried the address that the project's `nuget.config` names. Its setting stops that.
  - **With its telemetry off** it stored the Mac's and the disk's serial number in a file in the home at its first start, and looked up an address on the network at every start. Which address was not seen, nor what it would send.
  - Told of no project, it gave nothing of use.
  - All of it ended with its client, in a quarter of a second.
- **Tried inside oso too** (2027-01-02), hidden and in the same sandbox: the project was loaded and not restored, and hover, a definition in another file, all references, a rename's preview, completion and an error as one types came as they should.
  - References and rename had failed in the trial before, with an error about the server's storage place. There the sandbox refused it the real home; inside oso it was given a home of its own, and both worked. So that was most likely the cause.
- **Read in its source:** every level of `--telemetryLevel` starts its telemetry library, `off` too, which only marks it as not opted in. No option against that was found.
- **So it is off** (the author, 2027-01-02) until `enabled = true` stands under `[lsp.servers.roslyn-language-server]` in the person's own configuration. Trusting a project says that one trusts its code, not that one agrees to what the server's maker
  collects. No other entry is off, and a project cannot turn it on.
  - **Installed, it is told of once in a run of oso,** at the first C# file of a trusted project, and each time `lsp-start` or `lsp-restart` asks for it. `*LSP*` has the longer words. Not installed, nothing is said at a visit.
  - **Turned on,** it starts at once where oso had looked for it. Without the key, a server that runs goes on until `lsp-restart`, as for every change to a server. `enabled = false` stops it, and oso says nothing more of it.
- **Turned on, it starts in trusted projects alone,** from `PATH`, then from `~/.dotnet/tools`, never from the project, with its telemetry off, `autoLoadProjects` on and its automatic restore off. `dotnet`, which it starts, gets
  `DOTNET_CLI_TELEMETRY_OPTOUT=1`, and `DOTNET_GENERATE_ASPNET_CERTIFICATE=false`, as it would else make a certificate in the login keychain at its first start. Never `--daemon-mode`, in which it outlives oso. The person's own `command` and `options` win, as for every server.
- Not tried: Windows and Linux, large solutions, .NET Framework and Unity.
- `oso_lsp::server::Refused` joins the public API: a gate may refuse without a word.

## Consequences

- A checkout has 30 MB more text.
- The grammar is C, which runs in oso's process on files nobody checked, as the others do ([ADR 0012](0012-tree-sitter.md)).
- A file whose parse takes too long is stopped by the parse limits, as in every language, and stays plain.
- The repair in tree-sitter changes only how a text that ends in more than 64 readings is finished. At a bump of tree-sitter it is looked at with the others.
- Of an `#if`'s branches, the grammar reads the first as code, and the rest, from the `#else` or `#elif` on, as one token. oso reads that text once more by the same grammar, up to 16 KB of it, so that every branch has its colours (2027-01-02): which one is compiled it does not
  know. With no class around them, a few words of members stay plain, as a property's `get`. Definitions in those branches are in no outline, and branches within such a branch stay plain but for the first, as does all of it in a fence.
