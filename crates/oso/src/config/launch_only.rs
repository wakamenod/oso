//! What the user configuration file would apply at the next start, of the settings that widen
//! what agents may do and apply only from oso's start (ADR 0230): read again for an agent's
//! restart, so that a file an agent changed is never applied by a restart no one was asked
//! about.
//!
//! Must not depend on: `app` or `dispatch`. [`next_launch`] reads the file, so the caller runs
//! it off the UI thread, on a thread with [`super::STACK`], as the configuration's own thread
//! does.

use std::path::Path;

use toml::de::DeTable;

use super::checked::{Unread, read};
use super::in_force::{InForce, LaunchOnly};
use super::problems::Found;
use super::{Settings, settings, tear_down};

/// What the next start would apply, as `file` is now: with the file's checks, a file that is
/// missing, refused or does not parse applies the compiled-in values, as a launch does.
pub fn next_launch(file: &Path) -> LaunchOnly {
    match read(file) {
        Ok((text, group_writes)) => of_text(&text, group_writes),
        Err(Unread::Missing | Unread::Refused(_)) => LaunchOnly::default(),
    }
}

/// What a launch's look of `text`, from a file a group can change or not, applies of these
/// settings. Only their tables are read: what else the file holds changes none of them.
fn of_text(text: &str, group_writes: bool) -> LaunchOnly {
    let mut found = Found::default();
    let mut read = Settings::default();
    if let Ok(root) = DeTable::parse(text) {
        for (name, value) in root.get_ref() {
            match name.get_ref().as_ref() {
                "agent-channel" => {
                    read.agent_channel_start = settings::agent_channel(value, &mut found);
                }
                "sessions" => read.sessions = settings::sessions(value, &mut found),
                "browser" => read.browser = super::browser::browser(value, &mut found),
                _ => {}
            }
        }
        tear_down(root.into_inner());
    }
    LaunchOnly::of(&InForce::of(&read, &[]), group_writes)
}

#[cfg(test)]
mod tests {
    use super::of_text;
    use crate::config::Builtin;
    use crate::config::in_force::{InForce, LaunchOnly};
    use crate::sessions::tools::StartLimit;

    /// What the whole parse and a launch's look make of `text`.
    fn as_launched(text: &str, group_writes: bool) -> LaunchOnly {
        let registry = crate::commands::registry();
        let defaults = crate::bindings::global_keymap(&registry);
        let session = crate::bindings::session_keymap(&registry);
        let menus = crate::bindings::built_in_menus(&registry);
        let builtin = Builtin {
            registry: &registry,
            defaults: &defaults,
            session: &session,
            menus: &menus,
            themes: &[],
        };
        let loaded = crate::config::parse(text, builtin);
        LaunchOnly::of(&InForce::of(&loaded.settings, &[]), group_writes)
    }

    #[test]
    fn it_reads_these_settings_as_the_whole_parse_does() {
        for text in [
            "",
            "[agent-channel]\nstart = true\n",
            "[sessions]\nagents_start_without_asking = true\nagents_start_limit = \"none\"\n",
            "[sessions]\nagents_restart_without_asking = true\n",
            "[browser]\nagent_read_sites = [\"docs.rs\"]\n",
            "[browser]\nagent_read_sites = [\"*\", \"x\"]\nagent_sites = 1\n",
            "[sessions]\nagents_restart_without_asking = \"yes\"\n",
            "[agent-channel]\nstart = true\n[sessions]\nagents_restart_without_asking = true\n\
             agents_start_limit = 2\n[keys]\n\"C-x z\" = \"no-such-command\"\n",
            "not toml [",
        ] {
            for group_writes in [false, true] {
                assert_eq!(
                    of_text(text, group_writes),
                    as_launched(text, group_writes),
                    "{text:?} {group_writes}"
                );
            }
        }
        let all = of_text(
            "[agent-channel]\nstart = true\n[sessions]\nagents_start_without_asking = true\n\
             agents_start_limit = 2\nagents_restart_without_asking = true\n",
            false,
        );
        assert!(all.channel_start && all.starts.on && all.restarts);
        assert_eq!(all.starts.limit, StartLimit::Most(2));
    }

    #[test]
    fn a_deeply_nested_file_is_read_and_dropped_on_the_configuration_s_stack() {
        let text = format!("x = {}{}", "[".repeat(5_000), "]".repeat(5_000));
        let read = std::thread::Builder::new()
            .stack_size(crate::config::STACK)
            .spawn(move || of_text(&text, false))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(read, LaunchOnly::default());
    }
}
