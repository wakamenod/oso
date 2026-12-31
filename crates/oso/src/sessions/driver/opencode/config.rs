//! What oso tells one `opencode acp` (ADR 0341, sections 4, 5 and 7): its line, the JSON of
//! `OPENCODE_CONFIG_CONTENT`, for that process alone, and the variable beside it. Nothing is
//! written to opencode's files, and none of the person's is read.
//!
//! Must not depend on: `app`, threads, the file system or processes; plain functions over values.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::channel::mcp::SESSION_VARIABLE;
use crate::sessions::identity::{Origin, SessionId};

/// The arguments after `opencode`: the protocol on standard input and output, and nothing else.
pub const ARGUMENTS: [&str; 1] = ["acp"];

/// oso's configuration for one process. It outranks the person's and the project's files, but for
/// policies and managed settings; a login profile that exports it replaces oso's.
pub const CONTENT_VARIABLE: &str = "OPENCODE_CONFIG_CONTENT";

/// Keeps opencode from updating itself: oso never installs or updates it.
pub const NO_UPDATE_VARIABLE: &str = "OPENCODE_DISABLE_AUTOUPDATE";

/// opencode's flags, a list with commas, of which the last word on one counts, over every configuration.
pub const FLAGS_VARIABLE: &str = "OPENCODE_FLAGS";

/// The names oso gives values of its own, whatever `[sessions] env` passes: those of [`variables`], and the
/// flags, by [`flags`].
pub const SET: [&str; 3] = [CONTENT_VARIABLE, NO_UPDATE_VARIABLE, FLAGS_VARIABLE];

/// The value of [`FLAGS_VARIABLE`]: `passed`, what the person's environment has of it, and opencode's
/// experimental `machines` off behind it. With that on a session may work in a directory that the plugin's hook does not know.
/// A login shell's profile comes later, so the script of `sessions::launch` sets it again.
pub fn flags(passed: Option<OsString>) -> OsString {
    let mut flags = passed.unwrap_or_default();
    flags.push(",-machines");
    flags
}

/// Who decides what asks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Permissions {
    /// oso: everything asks but [`FREE`], by the plugin's hook and the policies together.
    #[default]
    Ask,
    /// The person's own configuration of opencode, as it is.
    Own,
}

impl Permissions {
    /// Of a session that started as `origin` says, by its record, `own` being whether the person's
    /// setting has opencode's own configuration decide: that counts only where the person started it,
    /// a worktree made from another session too. An agent's start keeps oso's rules, one that the
    /// person allowed as well (ADR 0341, step 9.2).
    pub fn of(origin: Origin, own: bool) -> Self {
        if own && origin == Origin::Person {
            Self::Own
        } else {
            Self::Ask
        }
    }
}

/// What may run unasked. The plugin's text has the same list, as a test checks.
pub const FREE: [&str; 5] = ["read", "glob", "grep", "question", "subagent"];

/// oso's tools that only read, by the names opencode gives them: a space's orchestrator calls them unasked
/// (ADR 0341, step 9.5). They are in the plugin's list too, which frees nothing that no policy allows.
pub const READS_OF_OSO: [&str; 5] = [
    "oso_session_list",
    "oso_session_state",
    "oso_space_status",
    "oso_worktree_list",
    "oso_session_report_read",
];

/// The one tool of oso's that changes something and goes unasked, in a session that another session started
/// alone: it files its report (ADR 0352, section 8). It is in the plugin's list too, as [`READS_OF_OSO`] are.
pub const REPORT_OF_OSO: &str = "oso_session_report";

/// oso's tools for devices that every session calls unasked where oso shows devices (ADR 0382): the first has a
/// question of oso's own, and the second gives nothing without a loan. They are in the plugin's list too.
pub const DEVICES_OF_OSO: [&str; 2] = ["oso_device_ask", "oso_device_look"];

/// The plugins of opencode's that bring its own tools for sessions, worktrees and automations. Those
/// tools do not ask, and no policy shuts them.
const TOOLS: [&str; 4] = [
    "opencode.tools",
    "opencode.tool.cross-session",
    "opencode.tool.session-interrupt",
    "opencode.tool.automation",
];

/// Whether a session has opencode's own tools, [`TOOLS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tools {
    On,
    Off,
}

