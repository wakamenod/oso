//! `[sessions] driver`, `agent_drivers`, `opencode` and `opencode_permissions` (ADR 0341): the
//! backend new native sessions run on, those an agent may start a session on, opencode's program,
//! and who decides what an opencode session asks; and `[spaces] orchestrator-driver`, the backend of a
//! space's orchestrator. Only a dev build reads them until step 9.6; to a release they are unknown keys.
//!
//! Must not depend on: `app` or the file system; a plain reading of values.

use toml::Spanned;
use toml::de::DeValue;

use super::problems::{Found, cut, quoted};
use super::type_name;
use crate::sessions::driver::Driver;

/// The longest `[sessions] opencode`, in bytes.
const MAX_PATH: usize = 4096;

/// The drivers an agent's start may run on, `[sessions] agent_drivers`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AgentDrivers {
    /// The file has no list: what the agent itself runs on, alone.
    #[default]
    Own,
    /// Those of the list and no other, none where it is empty.
    Listed { claude: bool, opencode: bool },
}

impl AgentDrivers {
    /// As `config.toml` spells it.
    pub fn spelled(self) -> &'static str {
        match self {
            Self::Own => "(no list)",
            Self::Listed { claude, opencode } => match (claude, opencode) {
                (true, true) => "[\"claude\", \"opencode\"]",
                (true, false) => "[\"claude\"]",
                (false, true) => "[\"opencode\"]",
                (false, false) => "[]",
            },
        }
    }
}

/// What `[sessions]` says of drivers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drivers {
    /// `driver = "opencode"`: new native sessions run on opencode; else on Claude Code.
    pub opencode_first: bool,
    /// `opencode`: its executable, by absolute path; else the login shell finds it on `PATH`.
    pub opencode: Option<std::path::PathBuf>,
    /// `opencode_permissions = "own"`: the person's own configuration of opencode decides what
    /// asks, and oso's rules are not laid over it. It widens what an agent may do, so it applies
    /// from oso's start only.
    pub own_permissions: bool,
    /// `agent_drivers`. It widens what an agent may do, so it applies from oso's start only.
    pub for_agents: AgentDrivers,
}

impl Drivers {
    /// The names of the drivers `C-u` offers for one start, the one in force first; none unless
    /// opencode is set up.
    pub fn choices(&self) -> &'static [&'static str] {
        match (self.opencode_first, &self.opencode) {
            (true, _) => &["opencode", "claude"],
            (false, Some(_)) => &["claude", "opencode"],
            (false, None) => &[],
        }
    }

    /// Reads `key`, one of `[sessions]`, and says whether it is one of these.
    pub(super) fn read(
        &mut self,
        key: &str,
        value: &Spanned<DeValue<'_>>,
        found: &mut Found,
    ) -> bool {
        if !cfg!(feature = "dev") {
            return false;
        }
        match key {
            "driver" => {
                self.opencode_first =
                    second(value, "[sessions] driver", ["claude", "opencode"], found);
            }
            "opencode" => {
                let label = "[sessions] opencode";
                self.opencode =
                    super::paths::program_path(value, label, "opencode", MAX_PATH, found);
            }
            "opencode_permissions" => {
                self.own_permissions = second(
                    value,
                    "[sessions] opencode_permissions",
                    ["ask", "own"],
                    found,
                );
            }
            "agent_drivers" => self.for_agents = for_agents(value, found),
            _ => return false,
        }
        true
    }
}

/// `[sessions] agent_drivers`: a list of drivers' names. Anything else is said, and no list holds.
fn for_agents(value: &Spanned<DeValue<'_>>, found: &mut Found) -> AgentDrivers {
    let refuse = |found: &mut Found, at: &Spanned<DeValue<'_>>, what: &str| {
        let takes = "[sessions] agent_drivers takes a list of \"claude\" and \"opencode\"";
        found.at(at.span().start, format_args!("{takes}, not {what}"));
        AgentDrivers::Own
    };
    let DeValue::Array(items) = value.get_ref() else {
        return refuse(found, value, type_name(value.get_ref()));
    };
    let (mut claude, mut opencode) = (false, false);
    for item in items {
        match item.get_ref() {
            DeValue::String(name) if name == "claude" => claude = true,
            DeValue::String(name) if name == "opencode" => opencode = true,
            DeValue::String(name) => {
                let named = quoted(cut(name.as_ref())).to_string();
                return refuse(found, item, &named);
            }
            other => return refuse(found, item, type_name(other)),
        }
    }
    AgentDrivers::Listed { claude, opencode }
}

/// `[spaces] orchestrator-driver` (step 9.5): the driver new orchestrators run on, Claude Code unless it
/// says opencode. `None`, for an unknown key, in a release.
pub(super) fn for_orchestrators(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<Driver> {
    if !cfg!(feature = "dev") {
        return None;
    }
    let label = "[spaces] orchestrator-driver";
    let opencode = second(value, label, ["claude", "opencode"], found);
    Some(if opencode {
        Driver::Opencode
    } else {
        Driver::Claude
    })
}

/// `driver` as `config.toml` spells it.
pub(super) fn named(driver: Driver) -> &'static str {
    match driver {
        Driver::Claude => "\"claude\"",
        Driver::Opencode => "\"opencode\"",
    }
}

