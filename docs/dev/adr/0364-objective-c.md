# 0364. Objective-C

- Status: Accepted (the author, 2026-12-26), with the answers below. All its steps are built.
- Date: 2026-12-26

## Context

The author asked on 2026-12-26 for Objective-C. A `.m` or `.mm` file opened in Fundamental mode, and a header in C++ mode ([ADR 0192](0192-c-c-plus-plus-ruby-and-bash.md)).

- **The grammar** `tree-sitter-objc` 3.0.2 (read about, not run) has open reports of texts of 12 bytes that keep its parser busy without end, and of errors at what most of Apple's
  headers have: `NS_ASSUME_NONNULL_BEGIN`, `NS_ENUM`, a macro before `@interface`. It reads no C++, so it does not cover `.mm`.
- **The server:** `clangd` and `sourcekit-lsp` use the same engine. The second one knows an Xcode project through the binding that Swift's step made
  ([ADR 0346](0346-swift.md)), and a Swift package's Objective-C parts.

## Decision

- **`Mode::ObjectiveC`** for `.m` and `.mm`, `objc` in the configuration and `objc-mode` by hand. One mode serves Objective-C++ too. The protocol's name is `objective-c` for `.m`, and
  `objective-cpp` for the others.
- **A `.m` file whose text says another language is Fundamental:** MATLAB, Octave, Mercury and Mathematica write `.m` files too. In its first 4 KiB a line starts with `%`,
  `function`, `classdef`, `:-` or `(*`, and none with `#import`, `#include`, `//`, `/*` or `@`.
- **A `.h` file by its text** (Q6): it stays C++, unless a line of its first 16 KiB starts with `#import`, `@import`, `@interface`, `@protocol`, `@class` or `NS_ASSUME_NONNULL_BEGIN`.
  This changes ADR 0192's rule that `.h` is C++, which the author chose on 2026-11-29.
- **Both are read as a first line's `#!` is:** from the text in memory, once, when it is loaded or written under a new name, and never where the file may hold secrets, whose mode must not
  tell of its text. A mode set by hand stays when the file is read again.
- **Comments, pairs and moves by expression** are C's.
- **Moves by defun** stop at `@interface`, `@implementation` and `@protocol`, each up to its `@end`, at the methods in them, and at C's functions, which may stand among the methods. A macro
  alone on its line, as `API_AVAILABLE(ios(13.0))`, belongs to what is below it.
- **Colours and outline by a reader of oso's own** (Q5), `oso_core::objc`, a line at a time from a state of a fixed size.
  - **In an outline** are classes, categories, protocols and their methods, C's functions with a body, `struct`, `union` and `enum` with a body or its `typedef`'s name, `NS_ENUM` and the like, and
    C++'s classes and namespaces. A method is listed as it is written, `setObject:(id)a forKey:`.
  - **What a message says** is a function's name: in `[…]`, a name before a `:`, or the last one before the `]`.
  - **Each branch of an `#if`** starts with the brackets the first one did, and a class with none, so what one of those leaves open spoils nothing after it.
- **`sourcekit-lsp`** (Q7), which oso has for Swift: one server for the files of both in a project. It starts for a trusted project alone.
- **Indentation** by C++'s rules ([ADR 0215](0215-indenting-ruby-c-c-plus-plus-and-bash.md)), four columns, with what is Objective-C's own (the author, 2026-12-27):
  - **A message and a method over lines** line up by their colons.
  - **When the first part starts a line of its own,** the next ones go to its column.
  - **A `case`** goes one level in from its `switch`, and its lines one more. In C and C++ it stays at the `switch`.
  - **A block's lines** go one level in from the line the block starts on.

### Steps

1. The mode, names, the rule for `.m`, comments, pairs and moves.
2. The reader: colours, outline, fences and Org blocks.
3. Indentation.
4. The server.
5. The rule for `.h`.

The rule for `.h` is last, as a header has colours, indentation and `clangd` in C++ mode, and would lose each until its step.

## Answers

- **Q5, colours:** a reader of oso's own (the author, 2026-12-26).
- **Q6, headers:** by their text (the author, 2026-12-26).
- **Q7, the server:** `sourcekit-lsp` (the author, 2026-12-26).
- **The icon:** an `@` in blue, drawn for oso (the author, 2026-12-27). Objective-C's own words start with it, and at the size of a letter the writing in Devicon's logo cannot be read.

## Consequences

- **The rule for `.h`** is the author's choice (Q6, 2026-12-26). That it passes over comments is oso's own refinement of it. Tried on 2026-12-27 on the macOS SDK:
  - Of 6,386 headers of its frameworks, 3,840 are Objective-C by it. **It misses** 5 that have some of Objective-C far down, none of them a class.
  - **It takes, with no Objective-C of their own,** 296 of these for an `#import` alone: 252 hold nothing but imports and macros, and 44 have C or C++ in them. The mode reads both. Without a look at comments it
    would also take 45 that only speak of a class.
  - Of 3,099 headers in `usr/include` it takes 9, two of which are C with an `#import`.
- A header with only C in it, in an Objective-C project, opens as C++.
- A list of files knows only names, so it shows a MATLAB file as Objective-C.
- `#pragma mark` is coloured but not in the outline: moves by defun would stop at it.
- What a macro stands for is not known: a class or a function that one writes is not listed.
- A trusted project that has a `.m` or `.mm` file runs its code once one is opened, as a Swift package's does, also if it was trusted before this step.
- With no compile flags the server guesses them, and holds back the errors it finds (read from its source).
- A header with only C in it is C++'s, so a project may run `clangd` beside `sourcekit-lsp`.
- Where only a name is known, as in a list of files, a `.h` is C++.
- `@interface`, `@property`, a method and `@end` go to column 0. A class's variables in `{ }` go one level in, and `@private` and its kin to the `{`'s column, which is oso's own choice, not asked about.
- Lines in `@{ }` and `@[ ]` go one level in from the line the opener ends, which is oso's own choice too.
- A part whose name is too long for the colons goes as far left as it can: a method's to column 0, a message's to the column of its line.
- After `RET` in a message the next part's name is not known, so the line starts under the first one's; `TAB` lines it up once the name is typed.
- A line that starts with `- (` at column 0 is taken for a method, and stays there.
- The rules, tried on 2026-12-27 on 41,582 lines of public `.m` and `.mm` files, change 2,612 of them, where C++'s own change 8,499.
- `Mode::ObjectiveC`, `sexp::Table::ObjectiveC`, `Icon::ObjectiveC`, `oso_core::objc`, `oso_core::indent::objc` and `Language::ObjectiveC` join the public API.

## Alternatives considered

- **`tree-sitter-objc`** (Q5): exact on plain `.m` files, but see above. It adds some 5 MB to the program, a guess from its tables.
- **`.h` stays C++** (Q6): simple, but nearly every Objective-C header opens in the wrong mode.
- **`clangd`** (Q7): it keeps an index of its own, but knows an Xcode project only by a file that Xcode does not write.
