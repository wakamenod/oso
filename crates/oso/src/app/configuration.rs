//! The user configuration file in the app: what its thread found is carried out on the UI
//! thread, the user's keys between keys, and what is wrong is said in `*Messages*`
//! (ADR 0108, ADR 0110). `config::outcome` decides what that is. A setting applies at start,
//! and again only when its value in the file changes, so a choice made at run time stands until
//! then: the settings in force are kept, and each look compares the file's with them
//! (`config::InForce`).
//!
//! Must not depend on: winit or the GPU; this only carries out what the thread brings.

use std::path::PathBuf;

use oso_core::editor::Editor;
use oso_core::keymap::Keymap;
use oso_core::menu::Menus;

use super::{App, UserEvent};
use crate::config::{InForce, Look, MODES, Reader, Report, Settings, Source, outcome};
use crate::sessions::native::stand_in::Rules;

mod agents;
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
mod browser;
mod hidden;
mod own_extensions;
mod sessions;

/// The configuration's thread, what has been said of the file, and the settings in force.
pub(super) struct Configuration {
    reader: Option<Reader>,
    /// The file it reads, if any: an agent's restart reads it again (ADR 0230).
    pub(super) file: Option<PathBuf>,
    /// The launch-only settings as the launch's look applied them (ADR 0230).
    pub(super) launched: crate::config::LaunchOnly,
    /// The configuration directories the agent channel never saves into.
    directories: Vec<PathBuf>,
    /// What problems are said to be in: the file's name.
    name: String,
    /// Whether the last look found something wrong, so that a good one after says so.
    troubled: bool,
    /// The built-in themes' names, the default first, which settings name.
    names: Vec<&'static str>,
    /// The settings in force: the compiled-in ones until a look applies the file's, with the
    /// default theme remembered with the theme shown last.
    in_force: InForce,
    /// What a space's orchestrator may answer for its native workers, as the last look found
    /// it (ADR 0186): nothing until one, or from a file other users in a group can change.
    stand_in: Rules,
    /// Whether a look has applied settings.
    applied: bool,
    /// Whether the file was looked at once, or there is none: until then no open starts a
    /// language server, so that the built-in table never runs before the person's changes to
    /// it (ADR 0138), and no session, terminal or space starts (ADR 0173).
    looked: bool,
    /// A dev restart's handoff set the theme and the aids before any look applied settings: the
    /// next takes the file's as those in force without applying them (ADR 0108).
    handed_over: bool,
    /// The stand-ins a dev build's end-to-end flow hides (ADR 0191).
    #[cfg(feature = "dev")]
    dev_hidden: Vec<&'static str>,
}

impl Configuration {
    /// No configuration yet, with `themes`, the built-in themes, the default first.
    pub(super) fn new(themes: &[(&'static str, &'static str)]) -> Self {
        let names: Vec<&'static str> = themes.iter().map(|&(name, _)| name).collect();
        Self {
            reader: None,
            file: None,
            launched: crate::config::LaunchOnly::default(),
            directories: Vec::new(),
            name: String::new(),
            troubled: false,
            in_force: InForce::compiled(&names),
            stand_in: Rules::default(),
            names,
            applied: false,
            looked: false,
            handed_over: false,
            #[cfg(feature = "dev")]
            dev_hidden: Vec::new(),
        }
    }

    /// Whether the file was looked at once, or there is none (ADR 0138).
    pub(super) fn looked(&self) -> bool {
        self.looked
    }

    /// `[lsp]` in force, for the next server started (ADR 0138).
    pub(super) fn lsp(&self) -> &crate::config::Lsp {
        &self.in_force.lsp
    }

    /// `[terminal]` in force, for the next terminal started (ADR 0120).
    pub(super) fn terminal(&self) -> &crate::config::Terminal {
        &self.in_force.terminal
    }

    /// `[ui] marks`: whether oso's marks draw as images (ADR 0231).
    pub(super) fn marks_as_images(&self) -> bool {
        self.in_force.marks_as_images
    }

