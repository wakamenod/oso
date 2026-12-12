//! The descriptors `oso dev`'s restart hands from the old instance to the new one: the
//! terminals' masters (ADR 0120, step 11) and the pipes of native sessions running (ADR 0281).
//! They are taken from the old instance before it is told to stop, and given to the new one
//! only once it has gone.
//!
//! Must not depend on: the UI thread; the instances are reached only through [`Instance`].

use serde_json::json;

use super::{AfterGone, Instance};
use crate::carry::pair::SESSIONS_A_LINE;
use crate::dev::fds::Fd;

/// The masters of the `count` terminals the export carries, from `old`, if the generation is
/// still `generation`; none for none.
pub(super) fn take_masters<I: Instance>(
    old: &mut I,
    generation: u64,
    count: usize,
) -> Result<Vec<Fd>, String> {
    if count == 0 {
        return Ok(Vec::new());
    }
    let params = json!({ "generation": generation });
    let (_, masters) = old.call_passing("hand-over-terminals", Some(params), Vec::new())?;
    if masters.len() != count {
        return Err(format!(
            "the old instance handed over {} masters for {count} terminals",
            masters.len()
        ));
    }
    Ok(masters)
}

/// What the old instance handed over to go to the new one once it has gone: its terminals'
/// masters, and the pipes of its native sessions running, three each.
pub(super) struct Handed {
    pub(super) masters: Vec<Fd>,
    pub(super) pipes: Vec<Fd>,
}

/// The pipes of the `count` native sessions the export carries running, from `old`, if the
/// generation is still `generation`, at most [`SESSIONS_A_LINE`] sessions' a call; none for
/// none (ADR 0281).
pub(super) fn take_pipes<I: Instance>(
    old: &mut I,
    generation: u64,
    count: usize,
) -> Result<Vec<Fd>, String> {
    let mut pipes = Vec::new();
    for first in (0..count).step_by(SESSIONS_A_LINE) {
        let n = (count - first).min(SESSIONS_A_LINE);
        let params = json!({ "generation": generation, "first": first, "count": n });
        let (_, given) = old.call_passing("hand-over-pipes", Some(params), Vec::new())?;
        if given.len() != 3 * n {
            return Err(format!(
                "the old instance handed over {} pipes for {n} sessions",
                given.len()
            ));
        }
        pipes.extend(given);
    }
    Ok(pipes)
}

/// Gives the new instance the masters of the terminals it took over, now that the old one
/// has gone, and with them word to resume the native sessions it named, with no master if
/// it took no terminal. The pipes of the sessions it carried running go first, as many
/// sessions' a call as one may bring. What it does not take closes, and the terminals end.
pub(super) fn give_masters<I: Instance>(new: &mut I, handed: Handed, carried: AfterGone) {
    let Handed { masters, pipes } = handed;
    if masters.is_empty() && !carried.natives {
        return;
    }
    let mut pipes = pipes.into_iter();
    for first in (0..carried.carried).step_by(SESSIONS_A_LINE) {
        let count = (carried.carried - first).min(SESSIONS_A_LINE);
        let params = json!({ "first": first, "count": count });
        let brought = pipes.by_ref().take(3 * count).collect();
        if let Err(reason) = new.call_passing("import-pipes", Some(params), brought) {
            log::warn!("oso dev: the new instance did not take the sessions' pipes: {reason:?}");
        }
    }
    let params = json!({ "count": masters.len() });
    if let Err(reason) = new.call_passing("import-terminals", Some(params), masters) {
        log::warn!("oso dev: the new instance did not take the terminals: {reason:?}");
    }
}
