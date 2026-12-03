# 0217. Ruby's `end` on `RET`

- Status: Proposed
- Date: 2026-12-03

## Context

[ADR 0215](0215-indenting-ruby-c-c-plus-plus-and-bash.md) indents Ruby as Emacs's ruby-mode
does, and `RET` reindents a line it leaves that starts with `end`, so an `end` typed at a
body's indentation goes back to its block. The `end` itself is still typed by hand. Vim's
endwise plugin adds it when `RET` leaves a line that opens a block; Emacs's smartparens adds it
on `SPC` after the keyword, and ruby-electric on `SPC` too.

[ADR 0115](0115-indentation.md) runs `RET` on the UI thread: each mode's rules are pure functions
over the rope, with a lexer of their own, within a byte budget per command. Its Q4 opens a line
between brackets (`{|}`), the closer going to a line of its own.

## Decision

The author chose `RET` only, as endwise does, not `SPC` as smartparens does. The rest is
proposed here.

### When `RET` adds an `end`

In a Ruby buffer with `electric-indent-mode` on, at each cursor, `RET` adds a line holding `end`
after the new line, and leaves the cursor on the new line, indented, when all of these hold:

- Only spaces and tabs follow the cursor on its line.
- The text before the cursor opens a block that `end` closes, by ADR 0215's lexer: `def`,
  `class`, `module`, `begin`, `case`, `do` (`xs.each do |x|`, `lambda do`, `-> do`), and `if`,
  `unless`, `while`, `until` and `for` where an operand can start. Not a modifier (`x if y`,
  `return unless z`); not a loop's `do` (`while a do` opens one block); not a block the line
  closes itself (`if a then b end`); not an endless method (`def f = 1`); not a `{` block, which
  `}` closes. The block is the innermost frame open after the line, opened on it: `if f(`
  ends inside a bracket and gets none.
- The opener is in code: not in a string, a comment, a symbol (`:if`), a method's name
  (`x.class`), a regular expression, an `=begin` comment or a heredoc's body, and the line names
  no heredoc whose body would follow it (`foo(<<~A) do`).
- The block has no `end` of its own yet (below).

The `end` goes where the rules put a closing `end`: under the line's statement, or under the
keyword of a block written as a value (`x = if a`). The new line takes its indentation from the
rules as before. With `C-u 2 RET` the `end` follows the last new line. It is part of `RET`'s undo
step. There is no new key and no setting: it is on whenever `electric-indent-mode` is.

### Whether the block has an `end`

From the cursor, the lexer reads on, as ADR 0215's rules read, never starting afresh at an
anchor, until the `end` that closes the block by the keywords' nesting. That `end` is the
block's own when its line is indented at least as deep as the line that opens the block; one
further left belongs to a block around it, and the block has none:

```ruby
def f
  if a|        # RET adds an end: the `end` below closes `if` by nesting, but sits left of it
end

def f
  if a|        # RET adds none: the block's own `end` is at its line's indentation
    b
  end
end
```

Reaching the end of the text or `__END__` first, the block has none. Only a line with a word
that may open a block (`if`, `do` and the others above, as a word of their own) in the 4 KiB
before the cursor is lexed for this; an opener further back on a longer line gets no `end`.
Reading on stops past
64 KiB from one cursor and 256 KiB for all a command's cursors together, all within the
command's 1 MiB budget (ADR 0115); past any of them, and where a heredoc's end cannot be told
(ADR 0215's `Lost`), the block counts as closed and `RET` adds nothing.

### Several cursors

Each cursor's line is judged on its own, from the text before the command, and the whole
command stays one batched edit and one undo step. The lines up to the cursors share one pass,
in order, as ADR 0115's answers do; each cursor reads on from where it stands.

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it. The status of each ADR
named gains `amended by 0217` once this ADR is accepted.

- [ADR 0115](0115-indentation.md), "`RET` (Q3): ... insert the line break and the new line's
  indentation": in Ruby, and an `end` on a line of its own after it where the line left opens a
  block with none (this ADR).
- [ADR 0215](0215-indenting-ruby-c-c-plus-plus-and-bash.md), "Keys (Q3)": `RET` also closes a
  block the line it leaves opens, with `end` (this ADR).

## Consequences

- Typing a block in Ruby takes no `end`: `def f RET` gives the body's line and the `end`, as in
  Vim with endwise.
- The check reads the text's nesting and indentation, not a parse. Its limits:
  - In a file indented by hand where an inner block's `end` sits left of its opener, `RET` after
    the opener adds a second `end`. `C-z` takes it back as part of `RET`.
  - A block whose body is already below it with no `end` (`class A` over indented lines) gets
    its `end` right after the new line, before the body, as endwise does.
  - Past what one cursor reads on for (about 1,600 lines of 40 bytes), a block with no `end`
    gets none: `RET` errs towards adding nothing, which costs a word to type, rather than an
    `end` that breaks working code.
  - A heredoc's body or an `=begin` comment that holds an anchor line is read as code when the
    pass starts there (ADR 0215's consequence), so a line in it that opens a block may get an
    `end`.
- `RET` after a line with no word that may open a block in the 4 KiB before the cursor reads
  nothing more. After one, the check runs its own pass from the line's anchor, apart from the
  rules' pass for the new line, so the text before the cursor is lexed twice; handing the
  rules' pass on would save that, at the cost of a change to the pass every mode shares.
  Copying the lexer's open blocks for reading on counts against the budget as bytes read.
- Measured with `cargo run --release -p oso-core --example text_perf -- indent-endwise`, on the
  author's Mac, under load from other sessions: in 2 MiB of Ruby as ruby-mode writes it, `RET`
  after a line that opens a block with its `end` below, at one cursor p50 / p99 13 / 26 µs (8 /
  24 µs without the check), at 1000 cursors 6.5 ms (4.8 to 6.8 ms without, by the load); after a
  line with no opener 6 µs. Crafted, one `RET`: `if x` between two 60 KB lines of `a ` 2.2 ms
  (0.72 ms without the check), the twice-lexed line; 200 cursors on 2 MiB of `do |y|` lines that
  never close 1.8 ms (0.54 ms), the 256 KiB reached; a class with no `end` for 2 MiB 0.28 ms.

## Alternatives considered

- **`SPC` after the keyword, as smartparens and ruby-electric:** the author chose `RET` only. A
  `SPC` must tell `if` from `if_x`, a modifier from a statement before the condition is typed,
  and adds an `end` the author may not want yet.
- **endwise's check alone, the next line at the opener's indentation is `end`:** misses a
  block's own `end` below a body, and with no nesting count it takes an inner block's `end` for
  the block's.
- **Nesting alone, without indentation:** the `end` of the method around a new `if` closes the
  `if` by nesting, so `RET` would never add an `end` inside a method.
- **Counting every `end` in the buffer:** reads the whole file, past ADR 0115's budget, and one
  missing `end` anywhere would make every `RET` add one.
- **A setting to turn it off:** `electric-indent-mode` already turns `RET`'s indentation off;
  one can be added if the author asks.
- **Ruby only, not Bash's `fi` and `done`:** the author asked for Ruby; Bash's closers can follow
  the same way.