    /// `[ui] unfocused_translucency`: how translucent the background is while the window is
    /// unfocused, from 0, off, to 0.9 (ADR 0257).
    pub(super) fn unfocused_translucency(&self) -> f32 {
        f32::from(self.in_force.unfocused_translucency) / 100.0
    }

    /// `[ui] inactive_dim`: how far a window not in use is dimmed, from 0, off, to 0.3
    /// (ADR 0298).
    pub(super) fn inactive_dim(&self) -> f32 {
        f32::from(self.in_force.inactive_dim) / 100.0
    }

    /// `[ui] pane_cards`: each tiled window is a card with an edge (ADR 0298).
    pub(super) fn pane_cards(&self) -> bool {
        self.in_force.pane_cards
    }

    /// `[ui] messages = "toast"`: messages show as a toast (ADR 0301).
    pub(super) fn toasts(&self) -> bool {
        self.in_force.toasts
    }

    /// `[ui] motion`: floats open with a short motion (ADR 0299).
    pub(super) fn motion(&self) -> bool {
        self.in_force.motion
    }

    /// `[ui] pane_gap`: the gap between cards and around them, in points (ADR 0298).
    pub(super) fn pane_gap(&self) -> u8 {
        self.in_force.pane_gap
    }

    /// `[ui] font` (ADR 0337), `font_size` and `line_height` (ADR 0324) and `ligatures` (ADR 0339).
    pub(super) fn font(&self) -> (crate::text::Families, u16, Option<u16>, bool) {
        let ui = &self.in_force;
        (ui.font.clone(), ui.font_size, ui.line_height, ui.ligatures)
    }

    /// `[theme] font`: whether the font a theme names is used (ADR 0376).
    pub(super) fn theme_font(&self) -> bool {
        self.in_force.theme_font
    }

    /// `[git]` in force, for the next run of git with hooks (ADR 0127, step 1b).
    pub(super) fn git(&self) -> &crate::config::GitSettings {
        &self.in_force.git
    }

    /// The configuration's default theme in force: the one remembered with the theme shown
    /// last, until a look applies the file's.
    pub(super) fn default_theme(&self) -> &str {
        &self.in_force.theme
    }

    /// `[dictation]` in force, for the next dictation (ADR 0175).
    pub(super) fn dictation(&self) -> &crate::config::Dictation {
        &self.in_force.dictation
    }

    /// `[jejeje]` in force, for the next look for `je` and the next jejeje command (ADR 0191).
    pub(super) fn jejeje(&self) -> &crate::config::Jejeje {
        &self.in_force.jejeje
    }

    /// `[device]` in force, for the next list of devices (ADR 0380).
    #[cfg(target_os = "macos")]
    pub(super) fn device(&self) -> &crate::config::Device {
        &self.in_force.device
    }

    /// `[flutter]` in force, for the next question of Flutter's tool (ADR 0343).
    pub(super) fn flutter(&self) -> &crate::config::Flutter {
        &self.in_force.flutter
    }

    /// `[run]` in force, for the next run (ADR 0361).
    pub(super) fn run(&self) -> &crate::config::RunSettings {
        &self.in_force.run
    }

    /// `[debug]` in force, for the next start under the debugger (ADR 0371).
    pub(super) fn debug(&self) -> &crate::config::DebugSettings {
        &self.in_force.debug
    }

    /// `[enghi]` in force: whether enghi is set up, and for its next call (ADR 0191).
    pub(super) fn enghi(&self) -> &crate::config::Enghi {
        &self.in_force.enghi
    }

    /// `[sessions] mode` in force: whether a new session in a trusted project runs native
    /// (ADR 0165): unless `"tui"` opts out (part 4e).
    pub(super) fn native_sessions(&self) -> bool {
        !self.in_force.sessions.tui
    }

    /// `[sessions] prompt_history` in force: whether the prompt history is kept in its file
    /// (ADR 0165, step 2); `None` until a look applied the file, as with no configuration read
    /// at all, which may say not to.
    pub(super) fn prompt_history(&self) -> Option<bool> {
        self.applied
            .then_some(!self.in_force.sessions.no_prompt_history)
    }

