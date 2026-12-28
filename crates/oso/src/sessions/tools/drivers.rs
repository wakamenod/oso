//! What a start an agent asks for runs on (ADR 0341, "The tools"): the driver its call names, or else
//! the agent's own, and only one the person lets agents use. What the driver cannot do is refused
//! here too, before anything is made or asked.
//!
//! Must not depend on: the app or threads; the rules are plain data and functions.

use crate::channel::protocol::sessions::RunMode;
use crate::sessions::driver::Driver;

/// Why no start from or in a space that has, or had, an orchestrator runs on opencode before step 9.4.
pub const FOR_SPACE: &str = "a space's sessions cannot start on opencode yet";
/// `[sessions] mode` counts for an agent's start on opencode that names none, as for the person's.
pub const TUI_SET: &str = "opencode runs in oso's own buffer only, and the person's configuration \
                           starts sessions in a terminal ([sessions] mode)";
pub const NO_BRIEF: &str = "a session on opencode starts with a \"brief\"";
pub const NOT_TRUSTED: &str =
    "opencode starts only in a trusted project that is open, at the root of its checkout";
const NO_TUI: &str = "opencode runs in oso's own buffer only: mode \"tui\" is Claude Code's";
const NO_MODEL: &str =
    "opencode's \"model\" is provider/model, such as anthropic/claude-sonnet-5-5";
const NO_SYSTEM: &str = "opencode sessions run on a Mac only for now";

/// The driver of a start that names `asked`, from an agent whose own is `own`. `listed` is what the
/// person lets agents use, `None` where they have no list: the agent's own alone.
///
/// # Errors
///
/// That the person does not let agents use it, for the agent.
pub fn driver_of(
    asked: Option<Driver>,
    own: Driver,
    listed: Option<&[Driver]>,
) -> Result<Driver, String> {
    let driver = asked.unwrap_or(own);
    let allowed = listed.unwrap_or(std::slice::from_ref(&own));
    if allowed.contains(&driver) {
        return Ok(driver);
    }
    let name = driver.name();
    let names: Vec<String> = (allowed.iter())
        .map(|driver| format!("\"{}\"", driver.name()))
        .collect();
    Err(match (asked, names.is_empty()) {
        (_, true) => "the person's configuration lets agents start no session: [sessions] \
                      agent_drivers is empty"
            .to_owned(),
        (None, false) => format!(
            "you run on {name}, and the person's configuration does not let agents start sessions \
             on it: name a \"driver\", {} ([sessions] agent_drivers)",
            names.join(" or ")
        ),
        (Some(_), false) => format!(
            "the person's configuration does not let agents start sessions on {name} ([sessions] \
             agent_drivers)"
        ),
    })
}

/// Whether opencode can run a start of `model` and `mode` on the system `os`, as
/// `std::env::consts::OS` names it.
///
/// # Errors
///
/// What it cannot do, for the agent.
pub fn opencode_takes(
    model: Option<&str>,
    mode: Option<RunMode>,
    os: &str,
) -> Result<(), &'static str> {
    if mode == Some(RunMode::Tui) {
        return Err(NO_TUI);
    }
    let named = |model: &str| {
        (model.split_once('/')).is_some_and(|(of, name)| !of.is_empty() && !name.is_empty())
    };
    if !model.is_none_or(named) {
        return Err(NO_MODEL);
    }
    match crate::sessions::start::opencode::refused_on(os) {
        Some(_) => Err(NO_SYSTEM),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::{NO_MODEL, NO_SYSTEM, NO_TUI, driver_of, opencode_takes};
    use crate::channel::protocol::sessions::{DRIVERS, RunMode};
    use crate::sessions::driver::Driver::{self, Claude, Opencode};

    #[test]
    fn the_channel_takes_the_drivers_names() {
        for name in DRIVERS {
            assert_eq!(Driver::named(name).map(Driver::name), Some(name));
        }
        assert_eq!(DRIVERS, [Claude.name(), Opencode.name()]);
    }

    #[test]
    fn without_a_list_an_agent_starts_on_its_own_alone() {
        for (own, other) in [(Claude, Opencode), (Opencode, Claude)] {
            assert_eq!(driver_of(None, own, None), Ok(own));
            assert_eq!(driver_of(Some(own), own, None), Ok(own));
            let refused = driver_of(Some(other), own, None).unwrap_err();
            assert_eq!(
                refused,
                format!(
                    "the person's configuration does not let agents start sessions on {} \
                     ([sessions] agent_drivers)",
                    other.name()
                )
            );
        }
    }

    #[test]
    fn a_list_alone_counts() {
        let both: &[Driver] = &[Claude, Opencode];
        for own in [Claude, Opencode] {
            assert_eq!(driver_of(None, own, Some(both)), Ok(own));
            for asked in [Claude, Opencode] {
                assert_eq!(driver_of(Some(asked), own, Some(both)), Ok(asked));
                assert_eq!(driver_of(Some(asked), own, Some(&[asked])), Ok(asked));
                let empty = driver_of(Some(asked), own, Some(&[])).unwrap_err();
                assert!(empty.contains("start no session"), "{empty}");
            }
        }
        assert!(driver_of(Some(Claude), Claude, Some(&[Opencode])).is_err());
    }

    #[test]
    fn an_agent_whose_own_is_not_listed_is_told_which_to_name() {
        assert_eq!(
            driver_of(None, Claude, Some(&[Opencode])).unwrap_err(),
            "you run on claude, and the person's configuration does not let agents start sessions on \
             it: name a \"driver\", \"opencode\" ([sessions] agent_drivers)"
        );
    }

    #[test]
    fn opencode_refuses_a_terminal_a_model_with_no_provider_and_other_systems() {
        let takes = |model, mode| opencode_takes(model, mode, "macos");
        assert_eq!(takes(None, None), Ok(()));
        assert_eq!(takes(Some("a/b"), Some(RunMode::Native)), Ok(()));
        assert_eq!(takes(Some("a/b/c"), None), Ok(()));
        assert_eq!(takes(None, Some(RunMode::Tui)), Err(NO_TUI));
        for model in ["opus", "/b", "a/", "/"] {
            assert_eq!(takes(Some(model), None), Err(NO_MODEL), "{model}");
        }
        for os in ["linux", "windows"] {
            assert_eq!(opencode_takes(None, None, os), Err(NO_SYSTEM));
        }
    }
}