impl Tools {
    /// Only for a session that the person started by a key, by its record: with no parent, and that no
    /// space `orchestrates` with, now or before. A start that an agent asked for and the person
    /// allowed is the agent's.
    pub fn of(origin: Origin, has_parent: bool, orchestrates: bool) -> Self {
        if origin == Origin::Person && !has_parent && !orchestrates {
            Self::On
        } else {
            Self::Off
        }
    }
}

/// What a configuration is made of.
#[derive(Debug, Clone, Copy)]
pub struct Parts<'a> {
    pub oso: &'a Path,
    pub oso_pid: u32,
    pub session: &'a SessionId,
    /// The directory that holds the plugin's `index.js`: opencode refuses the path of a file.
    pub plugin: &'a Path,
    pub socket: &'a Path,
    pub permissions: Permissions,
    /// Heard only where oso decides what asks.
    pub tools: Tools,
    /// The directories it also reads unasked, by their real paths (step 9.4). Heard only where oso decides
    /// what asks.
    pub reads: &'a [PathBuf],
    /// Whether it runs in a space's own directory, which then gives no configuration.
    pub in_space: bool,
    /// What a space's orchestrator is told, in files, by their whole paths; `None` for any other session. With
    /// them [`READS_OF_OSO`] go unasked.
    pub orders: Option<&'a [PathBuf; 2]>,
    /// Another session started it, so [`REPORT_OF_OSO`] goes unasked. Heard only where oso decides what asks.
    pub reports: bool,
}

/// A path that JSON cannot hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotUtf8;

/// The variables of [`SET`] but for the flags, with their values.
///
/// # Errors
///
/// A path of `parts` is not UTF-8.
pub fn variables(parts: &Parts<'_>) -> Result<Vec<(String, OsString)>, NotUtf8> {
    let mut set = vec![
        (CONTENT_VARIABLE.to_owned(), content(parts)?.into()),
        (NO_UPDATE_VARIABLE.to_owned(), "1".into()),
    ];
    if parts.in_space {
        set.extend(NO_PROJECT_VARIABLES.map(|name| (name.to_owned(), "1".into())));
    }
    Ok(set)
}

/// Keep opencode from reading the project's own configuration. It has two names for this, and the first, once it
/// is set, counts alone, whatever its value: so both are set (measured with opencode 2.6.7).
pub const NO_PROJECT_VARIABLES: [&str; 2] = [
    "OPENCODE_CONFIG_PROJECT_DISABLE",
    "OPENCODE_DISABLE_PROJECT_CONFIG",
];

/// Where opencode reads the person's configuration, for a process that is to read none of it.
pub const DIRECTORY_VARIABLE: &str = "OPENCODE_CONFIG_DIR";

/// Keeps opencode from what it takes over of Claude Code's.
pub const NO_CLAUDE_VARIABLE: &str = "OPENCODE_DISABLE_CLAUDE_CODE";

/// The variable that keeps opencode from fetching its list of models, which one that only reads has no use for.
pub const NO_MODELS_VARIABLE: &str = "OPENCODE_DISABLE_MODELS_FETCH";

/// The file of configuration a person may name, which a process that only reads is not given.
pub const FILE_VARIABLE: &str = "OPENCODE_CONFIG";

/// The variables of a process that only reads a conversation's earlier turns (ADR 0341, step 7.4): `empty` is a
/// directory with nothing in it. It has no plugin and no server, neither oso's nor the person's, no model that
/// could answer, and every call that would ask is refused. As it was measured with opencode 2.6.7: with other names in
/// it, opencode refuses the load.
///
/// # Errors
///
/// `empty` is not UTF-8.
pub fn reading(empty: &Path) -> Result<Vec<(String, OsString)>, NotUtf8> {
    let empty = empty.to_str().ok_or(NotUtf8)?;
    let content = json!({
        "model": "none/none",
        // Without a model opencode refuses the load. Nothing listens at this port.
        "providers": { "none": {
            "name": "None",
            "package": "@opencode/ai/providers/openai-compatible",
            "settings": { "baseURL": "http://127.0.0.1:9/v1", "apiKey": "none" },
            "models": { "none": { "name": "None" } },
        } },
        "policies": [
            { "action": "experimental.tool.auto", "resource": "*", "effect": "deny" },
            { "action": "experimental.permission.save", "resource": "*", "effect": "deny" },
        ],
    });
    let [project, project_too] = NO_PROJECT_VARIABLES;
    Ok(vec![
        (CONTENT_VARIABLE.to_owned(), content.to_string().into()),
        (NO_UPDATE_VARIABLE.to_owned(), "1".into()),
        (project.to_owned(), "1".into()),
        (project_too.to_owned(), "1".into()),
        (NO_CLAUDE_VARIABLE.to_owned(), "1".into()),
        (NO_MODELS_VARIABLE.to_owned(), "1".into()),
        (DIRECTORY_VARIABLE.to_owned(), empty.into()),
    ])
}