    /// `[sessions] wakes` and `wake` in force (ADR 0302): the rule a worker given none wakes its
    /// space's orchestrator by, or `None` while wakes are off. Each look applies it.
    pub(super) fn wake_rule(&self) -> Option<crate::sessions::wake::Rule> {
        let sessions = &self.in_force.sessions;
        (!sessions.no_wakes).then(|| sessions.wake_rule())
    }

    /// `[sessions] wake` in force, the rule a worker given none has, whether wakes are on or
    /// off (ADR 0302).
    pub(super) fn default_wake_rule(&self) -> crate::sessions::wake::Rule {
        self.in_force.sessions.wake_rule()
    }

    /// `[sessions] archive_closes_buffers` in force (ADR 0275, Q6).
    pub(super) fn archive_closes_buffers(&self) -> bool {
        !self.in_force.sessions.keep_archived_buffers
    }

    /// `[projects]` in force (ADR 0197): where `project-switch-project` looks for projects.
    pub(super) fn projects(&self) -> &crate::config::Projects {
        &self.in_force.projects
    }

    /// `[spaces] root` in force, as written (ADR 0136): where a new space's directory goes.
    pub(super) fn spaces_root(&self) -> &str {
        self.in_force.spaces.root()
    }

    /// `[spaces] naming` in force: how a new space is named (ADR 0159).
    pub(super) fn spaces_naming(&self) -> crate::config::SpacesNaming {
        self.in_force.spaces.naming
    }

    /// `[spaces] orchestrator-answers` and `orchestrator-answers-deny` in force (ADR 0186).
    pub(super) fn stand_in(&self) -> &Rules {
        &self.stand_in
    }

    /// Takes what a space's orchestrator may answer as the settings in force say, on every look
    /// so that the next call takes a change (ADR 0186); never from a file a group can change,
    /// as ADR 0135 has it for agents' starts, which is then what to say.
    fn take_stand_in(&mut self, group_writes: bool) -> Option<String> {
        let rules = self.in_force.spaces.answer_rules();
        let refused = group_writes && !rules.is_off();
        self.stand_in = if refused { Rules::default() } else { rules };
        refused.then(|| {
            format!(
                "{}: [spaces] orchestrator-answers not applied: other users in a group can change it",
                self.name
            )
        })
    }

    /// Takes `name`, remembered with the theme shown last, as the default theme in force,
    /// for the file's to be compared with.
    pub(super) fn set_default_theme(&mut self, name: String) {
        if !self.applied {
            self.in_force.theme = name;
        }
    }

    /// A dev restart's handoff set the theme and the aids: they win over the file's.
    pub(super) fn hand_over(&mut self) {
        if !self.applied {
            self.handed_over = true;
        }
    }

    /// Whether a handoff set the theme and the aids before a look applied settings, once.
    fn take_handed_over(&mut self) -> bool {
        std::mem::take(&mut self.handed_over)
    }

    /// Where the theme called `name` is among the built-in ones.
    fn theme_index(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|&theme| theme == name)
    }
}

impl App {
    /// Logs how long an app launch's login shell took, and says in `*Messages*` why its
    /// environment was not taken, if it was not (ADR 0187).
    pub fn note_launch(&mut self, taken: Option<crate::launch::Taken>) {
        let Some(taken) = taken else { return };
        log::info!(
            "oso.app: the login shell took {} ms",
            taken.took.as_millis()
        );
        if let Some(note) = taken.note {
            self.editor.note(note);
        }
    }

