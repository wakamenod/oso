//! What the user configuration file would apply at the next start, of the settings that widen
//! what agents may do and apply only from oso's start (ADR 0230): read again for an agent's
//! restart, so that a file an agent changed is never applied by a restart no one was asked
//! about. And the rule by which a look applies such a setting, [`launch_switch`].
//!
//! Must not depend on: `app` or `dispatch`. [`next_launch`] reads the file, so the caller runs
//! it off the UI thread, on a thread with [`super::STACK`], as the configuration's own thread
//! does.

use std::path::Path;

use toml::de::DeTable;

use super::changes::Look;
use super::checked::{Unread, read};
use super::in_force::InForce;
use super::problems::Found;
use super::session_driver::{AgentDrivers, named};
use super::{Settings, settings, tear_down};
use crate::sessions::driver::Driver;
use crate::sessions::tools::StartLimit;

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
                "sessions" => read.sessions = super::sessions::sessions(value, &mut found),
                "browser" => read.browser = super::browser::browser(value, &mut found),
                "spaces" => read.spaces = super::spaces::spaces(value, &mut found),
                _ => {}
            }
        }
        tear_down(root.into_inner());
    }
    LaunchOnly::of(&InForce::of(&read, &[]), group_writes)
}

/// Whether sessions oso hosts may start sessions without asking, and how many each, as
/// `[sessions]` says at oso's start (ADR 0135).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentStarts {
    /// `agents_start_without_asking`.
    pub on: bool,
    /// `agents_start_limit`.
    pub limit: StartLimit,
}

impl Default for AgentStarts {
    fn default() -> Self {
        Self {
            on: false,
            limit: StartLimit::Most(super::sessions::AGENTS_START_LIMIT),
        }
    }
}

impl AgentStarts {
    /// What `sessions` asks for.
    pub(super) fn of(sessions: &super::sessions::Sessions) -> Self {
        Self {
            on: sessions.agents_start_without_asking,
            limit: sessions.agents_start_limit(),
        }
    }
}

/// What a launch's look applies of the settings that widen what agents may do and apply only
/// from oso's start: what an agent's restart would apply (ADR 0230).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchOnly {
    /// `[agent-channel] start`, from a file no group can change.
    pub channel_start: bool,
    /// `[sessions] agents_start_without_asking` and `agents_start_limit`.
    pub starts: AgentStarts,
    /// `[sessions] agents_restart_without_asking`, from a file no group can change.
    pub restarts: bool,
    /// `[sessions] orchestrators_remove_worktrees_without_asking`, from a file no group can
    /// change (ADR 0331).
    pub removes: bool,
    /// `[sessions] opencode_permissions = "own"`, from a file no group can change (ADR 0341).
    pub opencode_own: bool,
    /// `[sessions] agent_drivers`, from a file no group can change (ADR 0341).
    pub agent_drivers: AgentDrivers,
    /// `[spaces] orchestrator-driver`, from a file no group can change (ADR 0341).
    pub orchestrators: Driver,
    /// `[browser] agent_read_sites`, from a file no group can change (ADR 0293): what the
    /// person is asked about at the start, if it is wider than what they said `y` to.
    pub read_sites: Vec<String>,
}

impl LaunchOnly {
    /// What a launch's look of `in_force`, from a file a group can change or not, applies.
    pub fn of(in_force: &InForce, group_writes: bool) -> Self {
        let starts = AgentStarts::of(&in_force.sessions);
        Self {
            channel_start: in_force.agent_channel_start && !group_writes,
            starts: AgentStarts {
                on: starts.on && !group_writes,
                ..starts
            },
            restarts: in_force.sessions.agents_restart_without_asking && !group_writes,
            removes: in_force
                .sessions
                .orchestrators_remove_worktrees_without_asking
                && !group_writes,
            opencode_own: in_force.sessions.drivers.own_permissions && !group_writes,
            agent_drivers: if group_writes {
                AgentDrivers::Own
            } else {
                in_force.sessions.drivers.for_agents
            },
            orchestrators: if group_writes {
                Driver::default()
            } else {
                in_force.spaces.orchestrators
            },
            read_sites: if group_writes {
                Vec::new()
            } else {
                in_force.agent_read_sites.clone()
            },
        }
    }

    /// Each of these settings that `next` applies otherwise, as `config.toml` spells it.
    pub fn changed(&self, next: &Self) -> Vec<String> {
        let mut changed = Vec::new();
        if self.channel_start != next.channel_start {
            changed.push(format!("[agent-channel] start = {}", next.channel_start));
        }
        if self.starts.on != next.starts.on {
            let on = next.starts.on;
            changed.push(format!("[sessions] agents_start_without_asking = {on}"));
        }
        if self.starts.limit != next.starts.limit {
            let limit = spelled(next.starts.limit);
            changed.push(format!("[sessions] agents_start_limit = {limit}"));
        }
        if self.restarts != next.restarts {
            let on = next.restarts;
            changed.push(format!("[sessions] agents_restart_without_asking = {on}"));
        }
        if self.removes != next.removes {
            let on = next.removes;
            changed.push(format!(
                "[sessions] orchestrators_remove_worktrees_without_asking = {on}"
            ));
        }
        if self.opencode_own != next.opencode_own {
            let who = permissions(next.opencode_own);
            changed.push(format!("[sessions] opencode_permissions = {who}"));
        }
        if self.agent_drivers != next.agent_drivers {
            let list = next.agent_drivers.spelled();
            changed.push(format!("[sessions] agent_drivers = {list}"));
        }
        if self.orchestrators != next.orchestrators {
            let driver = named(next.orchestrators);
            changed.push(format!("[spaces] orchestrator-driver = {driver}"));
        }
        if self.read_sites != next.read_sites {
            let sites: Vec<String> = (next.read_sites.iter())
                .map(|site| format!("\"{site}\""))
                .collect();
            changed.push(format!(
                "[browser] agent_read_sites = [{}]",
                sites.join(", ")
            ));
        }
        changed
    }
}