/// The value of [`CONTENT_VARIABLE`].
fn content(parts: &Parts<'_>) -> Result<String, NotUtf8> {
    let text = |path: &Path| path.to_str().map(str::to_owned).ok_or(NotUtf8);
    let hook = parts.permissions == Permissions::Ask;
    let pid = parts.oso_pid.to_string();
    let mut config = json!({
        "plugins": [{
            "package": text(parts.plugin)?,
            "options": { "socket": text(parts.socket)?, "hook": hook },
        }],
        "mcp": { "servers": { "oso": {
            "type": "local",
            "command": [text(parts.oso)?, "mcp", "--pid", pid, "--claim"],
            "environment": { SESSION_VARIABLE: parts.session.as_str() },
            "codemode": false,
        } } },
        // opencode unloads an idle directory after an hour, oso's plugin with it.
        "experimental": { "location_idle_timeout": false },
    });
    if hook {
        let reads = (parts.reads.iter()).map(|dir| text(dir));
        let reads = reads.collect::<Result<Vec<String>, NotUtf8>>()?;
        config["policies"] = policies(&reads, parts.orders.is_some(), parts.reports);
        if !reads.is_empty() {
            config["plugins"][0]["options"]["reads"] = reads.into();
        }
    }
    if let Some(orders) = parts.orders {
        let orders = orders.iter().map(|file| text(file));
        config["instructions"] = orders.collect::<Result<Vec<String>, NotUtf8>>()?.into();
    }
    if hook && parts.tools == Tools::Off {
        let off = TOOLS.map(|name| Value::from(format!("-{name}")));
        config["plugins"]
            .as_array_mut()
            .expect("a list")
            .extend(off);
    }
    Ok(config.to_string())
}

