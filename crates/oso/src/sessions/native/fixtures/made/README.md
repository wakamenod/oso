# Made lines for the "before" of ADR 0341's step 2

Lines shaped as `claude -p` writes them, a message a line. None is recorded: every path, id and
text in them is invented. They hold what no recording beside them does.

One file for each family of events of the ADR's section 2: `text.jsonl`, `tools.jsonl`,
`requests.jsonl`, `turns.jsonl` and `rest.jsonl`. `calls.jsonl` holds more tool calls: which share a
row, and what the name alone says. `cut.jsonl` holds text past the most oso keeps:
the test puts a long text where a line says `LONG`. `app/sessions/hosting/native/before_tests.rs`
reads them, and its snapshots say what each line comes to. Do not change a line: add new ones at a
file's end.
