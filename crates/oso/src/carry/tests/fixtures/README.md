# Frozen restart states

One state of each version this build reads, read by `../fixtures.rs` with what that version
meant. A fixture is never changed: a new version gets a new one, printed by
`keys::print_the_newest_fixture` (`cargo test -p oso print_the_newest_fixture -- --ignored
--nocapture`). Paths start at `/fixture`; the tests make them absolute on Windows.

| File | Made | Shape |
|------|------|-------|
| `v6.json` | by the writer, when version 6 began | every key, every page saying `withheld` |
| `v5.json` | by the writer, the day before version 6 | the last version 5: the same keys as `v6.json` |
| `v5-early.json` | by hand | the writer when version 5 began: terminals, `pid` and `follows`, and no later key |
| `v4.json` | by hand | the last version 4 writer: every window, the layout, `font_lock` and `electric_indent` |
| `v3.json` | by hand | the last version 3 writer: one window, its top an offset (`start`), visual aids, `wraps` |
| `v2.json` | by hand | the last version 2 writer: one window, its top a row (`top`), no visual aids |