    /// Takes the configuration from `source`, which `reader` reads, and has it wake the event
    /// loop when it finds something new. Called once, before the window opens.
    pub fn set_configuration(&mut self, source: &Source, reader: Option<Reader>) {
        if let Some(reader) = &reader {
            let waker = self.waker.clone();
            reader.set_wake(move || {
                let _ = waker.send(UserEvent::Configuration);
            });
        }
        let name = source
            .file()
            .and_then(|file| {
                file.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        self.configuration.looked = reader.is_none();
        // With no file to look at, `je` is looked for at once (ADR 0191).
        if reader.is_none() {
            self.look_for_je();
        }
        self.configuration.reader = reader;
        self.configuration.file = source.file();
        self.configuration.directories = source.directories();
        self.configuration.name = name;
    }

    /// The configuration directories the agent channel never saves into (ADR 0108).
    pub(super) fn configuration_directories(&self) -> Vec<PathBuf> {
        self.configuration.directories.clone()
    }

    /// Asks the configuration's thread to look at the file now, and the thread of the record of
    /// trusted projects to look at that one, beside it: oso gained the focus, or saved.
    pub(super) fn look_at_configuration_again(&self) {
        if let Some(reader) = &self.configuration.reader {
            reader.look_again();
        }
        if let Some(trust_file) = &self.trust_file {
            trust_file.look_again();
        }
    }

    /// Carries out what the configuration's thread found, if it found something new. Not
    /// before the window opens, which takes the remembered theme first, for the file's default
    /// to be compared with: what the thread found waits for it.
    pub(super) fn configuration_reported(&mut self) {
        if self.view.is_none() {
            return;
        }
        let rules = self
            .configuration
            .reader
            .as_ref()
            .and_then(Reader::take_rules);
        if let Some(rules) = rules {
            self.agent_rules_reported(rules);
        }
        let snippets = (self.configuration.reader.as_ref()).and_then(Reader::take_snippets);
        if let Some(report) = snippets {
            self.own_snippets_reported(report);
        }
        let claude = (self.configuration.reader.as_ref()).and_then(Reader::take_claude);
        if let Some(reading) = claude {
            self.remote_at_startup_read(reading);
        }
        let configuration = &self.configuration;
        let Some((report, launch)) = configuration.reader.as_ref().and_then(Reader::take) else {
            return;
        };
        let mut report = report;
        // The menus go in with the keys that name them; with no file, the built-in ones.
        let menus = match &mut report {
            Report::Read { loaded, .. } => loaded.menus.take(),
            Report::Missing | Report::Refused(_) => None,
        };
        let mut outcome = outcome(report, &configuration.name, configuration.troubled);
        if let Some(keys) = outcome.keys.take() {
            self.replace_user_keymap(keys, menus);
        }
        if let Some(session) = outcome.session.take()
            && let Some(old) = self.dispatcher.set_session_keys(session.keys, session.help)
        {
            self.freer.free(old);
        }
        if let Some(settings) = outcome.settings.take() {
            let look = Look {
                launch,
                handed_over: self.configuration.take_handed_over(),
                group_writes: outcome.group_writes,
            };
            self.apply_reload_on_save(&settings.flutter);
            for later in self.apply_settings(&settings, look) {
                outcome.say_later(later);
            }
            // A new strength applies at once while unfocused (ADR 0257).
            self.apply_translucency();
            self.fit_listings();
            (self.key_list_timer)
                .configure(&mut self.dispatcher, &self.configuration.in_force.key_list);
        }
        for note in outcome.notes {
            self.editor.note(note);
        }
        if let Some(said) = outcome.said {
            self.editor.message(said);
        }
        self.configuration.troubled = outcome.troubled;
        // `[jejeje] je` may have changed, or `je` been installed meanwhile; `[enghi] url` set
        // or taken away (ADR 0191).
        self.look_for_je();
        self.refresh_hidden();
        // The first look lets opens settle, now with the person's `[lsp]`, and what started
        // meanwhile start with the person's settings (ADR 0173).
        if !self.configuration.looked {
            self.configuration.looked = true;
            self.starting.ask();
            self.settle_opens();
            self.release_held_starts();
            #[cfg(feature = "dev")]
            self.dev_hide_commands();
        }
    }

    /// Switches `electric-indent-mode` and `electric-pair-mode` where the file changed them (ADR
    /// 0115, ADR 0218), and gives the modes their indentation again if it changed.
    fn apply_typing(&mut self, indent: Option<bool>, pair: Option<bool>, mode_indents: bool) {
        if let Some(on) = indent {
            self.editor.set_electric_indent(on);
        }
        if let Some(on) = pair {
            self.editor.set_electric_pair(on);
        }
        if mode_indents {
            let indents = self.configuration.in_force.mode_indents;
            self.editor.set_mode_indents(std::array::from_fn(|index| {
                let (settings, origins) = indents[index];
                (MODES[index].1, settings, origins)
            }));
        }
    }

    /// Carries out what `settings` come to on this `look`, against those in force
    /// (`InForce::changes`). Returns what to say of changes that apply only at the next start,
    /// and of agents' starts without asking at this one.
    fn apply_settings(&mut self, settings: &Settings, look: Look) -> Vec<String> {
        let configuration = &mut self.configuration;
        let now = InForce::of(settings, &configuration.names);
        let mut changes = now.changes(
            &configuration.in_force,
            self.editor.visual_aids(),
            look,
            &configuration.name,
        );
        configuration.in_force = now;
        configuration.applied = true;
        let stand_in_refused = configuration.take_stand_in(look.group_writes);
        plain_settings(&mut self.editor, &configuration.in_force);
        // For the Org buffers opened from now on, as `org-startup-indented` (ADR 0237).
        (self.editor).set_org_startup_indented(configuration.in_force.org_startup_indented);
        // And with their stars and bullets as glyphs, as `global-org-modern-mode` (ADR 0240).
        (self.editor).set_org_startup_modern(configuration.in_force.org_modern);
        // And how far their src code is indented past its block (ADR 0242).
        (self.editor)
            .set_org_src_content_indentation(configuration.in_force.org_src_content_indentation);
        // And what they hide of their markup, as Org's settings of the same names (ADR 0244).
        (self.editor)
            .set_org_hide_emphasis_markers(configuration.in_force.org_hide_emphasis_markers);
        (self.editor).set_org_link_descriptive(configuration.in_force.org_link_descriptive);
        // The first look's, for the Org buffers that opened before it, as the file named at
        // launch or those a restart carried (ADR 0240).
        self.editor.settle_org_startup();
        // On every look, as neither has a run-time switch (ADR 0116).
        let jump = &configuration.in_force.jump;
        self.editor.set_jump_keys(jump.keys.clone());
        self.jump_timer.set_timeout(jump.timeout);
        let sql = &configuration.in_force.sql;
        (self.editor).set_sql_dialects(sql.dialects(super::home().as_deref()));
        // Laid out again only when it changes, as on a resize (ADR 0300).
        (self.editor).set_window_line(configuration.in_force.window_line);
        self.apply_sessions();
        self.apply_typing(
            changes.electric_indent,
            changes.electric_pair,
            changes.mode_indents,
        );
        if let Some(aids) = changes.aids {
            self.editor.set_visual_aids(aids);
        }
        self.apply_indent_from_text(self.configuration.in_force.indent_from_text);
        let configuration = &self.configuration;
        // Quietly. Taking the themes again sets the pair back to the first two, and the
        // configured pair is set after it, on every look.
        if let Some(index) = changes
            .theme
            .take()
            .and_then(|name| configuration.theme_index(&name))
        {
            self.editor.set_themes(self.themes.clone(), index);
        }
        let pair = &configuration.in_force.pair;
        if let (Some(first), Some(second)) = (
            configuration.theme_index(&pair[0]),
            configuration.theme_index(&pair[1]),
        ) {
            self.editor.set_theme_pair([first, second]);
        }
        self.remember_theme();
        // A new `[sessions] pane_width` replaces what `<` and `>` left (ADR 0131).
        self.set_pane_width(self.configuration.in_force.sessions.pane_width);
        // `[ui] pane_cards` and `pane_gap` at once, laid out again if they change (ADR 0298).
        self.sync_cards();
        self.apply_text_size(look);
        let dictionary = self.configuration.in_force.migemo_dictionary.clone();
        self.set_migemo_dictionary(dictionary.as_deref());
        self.servers_follow_configuration();
        self.request_redraw();
        if changes.start_channel {
            let name = self.configuration.name.clone();
            self.start_agent_channel_as_configured(&name);
        }
        let agents = self.apply_agents_launch(&mut changes);
        let mut said: Vec<String> = changes.later.into_iter().collect();
        said.extend(stand_in_refused);
        said.extend(agents);
        // Only at oso's start: a reload never switches the frame under the person (ADR 0194).
        if changes.spaces_off {
            self.start_spaces_off();
        }
        said.extend(changes.spaces_later);
        said.extend(changes.read_sites_refused);
        said.extend(self.apply_read_sites(changes.read_sites, look));
        said.extend(self.apply_own_extensions(settings.browser.own_extensions.as_deref(), look));
        said
    }

    /// Puts in the user's keys, and drops those they replace on the freeing thread: a large
    /// keymap takes milliseconds to drop.
    fn replace_user_keymap(&mut self, keys: Keymap, menus: Option<Menus>) {
        if let Some(old) = self.dispatcher.set_menus(menus) {
            self.freer.free(old);
        }
        if let Some(old) = self.dispatcher.set_user_keymap(keys) {
            self.freer.free(old);
        }
        self.forget_named_keys();
    }

    /// Forgets the keys drawn hints name, as the user's keys or menus changed.
    fn forget_named_keys(&mut self) {
        self.forget_pane_keys();
        self.hosting.natives.forget_placeholder();
    }

    /// Drops on the freeing thread the user's keymaps that ones waiting for a prefix key replaced.
    pub(super) fn free_replaced_keymap(&mut self) {
        while let Some(old) = self.dispatcher.take_replaced_keymap() {
            self.freer.free(old);
            self.forget_named_keys();
        }
        while let Some(old) = self.dispatcher.take_replaced_menus() {
            self.freer.free(old);
        }
    }
}

/// The renderer's themes, each a name and what it is, the default first (ADR 0089).
pub(super) fn theme_names() -> Vec<(&'static str, &'static str)> {
    oso_render::theme::sources()
        .iter()
        .map(|theme| {
            let kind = match theme.kind() {
                oso_render::theme::Kind::Dark => "dark",
                oso_render::theme::Kind::Light => "light",
            };
            (theme.name(), kind)
        })
        .collect()
}

/// What `editor` takes of the settings `in_force` as they are, from the next edit, save or
/// search: whitespace trimmed, indentation and formatting on save, whether a search starts with migemo
/// (ADR 0116), and whether its line reads in the search card under `[ui] messages = "toast"`
/// (ADR 0301, B2b).
fn plain_settings(editor: &mut Editor, in_force: &InForce) {
    editor.set_trim_whitespace(in_force.trim_whitespace);
    editor.set_indent_on_save(in_force.indent_on_save);
    editor.set_format_on_save(in_force.format_on_save.clone());
    editor.set_migemo(in_force.migemo);
    editor.set_toasts(in_force.toasts);
    editor.set_hint_settings(in_force.lsp.hints.clone());
    let drivers = in_force.sessions.drivers.choices().iter();
    let drivers = drivers.map(|name| oso_core::complete::Candidate::new(*name, "", ""));
    editor.set_listed(
        crate::commands::agent_sessions::DRIVERS_LIST,
        drivers.collect(),
    );
}

#[cfg(test)]
mod tests {

    use super::{Configuration, theme_names};
    use crate::sessions::native::stand_in::Listed;

    /// A file other users in a group can change lets no orchestrator answer, whether it lists
    /// tools' names or kinds of tools (ADR 0186, ADR 0341).
    #[test]
    fn a_file_a_group_can_write_lets_no_orchestrator_answer() {
        for (answers, kinds) in [
            (vec!["Read".to_owned()], vec![]),
            (vec![], vec![Listed::Edit]),
        ] {
            let mut configuration = Configuration::new(&theme_names());
            configuration.in_force.spaces.answers = answers;
            configuration.in_force.spaces.answer_kinds = kinds;
            assert_eq!(configuration.take_stand_in(false), None);
            assert!(!configuration.stand_in().is_off());
            let said = configuration.take_stand_in(true);
            assert!(said.is_some_and(|said| said.contains("orchestrator-answers not applied")));
            assert!(configuration.stand_in().is_off());
        }
        let mut none = Configuration::new(&theme_names());
        assert_eq!(none.take_stand_in(true), None, "nothing is listed");
    }
}
