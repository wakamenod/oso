# 0363. Groovy

- Status: Accepted (the author, 2026-12-26), with the answers to Q3 and Q4 below. All its steps are built.
- Date: 2026-12-26

## Context

The author asked on 2026-12-26 for Groovy, above all for Gradle's `build.gradle`. Such a file opened in Fundamental mode. Groovy also writes Jenkinsfiles, tests and scripts.
A `build.gradle.kts` is Kotlin's ([ADR 0359](0359-kotlin.md)).

The grammars were read about in their sources and metadata. Two servers were run in a sandbox with no network, on a small Gradle project written for it, all on 2026-12-26.

### The grammars

| Crate | State |
|---|---|
| `tree-sitter-groovy` 0.1.2 | Of 2024. Its README says it was put together in an hour. No licence file |
| `dekobon-tree-sitter-groovy` 0.9.0 | Precise and active, one main author. A parser of 16 MB of C, and a scanner of 7,933 lines written by hand, all to be read before oso ships them and again at each update |

### The servers, as tried

| | `hyperion-lsp` 0.8.5 | `gvy` 0.1.0-rc.1, not let run the build |
|---|---|---|
| Errors found in a `build.gradle` with three | **None** | The missing brace alone |
| Errors shown in a correct class | None | **A false one:** it does not know a Java class of the other module |
| Completion in `build.gradle` | One fixed list for each block, nothing after `tasks.` | None of Gradle's names |
| Memory | 660 to 790 MB | 560 to 660 MB |
| Tries at the network | None | None |

Whether `gvy` knows Gradle's names once it has run the project's build was not tried: Gradle speaks with a process of its own over a local socket, which the sandbox refused.

## Decision

- **`Mode::Groovy`** for `.gradle`, `.groovy`, `.gvy`, `.gy`, `.gsh`, `.jenkinsfile`, `Jenkinsfile` and `Jenkinsfile.release` or the like (an ending that oso knows comes first), and a
  first line that names `groovy`. `groovy` in the configuration and the protocol.
- **Comments, pairs and moves by expression** are Java's: `//`, `"` and `'`, and `$` in a name.
- **Moves by defun** stop at types and methods, and at a block that starts at the line's start, as `dependencies {` or `pipeline {`. A call with a closure inside a block, such as
  `stage('Test') {`, looks like a method and is none: a method has a type, `def` or a modifier before its name, or is a constructor.
- **Colours and outline by a reader of oso's own** (Q3), `oso_core::groovy`, over the line reader that XML and SQL have. The outline has a build file's blocks and tasks, a Jenkinsfile's
  stages, and classes and methods.
  - **In an outline a block is a call with a closure** that starts a statement, two levels deep: `android`, `defaultConfig`. `task a`, `tasks.register('a')`,
    `create('a')` and `stage('a')` are listed under that name, at any depth of blocks. What is in a method's body is not listed.
    One whose name is not a plain string, as `stage("Build ${x}")`, is a block like any other: `stage`, two levels deep.
  - **A `/` starts a string** where a value may stand and another `/` closes it on the line; else it divides.
  - **A call without brackets,** `id 'java'`, is told by its place: a name that starts a statement, with a string, a number or a name after it. A type is told by its capital letter, and a constant by being all in capitals.
- **No language server is built in** (Q4). A person can name one in their configuration; `daily-use.md` says how.
- **Indentation** by oso's own rules, four columns, as Gradle's own examples, over the pieces the reader gives.
  - **All goes one level in:** what a bracket holds, and the further lines of a statement. Nothing is lined up with what is above it.
  - **A `case`** goes one level in from its `switch`, and its lines one more.
  - **A statement after a label,** as a test's `when:`, may stand at the label's column or one level in, and stays where it is (the author, 2026-12-27): projects write both, and reindenting on save would else change a whole file. From any other column it goes to where the first one after the label stands. The next label and the block's closer go to the label's column and the block's.
  - **A line in a string over lines** keeps its indentation.

### Steps

1. The mode, names, comments, pairs and moves.
2. The reader: colours, outline, and fences and Org blocks tagged `groovy`, `gradle` or `jenkinsfile`.
3. Indentation.

## Answers

- **Q3, colours:** a reader of oso's own (the author, 2026-12-26).
- **Q4, the server:** none built in (the author, 2026-12-26), after the try. One found none of three errors, the other puts a false error in correct code, and both take over 550 MB.
  A small completion of Gradle's own names could come later, if the author misses it.
- **The icon:** a star's outline in light blue, drawn for oso (the author, 2026-12-27). At the size of a letter, the writing in Devicon's Groovy logo cannot be read.

## Consequences

- A line that starts with `+` or `-` outside brackets starts a statement, as Groovy reads it.
- No errors, completion or jumps in Groovy files. In a trusted Java project `jdtls` still marks a broken `build.gradle` (ADR 0356).
- What the reader takes a `/` for will be wrong at times, for that line alone. A `/…/` string over lines reads as code, and to moves by expression every one does.
- A name alone in a string's `${…}` or after its `$` is drawn as plain text, as in Kotlin.
- `Mode::Groovy`, `sexp::Table::Groovy`, `oso_core::groovy`, `oso_core::indent::groovy`, `DefunKind::Block`, `Language::Groovy` and `Icon::Groovy` join the public API.

## Alternatives considered

- **`dekobon-tree-sitter-groovy`:** more exact, for perhaps 4 MB more in the program and nearly 8,000 lines of C to check.
- **Gradle's server in Microsoft's extension:** it talks to that extension alone, and needs a run of Gradle for what it knows.
- **`groovy-language-server`:** no release, and it knows neither Gradle's words nor the project's libraries.
- **Apache Groovy's own server:** no release has it yet. To be looked at again then.
