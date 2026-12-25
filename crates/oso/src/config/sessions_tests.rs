//! The tests of `[sessions]` in [`parse`](super::parse): `claude`'s path and `env`'s names, and
//! what is reported of bad ones (ADR 0121).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use std::path::PathBuf;

use super::tests::{Fixture, messages};
use crate::sessions::tools::StartLimit;

#[test]
fn claude_is_an_absolute_path() {
    let f = Fixture::new();
    let absolute = if cfg!(windows) {
        "C:/bin/claude"
    } else {
        "/opt/bin/claude"
    };
    let loaded = f.parse(&format!("[sessions]\nclaude = \"{absolute}\"\n"));
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert_eq!(
        loaded.settings.sessions.claude,
        Some(PathBuf::from(absolute))
    );
    for (value, said) in [
        ("\"claude\"", "takes an absolute path on this computer"),
        (
            "\"//host/claude\"",
            "takes an absolute path on this computer",
        ),
        ("3", "takes the absolute path of claude, not a number"),
    ] {
        let loaded = f.parse(&format!("[sessions]\nclaude = {value}\n"));
        let messages = messages(&loaded);
        assert_eq!(messages.len(), 1, "{value}");
        assert!(messages[0].ends_with(said), "{}", messages[0]);
        assert_eq!(loaded.settings.sessions.claude, None);
    }
}

#[test]
fn env_names_are_kept_and_refused_ones_said() {
    let f = Fixture::new();
    let loaded = f.parse(
        "[sessions]\nenv = [\"HTTPS_PROXY\", \"PATH\", \"LD_PRELOAD\", \"dyld_x\", \"A=B\", \"\", \"HTTPS_PROXY\", \"NODE_OPTIONS\"]\n",
    );
    assert_eq!(
        loaded.settings.sessions.env,
        ["HTTPS_PROXY", "NODE_OPTIONS"]
    );
    let messages = messages(&loaded);
    assert_eq!(messages.len(), 5, "{messages:?}");
    assert!(
        messages
            .iter()
            .all(|m| m.contains("[sessions] env cannot pass"))
    );
    let loaded = f.parse("[sessions]\nenv = \"HTTPS_PROXY\"\n");
    assert!(messages_of(&loaded).contains("takes a list of variables' names"));
    let many: Vec<String> = (0..=super::settings::MAX_ENV_NAMES)
        .map(|n| format!("\"V{n}\""))
        .collect();
    let loaded = f.parse(&format!("[sessions]\nenv = [{}]\n", many.join(", ")));
    assert!(messages_of(&loaded).contains("at most 64 names"));
    assert!(loaded.settings.sessions.env.is_empty());
    let loaded = f.parse("[sessions]\nshell = \"/bin/sh\"\n");
    assert!(
        messages_of(&loaded).contains("shell"),
        "an unknown key is said"
    );
}

