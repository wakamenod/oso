//! `[sessions] driver`, `opencode` and `opencode_permissions` (ADR 0341, step 6.5): the backend
//! new native sessions run on, opencode's program, and who decides what an opencode session asks.
//! Only a dev build reads them until step 6.9; to a release they are unknown keys.
//!
//! Must not depend on: `app` or the file system; a plain reading of values.

use toml::Spanned;
use toml::de::DeValue;

use super::problems::{Found, cut, quoted};
use super::type_name;

/// The longest `[sessions] opencode`, in bytes.
const MAX_PATH: usize = 4096;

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
                self.opencode_first = second(value, key, ["claude", "opencode"], found);
            }
            "opencode" => {
                let label = "[sessions] opencode";
                self.opencode =
                    super::paths::program_path(value, label, "opencode", MAX_PATH, found);
            }
            "opencode_permissions" => {
                self.own_permissions = second(value, key, ["ask", "own"], found);
            }
            _ => return false,
        }
        true
    }
}

/// Whether `key`'s value is the second of `takes`; anything but the two is said, and the first
/// holds.
fn second(value: &Spanned<DeValue<'_>>, key: &str, takes: [&str; 2], found: &mut Found) -> bool {
    let what = match value.get_ref() {
        DeValue::String(text) if text == takes[0] => return false,
        DeValue::String(text) if text == takes[1] => return true,
        DeValue::String(text) => quoted(cut(text.as_ref())).to_string(),
        other => type_name(other).to_owned(),
    };
    let [first, second] = takes;
    found.at(
        value.span().start,
        format_args!("[sessions] {key} takes \"{first}\" or \"{second}\", not {what}"),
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

    #[cfg(not(feature = "dev"))]
    #[test]
    fn a_release_knows_none_of_them() {
        let f = Fixture::new();
        for line in [
            "driver = \"opencode\"",
            "opencode = \"/x\"",
            "opencode_permissions = \"own\"",
        ] {
            let loaded = f.parse(&format!("[sessions]\n{line}\n"));
            assert_eq!(messages(&loaded).len(), 1, "{line}");
            assert_eq!(loaded.settings.sessions.drivers, super::Drivers::default());
        }
    }
}
