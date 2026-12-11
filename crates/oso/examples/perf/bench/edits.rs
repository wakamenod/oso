//! The phases of the key benchmark that type and edit: typing that checks what it typed,
//! then, in what typing left, `DEL` in the file, digits typed into an open prompt, and a name
//! typed into `M-x` (ADR 0056, ADR 0072, ADR 0076).
//!
//! Must not depend on: anything but the harness's own pacing and settling, from the
//! module above.

use super::{Lcg, paced_keys, settle};
use crate::app::App;

/// What is typed into a prompt: digits, as `goto-line` reads them.
const DIGITS: [&str; 10] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];

/// What is typed into `M-x`: a letter and `DEL` in turn, so that every key matches the whole
/// list again, from an answer of one letter or none.
const LETTERS: [&str; 8] = ["e", "DEL", "o", "DEL", "r", "DEL", "a", "DEL"];

/// Key press to presented frame while `DEL` removes what `typing` typed. Only
/// reported. Fails unless each key drew a frame and the text shrank.
pub(super) fn deleting(app: &mut App, count: usize, rng: &mut Lcg) -> Result<Vec<f64>, String> {
    let before = text_bytes(app)?;
    let samples = paced_keys(app, &["DEL"], count, rng)?;
    let after = text_bytes(app)?;
    if after + count as u64 > before {
        return Err(format!(
            "{count} deleting keys took the text from {before} to {after} bytes"
        ));
    }
    if samples.len() != count {
        return Err(format!(
            "{count} deleting keys drew {} frames",
            samples.len()
        ));
    }
    Ok(samples)
}

/// Key press to presented frame while digits are typed into `goto-line`'s prompt, for
/// `count` keys after a warm-up: the answer's row is shaped again, and every row of the
/// window beneath is reused. Gated as typing is (ADR 0123). Fails unless each key drew a
/// frame and the prompt holds what they typed. The prompt closes with `C-g` after, so the
/// file is as it was.
pub(super) fn prompting(app: &mut App, count: usize, rng: &mut Lcg) -> Result<Vec<f64>, String> {
    app.send_keys("M-g g")?;
    settle(app)?;
    let warm_up = DIGITS.len() * 2;
    paced_keys(app, &DIGITS, warm_up, rng)?;
    let samples = paced_keys(app, &DIGITS, count, rng)?;
    let state = app.call("get-state", None)?;
    let typed = state["prompts"][0]["text"].as_str().map_or(0, str::len);
    app.send_keys("C-g")?;
    settle(app)?;
    if typed != warm_up + count {
        return Err(format!(
            "{} keys should type {} digits into the prompt, and it holds {typed}",
            warm_up + count,
            warm_up + count
        ));
    }
    if samples.len() != count {
        return Err(format!(
            "{count} keys in a prompt drew {} frames",
            samples.len()
        ));
    }
    Ok(samples)
}

/// Key press to presented frame while `M-x` lists every command and a letter is typed and
/// taken back in turn, for `count` keys (made even) after a warm-up: every key matches the
/// whole registry and draws the candidate rows again. Gated as typing is (ADR 0123). Fails
/// unless each key drew a frame and the prompt ends empty, listing every command. A build with
/// no `M-x`, such as a base from before it, measures nothing.
pub(super) fn extended_command(
    app: &mut App,
    count: usize,
    rng: &mut Lcg,
) -> Result<Option<Vec<f64>>, String> {
    let count = count & !1;
    app.send_keys("M-x")?;
    settle(app)?;
    let opened = app.call("get-state", None)?["prompts"][0]["kind"] == "complete";
    if !opened {
        return Ok(None);
    }
    paced_keys(app, &LETTERS, LETTERS.len() * 2, rng)?;
    let samples = paced_keys(app, &LETTERS, count, rng)?;
    let state = app.call("get-state", None)?;
    let prompt = &state["prompts"][0];
    let typed = prompt["text"].as_str().map(str::len);
    let completion = &prompt["completion"];
    let (listed, total) = (completion["count"].as_u64(), completion["total"].as_u64());
    app.send_keys("C-g")?;
    settle(app)?;
    if typed != Some(0) || listed.is_none() || listed != total {
        return Err(format!(
            "M-x should end empty and list every command; it holds {typed:?} bytes and lists {listed:?} of {total:?}"
        ));
    }
    if samples.len() != count {
        return Err(format!("{count} keys in M-x drew {} frames", samples.len()));
    }
    Ok(Some(samples))
}

/// The bytes `count` keys from `keys` type, with a line break of one byte.
pub(super) fn typed_bytes(keys: &[&str], count: usize) -> u64 {
    let bytes = |key: &&str| {
        if matches!(*key, "SPC" | "RET") {
            1
        } else {
            key.len()
        }
    };
    keys.iter().cycle().take(count).map(bytes).sum::<usize>() as u64
}

/// The size of the text.
pub(super) fn text_bytes(app: &mut App) -> Result<u64, String> {
    let state = app.call("get-state", None)?;
    let bytes = state["buffer"]["bytes"].as_u64();
    bytes.ok_or("no buffer size in get-state".to_owned())
}

/// Key press to presented frame while typing `keys`, for `count` keys after a
/// warm-up for their glyphs. Fails unless each key drew a frame and the text grew
/// by what they type, so that it cannot go on measuring keys that have stopped
/// typing.
pub(super) fn typing(
    app: &mut App,
    keys: &[&str],
    count: usize,
    rng: &mut Lcg,
) -> Result<Vec<f64>, String> {
    paced_keys(app, keys, keys.len() * 2, rng)?;
    let before = text_bytes(app)?;
    let samples = paced_keys(app, keys, count, rng)?;
    let after = text_bytes(app)?;
    let typed = typed_bytes(keys, count);
    if after != before + typed {
        return Err(format!(
            "{count} keys should type {typed} bytes, and took the text from {before} to {after}"
        ));
    }
    if samples.len() != count {
        return Err(format!("{count} typed keys drew {} frames", samples.len()));
    }
    Ok(samples)
}