#[test]
fn notify_toggles_default_and_are_set_one_by_one() {
    let f = Fixture::new();
    let loaded = f.parse("");
    let defaults = loaded.settings.sessions.notify;
    assert_eq!(
        (
            defaults.needs_input,
            defaults.done,
            defaults.failed,
            defaults.ready_for_review
        ),
        (true, true, true, false)
    );
    let loaded = f.parse("[sessions.notify]\ndone = false\nready_for_review = true\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    let notify = loaded.settings.sessions.notify;
    assert!(notify.needs_input && !notify.done && notify.failed && notify.ready_for_review);
}

#[test]
fn the_words_and_the_systems_sign_have_a_switch_each() {
    let f = Fixture::new();
    let ways = |text: &str| {
        let loaded = f.parse(text);
        assert_eq!(messages(&loaded), Vec::<String>::new());
        let notify = loaded.settings.sessions.notify;
        assert!(notify.needs_input, "which states are told is not theirs");
        (notify.words, notify.system)
    };
    assert_eq!(ways(""), (true, true));
    assert_eq!(ways("[sessions.notify]\nwords = false\n"), (false, true));
    assert_eq!(ways("[sessions.notify]\nsystem = false\n"), (true, false));
}

#[test]
fn a_wrong_notify_toggle_keeps_its_default_and_is_said() {
    let f = Fixture::new();
    let loaded = f.parse("[sessions.notify]\nfailed = \"no\"\nbanner = true\ndone = false\n");
    let said = messages_of(&loaded);
    assert!(
        said.contains("[sessions.notify] failed takes true or false, not a string"),
        "{said}"
    );
    assert!(said.contains("banner"), "{said}");
    let notify = loaded.settings.sessions.notify;
    assert!(notify.failed && !notify.done);
    let loaded = f.parse("[sessions]\nnotify = 3\n");
    assert!(messages_of(&loaded).contains("[sessions.notify]"));
    assert_eq!(loaded.settings.sessions.notify, Default::default());
}

#[test]
fn the_sound_is_off_and_takes_a_name_a_volume_and_a_beat() {
    use std::time::Duration;

    use crate::sessions::ringing::Rules;
    use crate::sessions::tone::Chosen;

    let f = Fixture::new();
    let sound = |text: &str| {
        let loaded = f.parse(text);
        assert_eq!(messages(&loaded), Vec::<String>::new());
        loaded.settings.sessions.sound
    };
    assert_eq!(sound(""), Rules::default());
    assert!(!sound("").on(), "shipped off");
    let set = "[sessions.notify]\nsound = \"calm\"\nvolume = 0.5\nrepeat = 60\nmost = 3\n";
    let minute = Duration::from_secs(60);
    assert_eq!(
        sound(set),
        Rules {
            tones: Chosen::named("calm").unwrap(),
            volume: 500,
            repeat: Some(minute),
            most: Some(3),
        }
    );
    let tones = |set: &str| sound(&format!("[sessions.notify]\nsound = {set}\n")).tones;
    assert_eq!(tones("\"all\""), Chosen::all());
    assert_eq!(tones("\"none\""), Chosen::default());
    let two = Chosen::named("pairs").unwrap();
    let two = two.and(Chosen::named("answer").unwrap());
    assert_eq!(tones("[\"answer\", \"pairs\"]"), two);
    let least = sound("[sessions.notify]\nvolume = 1\nrepeat = 0\nmost = 0\n");
    assert_eq!((least.volume, least.repeat, least.most), (1000, None, None));
}

#[test]
fn a_name_in_the_list_that_is_no_sound_is_said_and_the_others_stand() {
    let f = Fixture::new();
    let loaded = f.parse("[sessions.notify]\nsound = [\"calm\", \"horn\", 3]\n");
    let said = messages_of(&loaded);
    assert!(
        said.contains("not \"horn\"") && said.contains("not a number"),
        "{said}"
    );
    let calm = crate::sessions::tone::Chosen::named("calm");
    assert_eq!(Some(loaded.settings.sessions.sound.tones), calm);
}

#[test]
fn a_wrong_sound_setting_keeps_its_default_and_is_said() {
    let f = Fixture::new();
    for (line, said) in [
        (
            "sound = \"/tmp/a.wav\"",
            "sound takes \"none\", \"all\", a list or one of",
        ),
        (
            "sound = true",
            "sound takes \"none\", \"all\", a list or one of",
        ),
        ("volume = 1.5", "volume takes a number from 0 to 1"),
        ("volume = nan", "volume takes a number from 0 to 1"),
        ("repeat = 5", "repeat takes seconds from 30 to 3600"),
        ("most = -1", "most takes a number from 1 to 1000"),
    ] {
        let loaded = f.parse(&format!("[sessions.notify]\n{line}\n"));
        assert!(messages_of(&loaded).contains(said), "{line}");
        assert_eq!(loaded.settings.sessions.sound, Default::default(), "{line}");
    }
}

fn messages_of(loaded: &super::Loaded) -> String {
    messages(loaded).join("\n")
}

#[test]
fn steering_worktrees_is_off_until_set() {
    let f = Fixture::new();
    assert!(!f.parse("[sessions]\n").settings.sessions.steer_worktrees);
    let loaded = f.parse("[sessions]\nsteer_worktrees = true\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert!(loaded.settings.sessions.steer_worktrees);
    let loaded = f.parse("[sessions]\nsteer_worktrees = \"yes\"\n");
    let messages = messages(&loaded);
    assert_eq!(messages.len(), 1);
    assert!(
        messages[0].ends_with("[sessions] steer_worktrees takes true or false, not a string"),
        "{}",
        messages[0]
    );
    assert!(!loaded.settings.sessions.steer_worktrees);
}

#[test]
fn the_prompt_history_is_kept_unless_prompt_history_is_not_true() {
    let f = Fixture::new();
    let kept = |text: &str| {
        let loaded = f.parse(text);
        (
            !loaded.settings.sessions.no_prompt_history,
            messages(&loaded).len(),
        )
    };
    assert_eq!(kept("[sessions]\n"), (true, 0));
    assert_eq!(kept("[sessions]\nprompt_history = true\n"), (true, 0));
    assert_eq!(kept("[sessions]\nprompt_history = false\n"), (false, 0));
    assert_eq!(kept("[sessions]\nprompt_history = \"no\"\n"), (false, 1));
    assert_eq!(kept("[[sessions]]\nprompt_history = false\n"), (false, 1));
}

#[test]
fn waiting_rows_blink_until_blink_is_false() {
    let f = Fixture::new();
    assert!(!f.parse("[sessions]\n").settings.sessions.no_blink);
    let loaded = f.parse("[sessions]\nblink = false\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert!(loaded.settings.sessions.no_blink);
    let loaded = f.parse("[sessions]\nblink = 0\n");
    let messages = messages(&loaded);
    assert_eq!(messages.len(), 1);
    assert!(
        messages[0].ends_with("[sessions] blink takes true or false, not a number"),
        "{}",
        messages[0]
    );
    assert!(!loaded.settings.sessions.no_blink);
}

#[test]
fn an_archive_closes_buffers_until_archive_closes_buffers_is_false() {
    let f = Fixture::new();
    assert!(
        !f.parse("[sessions]\n")
            .settings
            .sessions
            .keep_archived_buffers
    );
    let loaded = f.parse("[sessions]\narchive_closes_buffers = false\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert!(loaded.settings.sessions.keep_archived_buffers);
    let loaded = f.parse("[sessions]\narchive_closes_buffers = \"no\"\n");
    let messages = messages(&loaded);
    assert!(
        messages[0]
            .ends_with("[sessions] archive_closes_buffers takes true or false, not a string"),
        "{}",
        messages[0]
    );
    assert!(!loaded.settings.sessions.keep_archived_buffers);
}

#[test]
fn agents_start_without_asking_and_its_limit() {
    let f = Fixture::new();
    let loaded = f.parse("[sessions]\n");
    assert!(!loaded.settings.sessions.agents_start_without_asking);
    assert_eq!(
        loaded.settings.sessions.agents_start_limit(),
        StartLimit::Most(4),
        "the default"
    );
    let loaded =
        f.parse("[sessions]\nagents_start_without_asking = true\nagents_start_limit = 8\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert!(loaded.settings.sessions.agents_start_without_asking);
    assert_eq!(
        loaded.settings.sessions.agents_start_limit(),
        StartLimit::Most(8)
    );
    // No start limit, only the session tools' rate (ADR 0144, ADR 0177, ADR 0178).
    let loaded = f.parse("[sessions]\nagents_start_limit = \"none\"\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert_eq!(
        loaded.settings.sessions.agents_start_limit(),
        StartLimit::Unlimited
    );
    for (value, said) in [
        ("0", "not 0"),
        ("9", "not 9"),
        ("-1", "not -1"),
        ("2.5", "not a number"),
        ("\"4\"", "not \"4\""),
        ("\"None\"", "not \"None\""),
        ("true", "not true or false"),
    ] {
        let loaded = f.parse(&format!("[sessions]\nagents_start_limit = {value}\n"));
        let messages = messages(&loaded);
        assert_eq!(messages.len(), 1, "{value}");
        assert!(
            messages[0].ends_with(&format!(
                "[sessions] agents_start_limit takes a number from 1 to 8, or \"none\", {said}"
            )),
            "{}",
            messages[0]
        );
        assert_eq!(
            loaded.settings.sessions.agents_start_limit(),
            StartLimit::Most(4),
            "{value}"
        );
    }
    let loaded = f.parse("[sessions]\nagents_start_without_asking = 1\n");
    assert_eq!(messages(&loaded).len(), 1);
    assert!(!loaded.settings.sessions.agents_start_without_asking);
}

#[test]
fn agents_restart_without_asking_is_off_unless_set_true() {
    let f = Fixture::new();
    let loaded = f.parse("[sessions]\n");
    assert!(!loaded.settings.sessions.agents_restart_without_asking);
    let loaded = f.parse("[sessions]\nagents_restart_without_asking = true\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert!(loaded.settings.sessions.agents_restart_without_asking);
    let loaded = f.parse("[sessions]\nagents_restart_without_asking = \"yes\"\n");
    let messages = messages(&loaded);
    assert_eq!(messages.len(), 1);
    assert!(
        messages[0].contains("[sessions] agents_restart_without_asking takes true or false"),
        "{}",
        messages[0]
    );
    assert!(!loaded.settings.sessions.agents_restart_without_asking);
}

#[test]
fn pane_width_takes_24_to_80_columns_and_says_any_other() {
    let f = Fixture::new();
    assert_eq!(f.parse("[sessions]\n").settings.sessions.pane_width, None);
    for columns in [24, 44, 80] {
        let loaded = f.parse(&format!("[sessions]\npane_width = {columns}\n"));
        assert_eq!(messages(&loaded), Vec::<String>::new());
        assert_eq!(loaded.settings.sessions.pane_width, Some(columns));
    }
    for (value, said) in [
        ("23", "not 23"),
        ("81", "not 81"),
        ("-4", "not -4"),
        ("99999999999999999999", "not 9"),
        ("44.5", "not a number"),
        ("\"44\"", "not a string"),
    ] {
        let loaded = f.parse(&format!("[sessions]\npane_width = {value}\n"));
        let said_all = messages_of(&loaded);
        assert!(
            said_all
                .contains("[sessions] pane_width takes a whole number of columns from 24 to 80"),
            "{value}: {said_all}"
        );
        assert!(said_all.contains(said), "{value}: {said_all}");
        assert_eq!(loaded.settings.sessions.pane_width, None, "{value}");
    }
}

#[test]
fn text_width_is_120_cells_unless_set_and_0_is_no_limit() {
    let f = Fixture::new();
    let width = |text: &str| f.parse(text).settings.sessions.text_width();
    assert_eq!(width(""), Some(120));
    assert_eq!(width("[sessions]\n"), Some(120));
    for (value, cells) in [("40", Some(40)), ("400", Some(400)), ("0", None)] {
        let loaded = f.parse(&format!("[sessions]\ntext_width = {value}\n"));
        assert_eq!(messages(&loaded), Vec::<String>::new());
        assert_eq!(loaded.settings.sessions.text_width(), cells);
    }
    for (value, said) in [
        ("39", "not 39"),
        ("401", "not 401"),
        ("-1", "not -1"),
        ("\"0\"", "not a string"),
    ] {
        let loaded = f.parse(&format!("[sessions]\ntext_width = {value}\n"));
        let said_all = messages_of(&loaded);
        let takes = "[sessions] text_width takes 0 or a whole number of cells from 40 to 400";
        assert!(
            said_all.contains(takes) && said_all.contains(said),
            "{value}: {said_all}"
        );
        assert_eq!(loaded.settings.sessions.text_width(), Some(120), "{value}");
    }
}

#[test]
fn text_is_centred_unless_left_is_asked_for() {
    let f = Fixture::new();
    // Centred is the default (ADR 0327, "The text's place, as amended").
    assert!(!f.parse("").settings.sessions.text.left);
    assert!(!f.parse("[sessions]\n").settings.sessions.text.left);
    for (value, left) in [("centre", false), ("left", true)] {
        let loaded = f.parse(&format!("[sessions]\ntext_align = \"{value}\"\n"));
        assert_eq!(messages(&loaded), Vec::<String>::new());
        assert_eq!(loaded.settings.sessions.text.left, left, "{value}");
    }
    for (value, said) in [
        ("\"center\"", "not \"center\""),
        ("\"right\"", "not \"right\""),
        ("true", "not true or false"),
    ] {
        let loaded = f.parse(&format!("[sessions]\ntext_align = {value}\n"));
        let said_all = messages_of(&loaded);
        let takes = "[sessions] text_align takes \"centre\" or \"left\"";
        assert!(
            said_all.contains(takes) && said_all.contains(said),
            "{value}: {said_all}"
        );
        assert!(!loaded.settings.sessions.text.left, "{value}");
    }
}

#[test]
fn mode_is_native_unless_the_tui_is_asked_for() {
    let f = Fixture::new();
    // Native is the default (ADR 0165, part 4e).
    assert!(!f.parse("").settings.sessions.tui);
    assert!(!f.parse("[sessions]\n").settings.sessions.tui);
    let loaded = f.parse("[sessions]\nmode = \"native\"\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert!(!loaded.settings.sessions.tui);
    let loaded = f.parse("[sessions]\nmode = \"tui\"\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert!(loaded.settings.sessions.tui);
    // A wrong value is said, and the default holds.
    for value in ["\"chat\"", "\"TUI\"", "true"] {
        let loaded = f.parse(&format!("[sessions]\nmode = {value}\n"));
        assert!(!loaded.settings.sessions.tui, "{value}");
        assert!(
            messages(&loaded)
                .iter()
                .any(|said| said.contains("mode takes \"native\" or \"tui\"")),
            "{value}"
        );
    }
}

#[test]
fn wakes_are_on_and_failure_unless_set() {
    use crate::sessions::wake::Rule;
    let f = Fixture::new();
    let loaded = f.parse("");
    assert!(!loaded.settings.sessions.no_wakes);
    assert_eq!(loaded.settings.sessions.wake_rule(), Rule::Failure);
    let loaded = f.parse("[sessions]\nwakes = false\nwake = \"end\"\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert!(loaded.settings.sessions.no_wakes);
    assert_eq!(loaded.settings.sessions.wake_rule(), Rule::End);
    for rule in Rule::EVERY {
        let loaded = f.parse(&format!("[sessions]\nwake = \"{}\"\n", rule.name()));
        assert_eq!(loaded.settings.sessions.wake_rule(), rule);
    }
    // A wrong value is said, and the default holds.
    for value in ["\"End\"", "\"always\"", "1"] {
        let loaded = f.parse(&format!("[sessions]\nwake = {value}\n"));
        assert_eq!(
            loaded.settings.sessions.wake_rule(),
            Rule::Failure,
            "{value}"
        );
        assert!(
            messages(&loaded)
                .iter()
                .any(|said| said.contains("[sessions] wake takes \"end\"")),
            "{value}"
        );
    }
    let loaded = f.parse("[sessions]\nwakes = \"no\"\n");
    assert!(!loaded.settings.sessions.no_wakes);
    assert!(
        messages(&loaded)
            .iter()
            .any(|said| said.contains("[sessions] wakes takes true or false"))
    );
}

#[test]
fn sessions_start_through_a_host_unless_host_is_false() {
    let f = Fixture::new();
    assert!(!f.parse("").settings.sessions.no_host);
    let loaded = f.parse("[sessions]\nhost = false\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert!(loaded.settings.sessions.no_host);
    let loaded = f.parse("[sessions]\nhost = true\n");
    assert!(!loaded.settings.sessions.no_host);
    let loaded = f.parse("[sessions]\nhost = \"yes\"\n");
    assert!(!loaded.settings.sessions.no_host);
    assert!(
        messages(&loaded)
            .iter()
            .any(|said| said.ends_with("[sessions] host takes true or false, not a string"))
    );
}

#[test]
fn ret_breaks_a_line_until_ret_sends_is_true() {
    let f = Fixture::new();
    assert!(!f.parse("[sessions]\n").settings.sessions.ret_sends);
    let loaded = f.parse("[sessions]\nret_sends = true\n");
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert!(loaded.settings.sessions.ret_sends);
    let loaded = f.parse("[sessions]\nret_sends = \"send\"\n");
    assert!(!loaded.settings.sessions.ret_sends);
    let said = messages_of(&loaded);
    assert!(
        said.ends_with("[sessions] ret_sends takes true or false, not a string"),
        "{said}"
    );
}

#[test]
fn orchestrators_remove_worktrees_without_asking_is_off_unless_set_true() {
    let f = Fixture::new();
    let key = "orchestrators_remove_worktrees_without_asking";
    let loaded = f.parse("[sessions]\n");
    assert!(
        !loaded
            .settings
            .sessions
            .orchestrators_remove_worktrees_without_asking
    );
    let loaded = f.parse(&format!("[sessions]\n{key} = true\n"));
    assert_eq!(messages(&loaded), Vec::<String>::new());
    assert!(
        loaded
            .settings
            .sessions
            .orchestrators_remove_worktrees_without_asking
    );
    let loaded = f.parse(&format!("[sessions]\n{key} = 1\n"));
    let messages = messages(&loaded);
    assert_eq!(messages.len(), 1);
    assert!(
        messages[0].contains(&format!("[sessions] {key} takes true or false")),
        "{}",
        messages[0]
    );
    assert!(
        !loaded
            .settings
            .sessions
            .orchestrators_remove_worktrees_without_asking
    );
}
