# 0365. `M-.` goes on to the implementation

- Status: Accepted (the author, 2026-12-26), with the choices under "The author's choices"
- Date: 2026-12-26

## Context

[ADR 0138](0138-language-servers.md) gives `M-.` (`lsp-find-definition`), and
[ADR 0316](0316-go-to-implementation.md) gives `lsp-find-implementation`, with no key. Reading Go, a call
through an interface leads to the interface, and the implementation then has to be looked for again. The
author wants to get there in one go (2026-12-26).

### The author's choices

- **`M-.` itself goes on.** From an interface's method with one implementation it goes straight there. With
  several, the list opens, the interface in it too. `C-u M-.` goes to the definition alone. No new key:
  `C-M-.` was offered and not taken.
- **Mocks do not count:** implementations in test files and in files marked as generated. If one real
  implementation is left, `M-.` goes there. In the list, the mocks stand at the lower end.

### What servers answer

Tried on small projects on 2026-12-26:

- gopls 0.24.0 answers `textDocument/implementation` on a *concrete* method with the interface methods it
  satisfies, and on an interface's method with the implementations and the same method of other interfaces.
- rust-analyzer 1.96.0 answers a trait's method with every `impl` of it. For a method with a default body,
  called on a type that does not override it, that is another type's body.
- clangd answers the overrides, and nothing for a method no one overrides.
- sourcekit-lsp answers the *definition* of a call through a protocol with the protocol's method and its
  implementations at once.
- typescript-language-server answers a concrete method with itself.
- Java's and Kotlin's servers were not installed, so not tried.

So an answer alone does not tell that the definition was an interface's method.

## Decision

### When it goes on

- **The syntax at the definition decides.** oso goes on from a method declared **with no body**: in a Go
  interface, a Rust trait, a Java or Kotlin interface, a TypeScript interface or object type (a method, or a
  property of a function type) or a Swift protocol; an `abstract` one of Java, Kotlin and TypeScript; and a
  pure virtual one of C++. `oso_syntax::Document::declares_only` says so from the tree.
- **Anything else is as before:** a concrete method; a method with a body, a trait's default or a virtual one
  too, since that code runs and the server cannot say which one does; and an interface's name.
- **On the method's own declaration** it goes on too.
- **Only from an interface of the project:** a file in the server's root, not in `node_modules` and no `.d.ts`.
  From a library's, `M-.` stops there as before: Go's `error` had 103 implementations in a small program,
  and a list of them would stand between the person and the text they get today.
  `lsp-find-implementation` lists them.
- **The person's only.** The agent's `M-.` stays as it is, and `lsp-find-implementation` is its own.

### Where it goes

- oso asks for the implementations at the call. A definition answered with several places, one of them such a
  method, has them already, and nothing more is asked.
- Each place is *real*, a *declaration* (another such method) or a *mock*. One real: there, and the echo area
  says `The one implementation; C-u M-. goes to its declaration`. Several: the list `Implementations:`, the
  real ones first, then the method and other declarations, then the mocks, rows of one file together as
  before. None: the definition, and with mocks the echo area says
  `Implemented only in test or generated files`.
- **A test,** by its path from the server's root: `_test.go`; a Rust `tests` directory, `tests.rs`, `*_test.rs`
  and `*_tests.rs`, and a `#[cfg(test)]` module; for Java and Kotlin `src/test`, `src/*Test`, and names that end
  with `Test` or `Tests`; `*.test.*`, `*.spec.*`, `__tests__` and `__mocks__`; Swift's `Tests`; and for C++ `test` and
  `tests` directories, `*_test.*`, `*_tests.*` and `*_unittest.*`.
- **A generated file,** by its first 8 KiB: Go's line `// Code generated … DO NOT EDIT.`; elsewhere a comment
  with `@generated`, `do not edit` or `do not modify by hand`, in any case, or Java's `@Generated`.

### Speed

- The implementations are asked for only once the definition is known to be such a method. Asking for both at
  once would have the server search for them at every `M-.`.
- The definition is looked at on a thread of its own, `oso-onward`: one read, and a parse only of a text that
  holds the language's word for such a type. It gets 500 ms, and the implementations 2 s from the
  definition's answer. Past either, or when the server fails, `M-.` goes to the definition; past the 2 s the
  echo area says `The implementations took too long`.
- Nothing moves until it is decided: one jump, and `M-,` goes back to the call in one step. A person who
  moved, typed or opened a prompt meanwhile is not moved, and a newer ask for places takes its place.
- A look reads at most 64 files, 2 MiB of each and 16 MiB in all, each reached as a list's row reaches it.
  A file that may hold secrets is not read. A place not read counts by its path alone.

### Tests

- `oso-syntax`: each language's methods, what looks like one, and Rust's test modules.
- `oso`: the order and the counting, the paths and marks of mocks, the look on files, a prefix argument.
- End to end (`tests/e2e/lsp_onward.rs`), against the fake server: one, several, only mocks, a failure, a slow
  server, a person who moved on, and the agent's.

## Changes to accepted ADRs

The passages stay in their ADRs as written; what holds now follows them. The status lines of ADR 0138 and
ADR 0316 gain `amended by 0365`.

- [ADR 0138](0138-language-servers.md), "Go to definition and back": `M-.` goes to the definition. Now: so it
  does, but for the person it goes on from an interface's method, as this ADR says.
- [ADR 0316](0316-go-to-implementation.md), "The command", Q1: "`M-x` only". The author answered it on
  2026-12-14. The command still has no key, but `M-.` now reaches implementations.
- ADR 0316, "Alternatives considered", rejected implementations under `M-.` with a prefix argument, as hiding a
  second kind of answer behind a key that means a count elsewhere. Here the prefix argument does the
  opposite: it takes `M-.` back to the definition alone.

## Consequences

- `ServerRequest::DefinitionAlone`, `Document::declares_only`, `Document::in_test_module`,
  `Language::has_interfaces` and `Language::may_declare_only` join the public API.
- An ordinary `M-.` in these languages waits for one look at the file it goes to. In a release build, the
  parse took about 1 ms for a Go file of 750 lines and 5 ms for one of 4,300 (2026-12-26).
- A dependency's interface with a single implementation is not gone through.
- A mock in a file that says nothing and has an ordinary name counts as real, so a list opens.

## Alternatives considered

- **Trusting a non-empty answer:** wrong with gopls and rust-analyzer, as above.
- **Asking for both at once:** faster from an interface, but every other `M-.` pays for a search, and one
  server answers one request at a time.
- **The definition first in the list:** `RET` would go where `C-u M-.` goes already.
- **Libraries' interfaces too:** a long list for the most common calls, as above.