/// Whether `label`'s value is the second of `takes`; anything but the two is said, and the first
/// holds.
fn second(value: &Spanned<DeValue<'_>>, label: &str, takes: [&str; 2], found: &mut Found) -> bool {
    let what = match value.get_ref() {
        DeValue::String(text) if text == takes[0] => return false,
        DeValue::String(text) if text == takes[1] => return true,
        DeValue::String(text) => quoted(cut(text.as_ref())).to_string(),
        other => type_name(other).to_owned(),
    };
    let [first, second] = takes;
    found.at(
        value.span().start,
        format_args!("{label} takes \"{first}\" or \"{second}\", not {what}"),
    );
    false
}

#[cfg(test)]
mod tests {
    use crate::config::tests::{Fixture, messages};

    #[cfg(feature = "dev")]
    #[test]
    fn each_is_read_and_a_bad_one_is_said_and_keeps_its_default() {
        let f = Fixture::new();
        let path = if cfg!(windows) {
            "C:/bin/opencode"
        } else {
            "/opt/bin/opencode"
        };
        let loaded = f.parse(&format!(
            "[sessions]\ndriver = \"opencode\"\nopencode = \"{path}\"\nopencode_permissions = \"own\"\n"
        ));
        assert_eq!(messages(&loaded), Vec::<String>::new());
        let drivers = &loaded.settings.sessions.drivers;
        assert!(drivers.opencode_first && drivers.own_permissions);
        assert_eq!(
            drivers.opencode.as_deref(),
            Some(std::path::Path::new(path))
        );

        let loaded = f.parse("[sessions]\ndriver = \"claude\"\nopencode_permissions = \"ask\"\n");
        assert_eq!(messages(&loaded), Vec::<String>::new());
        assert_eq!(loaded.settings.sessions.drivers, super::Drivers::default());

        for (line, said) in [
            (
                "driver = \"Opencode\"",
                "driver takes \"claude\" or \"opencode\", not \"Opencode\"",
            ),
            (
                "driver = 3",
                "driver takes \"claude\" or \"opencode\", not a number",
            ),
            (
                "opencode = \"opencode\"",
                "opencode takes an absolute path on this computer",
            ),
            (
                "opencode_permissions = \"all\"",
                "opencode_permissions takes \"ask\" or \"own\", not \"all\"",
            ),
            (
                "opencode_permissions = true",
                "opencode_permissions takes \"ask\" or \"own\", not true or false",
            ),
        ] {
            let loaded = f.parse(&format!("[sessions]\n{line}\n"));
            let messages = messages(&loaded);
            assert_eq!(messages.len(), 1, "{line}");
            assert!(messages[0].ends_with(said), "{}", messages[0]);
            assert_eq!(loaded.settings.sessions.drivers, super::Drivers::default());
        }
    }

    #[cfg(feature = "dev")]
    #[test]
    fn the_drivers_for_agents_are_a_list_of_names_and_a_bad_one_leaves_no_list() {
        use super::AgentDrivers::{Listed, Own};
        let f = Fixture::new();
        let read = |list: &str| {
            let loaded = f.parse(&format!("[sessions]\nagent_drivers = {list}\n"));
            (
                loaded.settings.sessions.drivers.for_agents,
                messages(&loaded),
            )
        };
        assert_eq!(super::Drivers::default().for_agents, Own);
        for (list, claude, opencode) in [
            ("[]", false, false),
            ("[\"claude\"]", true, false),
            ("[\"opencode\"]", false, true),
            ("[\"claude\", \"opencode\"]", true, true),
        ] {
            let listed = Listed { claude, opencode };
            assert_eq!(read(list), (listed, Vec::new()));
            assert_eq!(listed.spelled(), list);
        }
        for (list, not) in [
            ("\"opencode\"", "a string"),
            ("[\"opencode\", \"gemini\"]", "\"gemini\""),
            ("[\"claude\", 3]", "a number"),
        ] {
            let (read, said) = read(list);
            assert_eq!((read, said.len()), (Own, 1), "{list}");
            let ends =
                format!("agent_drivers takes a list of \"claude\" and \"opencode\", not {not}");
            assert!(said[0].ends_with(&ends), "{}", said[0]);
        }
    }

    #[cfg(not(feature = "dev"))]
    #[test]
    fn a_release_knows_none_of_them() {
        let f = Fixture::new();
        for line in [
            "driver = \"opencode\"",
            "opencode = \"/x\"",
            "opencode_permissions = \"own\"",
            "agent_drivers = [\"opencode\"]",
        ] {
            let loaded = f.parse(&format!("[sessions]\n{line}\n"));
            assert_eq!(messages(&loaded).len(), 1, "{line}");
            assert_eq!(loaded.settings.sessions.drivers, super::Drivers::default());
        }
    }
}