/// Nothing is allowed unasked but [`FREE`], and what the plugin's hook lets through below `reads`: a policy
/// takes a path as a pattern and as it is written, so it alone would allow more. One that `orchestrates` has
/// [`READS_OF_OSO`] too, and one that `reports` [`REPORT_OF_OSO`]. On a Mac each has [`DEVICES_OF_OSO`]. No approval is saved or used.
fn policies(reads: &[String], orchestrates: bool, reports: bool) -> Value {
    let rule = |action: &str, resource: &str, effect: &str| json!({ "action": action, "resource": resource, "effect": effect });
    let auto = "experimental.tool.auto";
    let mut rules = vec![rule(auto, "*", "deny")];
    rules.extend(FREE.map(|name| rule(auto, &format!("{name}:*"), "allow")));
    if orchestrates {
        rules.extend(READS_OF_OSO.map(|name| rule(auto, &format!("{name}:*"), "allow")));
    }
    if reports {
        rules.push(rule(auto, &format!("{REPORT_OF_OSO}:*"), "allow"));
    }
    if cfg!(target_os = "macos") {
        rules.extend(DEVICES_OF_OSO.map(|name| rule(auto, &format!("{name}:*"), "allow")));
    }
    let outside = |dir: &String| rule(auto, &format!("external_directory:{dir}/*"), "allow");
    rules.extend(reads.iter().map(outside));
    rules.push(rule("experimental.permission.save", "*", "deny"));
    Value::Array(rules)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use serde_json::{Value, json};

    use super::{
        ARGUMENTS, CONTENT_VARIABLE, DEVICES_OF_OSO, DIRECTORY_VARIABLE, FILE_VARIABLE,
        FLAGS_VARIABLE, FREE, NO_CLAUDE_VARIABLE, NO_MODELS_VARIABLE, NO_PROJECT_VARIABLES,
        NO_UPDATE_VARIABLE, Parts, Permissions, READS_OF_OSO, REPORT_OF_OSO, SET, Tools, flags,
        reading, variables,
    };
    use crate::sessions::identity::{Origin, SessionId};

    /// The bytes that were measured: opencode takes a name it does not know for nothing said.
    #[test]
    fn a_process_that_only_reads_has_nothing_of_the_persons_and_nothing_that_answers() {
        let set = reading(Path::new("/state/empty")).unwrap();
        let of = |name: &str| {
            let found = set.iter().find(|(set, _)| set == name);
            found.map(|(_, value)| value.to_str().unwrap().to_owned())
        };
        assert_eq!(of(DIRECTORY_VARIABLE).as_deref(), Some("/state/empty"));
        for on in [
            NO_PROJECT_VARIABLES[0],
            NO_PROJECT_VARIABLES[1],
            NO_UPDATE_VARIABLE,
            NO_CLAUDE_VARIABLE,
            NO_MODELS_VARIABLE,
        ] {
            assert_eq!(of(on).as_deref(), Some("1"), "{on}");
        }
        assert_eq!(of(FILE_VARIABLE), None);
        let content: Value = serde_json::from_str(&of(CONTENT_VARIABLE).unwrap()).unwrap();
        let none = json!({
            "name": "None",
            "package": "@opencode/ai/providers/openai-compatible",
            "settings": { "baseURL": "http://127.0.0.1:9/v1", "apiKey": "none" },
            "models": { "none": { "name": "None" } },
        });
        let deny = |action: &str| json!({ "action": action, "resource": "*", "effect": "deny" });
        let whole = json!({
            "model": "none/none",
            "providers": { "none": none },
            "policies": [deny("experimental.tool.auto"), deny("experimental.permission.save")],
        });
        assert_eq!(content, whole);
    }

    /// The variables of a session whose permissions are `permissions`, with `tools`.
    fn made_with(permissions: Permissions, tools: Tools) -> Vec<(String, std::ffi::OsString)> {
        made_reading(permissions, tools, &[])
    }

    /// As [`made_with`], with the directories it also `reads`.
    fn made_reading(
        permissions: Permissions,
        tools: Tools,
        reads: &[PathBuf],
    ) -> Vec<(String, std::ffi::OsString)> {
        let session = SessionId::from_random([7; 16]);
        variables(&Parts {
            oso: Path::new("/opt/oso \"x\"/oso"),
            oso_pid: 4242,
            session: &session,
            plugin: Path::new("/state/opencode-plugin"),
            socket: Path::new("/run/oso.sock"),
            permissions,
            tools,
            reads,
            in_space: false,
            orders: None,
            reports: false,
        })
        .unwrap()
    }

    fn made(permissions: Permissions) -> Vec<(String, std::ffi::OsString)> {
        made_with(permissions, Tools::On)
    }

    fn content(permissions: Permissions) -> Value {
        let made = made(permissions);
        serde_json::from_str(made[0].1.to_str().unwrap()).unwrap()
    }

    /// The whole configuration, but for the policies.
    fn whole(hook: bool) -> Value {
        json!({
            "plugins": [{
                "package": "/state/opencode-plugin",
                "options": { "socket": "/run/oso.sock", "hook": hook },
            }],
            "mcp": { "servers": { "oso": {
                "type": "local",
                "command": ["/opt/oso \"x\"/oso", "mcp", "--pid", "4242", "--claim"],
                "environment": { "OSO_SESSION": SessionId::from_random([7; 16]).as_str() },
                "codemode": false,
            } } },
            "experimental": { "location_idle_timeout": false },
        })
    }

    #[test]
    fn everything_asks_but_what_is_free_and_no_approval_is_saved() {
        let mut expected = whole(true);
        expected["policies"] = json!([
            { "action": "experimental.tool.auto", "resource": "*", "effect": "deny" },
            { "action": "experimental.tool.auto", "resource": "read:*", "effect": "allow" },
            { "action": "experimental.tool.auto", "resource": "glob:*", "effect": "allow" },
            { "action": "experimental.tool.auto", "resource": "grep:*", "effect": "allow" },
            { "action": "experimental.tool.auto", "resource": "question:*", "effect": "allow" },
            { "action": "experimental.tool.auto", "resource": "subagent:*", "effect": "allow" },
            { "action": "experimental.permission.save", "resource": "*", "effect": "deny" },
        ]);
        if cfg!(target_os = "macos") {
            let rules = expected["policies"].as_array_mut().unwrap();
            for (at, tool) in DEVICES_OF_OSO.into_iter().enumerate() {
                let rule = json!({ "action": "experimental.tool.auto", "resource": format!("{tool}:*"), "effect": "allow" });
                rules.insert(6 + at, rule);
            }
        }
        assert_eq!(content(Permissions::Ask), expected);
        assert_eq!(
            content(Permissions::default()),
            expected,
            "the default asks"
        );
    }

    #[test]
    fn with_the_person_s_own_permissions_neither_the_hook_nor_a_policy_is_set() {
        assert_eq!(content(Permissions::Own), whole(false));
    }

    #[test]
    fn opencodes_own_tools_are_off_where_an_agent_started_the_session() {
        let read = |permissions| -> Value {
            let made = made_with(permissions, Tools::Off);
            serde_json::from_str(made[0].1.to_str().unwrap()).unwrap()
        };
        let mut expected = content(Permissions::Ask);
        expected["plugins"].as_array_mut().unwrap().extend([
            json!("-opencode.tools"),
            json!("-opencode.tool.cross-session"),
            json!("-opencode.tool.session-interrupt"),
            json!("-opencode.tool.automation"),
        ]);
        assert_eq!(read(Permissions::Ask), expected);
        assert_eq!(read(Permissions::Own), whole(false), "the person's own");
    }

    /// The policy lets the question pass and the plugin's hook judges it: neither alone does.
    #[test]
    fn the_directories_it_also_reads_are_told_to_the_policies_and_to_the_hook() {
        let reads = [PathBuf::from("/src/back"), PathBuf::from("/src/a b[1]")];
        let read = |permissions| -> Value {
            let made = made_reading(permissions, Tools::On, &reads);
            serde_json::from_str(made[0].1.to_str().unwrap()).unwrap()
        };
        let mut expected = content(Permissions::Ask);
        expected["plugins"][0]["options"]["reads"] = json!(["/src/back", "/src/a b[1]"]);
        let rules = expected["policies"].as_array_mut().unwrap();
        let last = rules.pop().unwrap();
        assert_eq!(last["action"], "experimental.permission.save");
        rules.extend(["/src/back", "/src/a b[1]"].map(|dir| {
            json!({
                "action": "experimental.tool.auto",
                "resource": format!("external_directory:{dir}/*"),
                "effect": "allow",
            })
        }));
        rules.push(last);
        assert_eq!(read(Permissions::Ask), expected);
        assert_eq!(read(Permissions::Own), whole(false), "the person's own");
    }

    /// At a start and at each resume, whatever the setting was before.
    #[test]
    fn the_persons_own_rules_hold_only_where_the_person_started_the_session() {
        assert_eq!(Permissions::of(Origin::Person, true), Permissions::Own);
        for origin in [
            Origin::Person,
            Origin::Answered,
            Origin::Unasked,
            Origin::Unknown,
        ] {
            assert_eq!(Permissions::of(origin, false), Permissions::Ask);
            if origin != Origin::Person {
                assert_eq!(
                    Permissions::of(origin, true),
                    Permissions::Ask,
                    "{origin:?}"
                );
            }
        }
    }

    #[test]
    fn only_a_session_the_person_started_has_opencodes_own_tools() {
        assert_eq!(Tools::of(Origin::Person, false, false), Tools::On);
        for (origin, has_parent, orchestrates) in [
            (Origin::Answered, false, false),
            (Origin::Unasked, false, false),
            (Origin::Unknown, false, false),
            (Origin::Person, true, false),
            (Origin::Person, false, true),
        ] {
            let tools = Tools::of(origin, has_parent, orchestrates);
            assert_eq!(tools, Tools::Off, "{origin:?} {has_parent} {orchestrates}");
        }
    }

    #[test]
    fn the_line_is_acp_alone_and_the_variables_are_the_two_named() {
        assert_eq!(ARGUMENTS, ["acp"]);
        let made = made(Permissions::Ask);
        let names: Vec<&str> = made.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, SET[..2]);
        assert_eq!(SET[2], FLAGS_VARIABLE);
        assert_eq!(flags(None), ",-machines");
        assert_eq!(flags(Some("all".into())), "all,-machines");
        assert_eq!(names, [CONTENT_VARIABLE, NO_UPDATE_VARIABLE]);
        assert_eq!(made[1].1, "1");
    }

    /// Only a space's orchestrator is told its orders and has oso's reading tools unasked; whoever runs in the
    /// space's directory takes no configuration of it.
    #[test]
    fn an_orchestrator_is_told_its_orders_and_calls_the_tools_that_only_read_unasked() {
        let session = SessionId::from_random([7; 16]);
        let orders = ["/state/a/orders.md", "/state/a/space.md"].map(PathBuf::from);
        let of = |in_space, orders, reports| {
            let set = variables(&Parts {
                oso: Path::new("/oso"),
                oso_pid: 1,
                session: &session,
                plugin: Path::new("/plugin"),
                socket: Path::new("/socket"),
                permissions: Permissions::Ask,
                tools: Tools::Off,
                reads: &[],
                in_space,
                orders,
                reports,
            })
            .unwrap();
            let content: Value = serde_json::from_str(set[0].1.to_str().unwrap()).unwrap();
            let names: Vec<String> = set.into_iter().skip(2).map(|(name, _)| name).collect();
            (content, names)
        };
        let allowed = |content: &Value| -> Vec<String> {
            let rules = content["policies"].as_array().unwrap().iter();
            let free = rules.filter(|rule| rule["effect"] == "allow");
            free.map(|rule| rule["resource"].as_str().unwrap().to_owned())
                .collect()
        };
        let named = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| format!("{name}:*")).collect()
        };
        let devices = match cfg!(target_os = "macos") {
            true => named(&DEVICES_OF_OSO),
            false => Vec::new(),
        };
        let (plain, set) = of(false, None, false);
        assert_eq!((&plain["instructions"], set.len()), (&Value::Null, 0));
        assert_eq!(allowed(&plain), [named(&FREE), devices.clone()].concat());
        let (before, set) = of(true, None, false);
        assert_eq!(before, plain, "one that orchestrated before");
        assert_eq!(set, NO_PROJECT_VARIABLES);
        let (now, set) = of(true, Some(&orders), false);
        assert_eq!(set, NO_PROJECT_VARIABLES);
        assert_eq!(now["instructions"], json!(orders));
        assert_eq!(
            allowed(&now),
            [named(&FREE), named(&READS_OF_OSO), devices.clone()].concat()
        );
        // One that another session started files its report unasked, and has nothing else for it.
        let (worker, _) = of(false, None, true);
        assert_eq!(
            allowed(&worker),
            [named(&FREE), named(&[REPORT_OF_OSO]), devices].concat()
        );
        // Nothing is allowed after a rule that denies all: the later one counts.
        assert_eq!(now["policies"][0]["effect"], "deny");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_utf_8_is_refused() {
        use std::os::unix::ffi::OsStrExt;
        let odd = Path::new(std::ffi::OsStr::from_bytes(b"/\xff"));
        let session = SessionId::from_random([7; 16]);
        let good = Parts {
            oso: Path::new("/oso"),
            oso_pid: 1,
            session: &session,
            plugin: Path::new("/plugin"),
            socket: Path::new("/socket"),
            permissions: Permissions::Ask,
            tools: Tools::On,
            reads: &[],
            in_space: false,
            orders: None,
            reports: false,
        };
        assert!(variables(&good).is_ok());
        let odd_read = [PathBuf::from(odd)];
        let odd_orders = [PathBuf::from("/orders"), PathBuf::from(odd)];
        for parts in [
            Parts { oso: odd, ..good },
            Parts {
                plugin: odd,
                ..good
            },
            Parts {
                socket: odd,
                ..good
            },
            Parts {
                reads: &odd_read,
                ..good
            },
            Parts {
                orders: Some(&odd_orders),
                ..good
            },
        ] {
            assert!(variables(&parts).is_err());
        }
    }
}