/// A switch that widens what agents may do, `key` as `config.toml` spells it, `now` and `then`
/// before: decided at the launch's look only and never from a file a group can change, as
/// [`InForce::agent_starts`] decides starts; a later change says it applies from the next start
/// (ADR 0230, ADR 0331). `name` is the file's.
pub(super) fn launch_switch(
    key: &str,
    values: (bool, bool),
    look: Look,
    name: &str,
) -> (Option<bool>, Option<String>) {
    let spelled = |on| if on { "true" } else { "false" };
    launch_value(key, values, spelled, look, name)
}

/// `[sessions] agent_drivers` on `look`, by [`launch_value`]'s rules (ADR 0341).
pub(super) fn agent_drivers(
    now: &InForce,
    before: &InForce,
    look: Look,
    name: &str,
) -> (Option<AgentDrivers>, Option<String>) {
    let listed = |in_force: &InForce| in_force.sessions.drivers.for_agents;
    launch_value(
        "[sessions] agent_drivers",
        (listed(now), listed(before)),
        AgentDrivers::spelled,
        look,
        name,
    )
}

/// `[spaces] orchestrator-driver` on `look`, by [`launch_value`]'s rules (ADR 0341).
pub(super) fn orchestrators(
    now: &InForce,
    before: &InForce,
    look: Look,
    name: &str,
) -> (Option<Driver>, Option<String>) {
    let values = (now.spaces.orchestrators, before.spaces.orchestrators);
    launch_value("[spaces] orchestrator-driver", values, named, look, name)
}

/// [`launch_switch`] for a setting whose values `config.toml` spells as `spelled` does. Any but the
/// default one may widen what agents may do.
pub(super) fn launch_value<T: Copy + Default + PartialEq>(
    key: &str,
    (now, then): (T, T),
    spelled: fn(T) -> &'static str,
    look: Look,
    name: &str,
) -> (Option<T>, Option<String>) {
    if look.launch {
        if now != T::default() && look.group_writes {
            let refused =
                format!("{name}: {key} not applied: other users in a group can change it");
            return (Some(T::default()), Some(refused));
        }
        return (Some(now), None);
    }
    let later = (now != then).then(|| {
        let now = spelled(now);
        format!("{name}: {key} = {now} applies from the next start")
    });
    (None, later)
}

/// `[sessions] opencode_permissions` as `config.toml` spells it.
pub(super) fn permissions(own: bool) -> &'static str {
    if own { "\"own\"" } else { "\"ask\"" }
}

/// `limit` as `config.toml` spells it.
pub(super) fn spelled(limit: StartLimit) -> String {
    match limit {
        StartLimit::Most(most) => most.to_string(),
        StartLimit::Unlimited => "\"none\"".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::LaunchOnly;
    use super::of_text;
    use crate::config::Builtin;
    use crate::config::in_force::InForce;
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
    fn a_group_s_file_never_lets_orchestrators_remove_worktrees_unasked() {
        let text = "[sessions]\norchestrators_remove_worktrees_without_asking = true\n";
        for group_writes in [false, true] {
            assert_eq!(
                of_text(text, group_writes),
                as_launched(text, group_writes),
                "{group_writes}"
            );
        }
        assert!(of_text(text, false).removes);
        assert!(
            !of_text(text, true).removes,
            "other users in a group can change it"
        );
        assert!(!of_text("", false).removes, "off by default");
        assert_eq!(
            LaunchOnly::default().changed(&of_text(text, false)),
            vec!["[sessions] orchestrators_remove_worktrees_without_asking = true".to_owned()],
            "a restart that would turn it on asks"
        );
    }

    #[cfg(feature = "dev")]
    #[test]
    fn opencode_s_own_permissions_are_never_a_group_s_file_s_and_a_restart_names_them() {
        let text = "[sessions]\nopencode_permissions = \"own\"\n";
        for group_writes in [false, true] {
            assert_eq!(
                of_text(text, group_writes),
                as_launched(text, group_writes),
                "{group_writes}"
            );
        }
        let own = of_text(text, false);
        assert!(own.opencode_own);
        assert!(!of_text(text, true).opencode_own);
        let asks = LaunchOnly::default();
        assert_eq!(
            asks.changed(&own),
            ["[sessions] opencode_permissions = \"own\""]
        );
        assert_eq!(
            own.changed(&asks),
            ["[sessions] opencode_permissions = \"ask\""]
        );
    }

    #[cfg(feature = "dev")]
    #[test]
    fn the_orchestrators_driver_is_never_a_group_s_file_s_and_a_restart_names_it() {
        use crate::sessions::driver::Driver;
        let text = "[spaces]\norchestrator-driver = \"opencode\"\n";
        for group_writes in [false, true] {
            assert_eq!(
                of_text(text, group_writes),
                as_launched(text, group_writes),
                "{group_writes}"
            );
        }
        let opencode = of_text(text, false);
        assert_eq!(opencode.orchestrators, Driver::Opencode);
        assert_eq!(of_text(text, true).orchestrators, Driver::Claude);
        let claude = LaunchOnly::default();
        assert_eq!(
            claude.changed(&opencode),
            ["[spaces] orchestrator-driver = \"opencode\""]
        );
        assert_eq!(
            opencode.changed(&claude),
            ["[spaces] orchestrator-driver = \"claude\""]
        );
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
