//! The settings in force: each as the file gives it, or its compiled-in value where the file
//! leaves it out or there is no file (ADR 0108, ADR 0110). A setting applies when its value
//! here changes, so a choice made at run time stands until then: [`InForce::changes`] says
//! what a look comes to, and the app only carries it out.
//!
//! Must not depend on: `app` or `dispatch`; applying a setting is the caller's.

use std::time::Duration;

use oso_core::buffer::Mode;
use oso_core::editor::{IndentOnSave, TrimOnSave, VisualAids};
use oso_core::frame::WindowLine;
use oso_core::indent;
use oso_core::jump::Keys;

use super::Settings;
use super::launch_only::{
    AgentStarts, agent_drivers, launch_switch, launch_value, orchestrators, permissions, spelled,
};
use super::session_driver::AgentDrivers;
use crate::sessions::driver::Driver;

/// How long a jump reads its string after the last key where `[jump] timeout` says nothing,
/// as avy's `avy-timeout-seconds`.
pub const JUMP_TIMEOUT: Duration = Duration::from_millis(500);

/// The jump's settings in force (ADR 0116).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpInForce {
    /// The keys labels are typed with.
    pub keys: Keys,
    /// How long a jump reads its string after the last key.
    pub timeout: Duration,
}

/// What a look's settings come to, against those in force before it.
#[derive(Debug, PartialEq, Eq)]
pub struct Changes {
    /// The visual aids' switches, if a setting of one changed.
    pub aids: Option<VisualAids>,
    /// Whether `RET` indents, if `[indent] electric` changed (ADR 0115).
    pub electric_indent: Option<bool>,
    /// Whether typed brackets and quotes go in pairs, if `[editing] auto-pair` changed (ADR
    /// 0218).
    pub electric_pair: Option<bool>,
    /// Whether a mode's indentation changed, for the buffers in it.
    pub mode_indents: bool,
    /// The theme to switch to, quietly, if the configured default changed.
    pub theme: Option<String>,
    /// Whether to start the agent channel.
    pub start_channel: bool,
    /// What to say of a change that applies only at the next start.
    pub later: Option<String>,
    /// Whether agents start sessions without asking, and how many, from the launch's look
    /// only (ADR 0135).
    pub agent_starts: Option<AgentStarts>,
    /// What to say of `[sessions] agents_start_without_asking`: not applied, or applying from
    /// the next start.
    pub agent_starts_later: Option<String>,
    /// Whether agents restart oso without asking, from the launch's look only (ADR 0230).
    pub agent_restarts: Option<bool>,
    /// What to say of `[sessions] agents_restart_without_asking`: not applied, or applying
    /// from the next start.
    pub agent_restarts_later: Option<String>,
    /// Whether a space's orchestrator removes its space's worktrees not landed without asking,
    /// from the launch's look only (ADR 0331).
    pub agent_removals: Option<bool>,
    /// What to say of `[sessions] orchestrators_remove_worktrees_without_asking`: not applied,
    /// or applying from the next start.
    pub agent_removals_later: Option<String>,
    /// Whether the person's own configuration of opencode decides what its sessions ask, from
    /// the launch's look only (ADR 0341).
    pub opencode_own: Option<bool>,
    /// What to say of `[sessions] opencode_permissions`: not applied, or applying from the next
    /// start.
    pub opencode_own_later: Option<String>,
    /// The drivers agents may start sessions on, from the launch's look only (ADR 0341).
    pub agent_drivers: Option<AgentDrivers>,
    /// What to say of `[sessions] agent_drivers`: not applied, or applying from the next start.
    pub agent_drivers_later: Option<String>,
    /// The driver new orchestrators run on, from the launch's look only (ADR 0341).
    pub orchestrators: Option<Driver>,
    /// What to say of `[spaces] orchestrator-driver`: not applied, or applying from the next start.
    pub orchestrators_later: Option<String>,
    /// Whether oso starts with spaces off, from the launch's look only (ADR 0194).
    pub spaces_off: bool,
    /// What to say of a changed `[spaces] enabled`, which applies from the next start.
    pub spaces_later: Option<String>,
    /// `[browser] agent_read_sites` as the file gives it now, on the launch's look, none from
    /// a file a group can change, or on a later one that changed it: the app applies the
    /// launch's once the person said `y`, and of a later one only what narrows it (ADR 0293).
    pub read_sites: Option<Vec<String>>,
    /// What to say of `[browser] agent_read_sites` at the launch: not applied.
    pub read_sites_refused: Option<String>,
}

/// When a look came.
#[derive(Debug, Clone, Copy, Default)]
pub struct Look {
    /// It is the launch's: the first, and no later one replaced it before it was taken.
    pub launch: bool,
    /// A dev restart's handoff set the theme and the aids before any look applied settings,
    /// so they win, and the file's become those in force without being applied (ADR 0108).
    pub handed_over: bool,
    /// Other users in a group can change the file, or the way to it: it does not start the
    /// agent channel, as they could otherwise open it at launch (ADR 0110), nor let agents
    /// start sessions without asking (ADR 0135).
    pub group_writes: bool,
}

/// Every setting, each with a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InForce {
    /// The theme to start in, and to switch to when it changes.
    pub theme: String,
    /// What `toggle-theme` switches between.
    pub pair: [String; 2],
    /// The visual aids' switches.
    pub aids: VisualAids,
    /// `[ui] marks`: whether oso's marks draw as images (ADR 0231). Read each frame, so that a
    /// change applies at once.
    pub marks_as_images: bool,
    /// `[ui] unfocused_translucency`, in hundredths: how translucent the background is while
    /// the window is unfocused, 0 for off (ADR 0257). Read at each change of focus, and at once
    /// after a look while unfocused.
    pub unfocused_translucency: u8,
    /// `[ui] inactive_dim`, in hundredths: how far a window not in use is dimmed (ADR 0298).
    pub inactive_dim: u8,
    /// `[ui] pane_cards`: each tiled window is a card with an edge (ADR 0298).
    pub pane_cards: bool,
    /// `[ui] motion`: whether floats open with a short motion (ADR 0299). Read each frame, so
    /// that a change applies at once.
    pub motion: bool,
    /// `[ui] pane_gap`, in points: the gap between cards and around them (ADR 0298).
    pub pane_gap: u8,
    /// `[ui] font`: the families the frame's text is drawn in before the default ones, or `None`
    /// for the defaults alone (ADR 0337). Read after each event, so that a change applies at
    /// once.
    pub font: crate::text::Families,
    /// `[ui] font_size`, in tenths of a point: the size of the frame's text (ADR 0324).
    pub font_size: u16,
    /// `[ui] line_height`, in hundredths: a row's height as a multiple of the text's size, or
    /// `None` for the font's own line (ADR 0324).
    pub line_height: Option<u16>,
    /// `[ui] ligatures`: whether the font joins characters by its own rules (ADR 0339).
    pub ligatures: bool,
    /// `[ui] window_line`: where each window's status row goes (ADR 0300).
    pub window_line: WindowLine,
    /// `[ui] messages = "toast"`: messages show as a toast, not on the echo row (ADR 0301).
    /// Read each frame, so that a change applies at once.
    pub toasts: bool,
    /// Whether the agent channel starts at launch.
    pub agent_channel_start: bool,
    /// What a save cleans of whitespace: nothing, the lines edited since, or the whole buffer
    /// (ADR 0113). It has no run-time switch, so the value in force is the one that applies.
    pub trim_whitespace: TrimOnSave,
    /// What a save reindents: nothing, the lines edited since, or every line (ADR 0216). It
    /// has no run-time switch either.
    pub indent_on_save: IndentOnSave,
    /// The modes whose language server formats a buffer the person saves (ADR 0343).
    pub format_on_save: Vec<Mode>,
    /// Whether isearch starts with migemo on, and jumps match by it (ADR 0116). `M-m` turns it
    /// for one search, so the value in force is the one that applies.
    pub migemo: bool,
    /// The file migemo takes words from, as written in `[search] migemo-dictionary`, if any
    /// (ADR 0116). The app reads it at the first search that would use it.
    pub migemo_dictionary: Option<String>,
    /// The jump's keys and timeout (ADR 0116). They have no run-time switch either.
    pub jump: JumpInForce,
    /// `[key-list]`: whether a prefix key's list shows, after how long, and its labels
    /// (ADR 0117, step 6).
    pub key_list: super::KeyList,
    /// Whether `RET` and typed closers indent (`electric-indent-mode`, ADR 0115).
    pub electric_indent: bool,
    /// Whether typed brackets and quotes go in pairs (`electric-pair-mode`, ADR 0218).
    pub electric_pair: bool,
    /// Whether an Org buffer opens with its lines after prefixes (`org-startup-indented`, ADR
    /// 0237). It applies to the buffers opened after it.
    pub org_startup_indented: bool,
    /// Whether an Org buffer opens with its stars and bullets as glyphs
    /// (`global-org-modern-mode`, ADR 0240). It applies to the buffers opened after it.
    pub org_modern: bool,
    /// The columns an Org src block's code is indented past the block
    /// (`org-src-content-indentation`, ADR 0242).
    pub org_src_content_indentation: usize,
    /// Whether Org buffers hide emphasis's markers (`org-hide-emphasis-markers`, ADR 0244).
    /// It applies to the buffers opened after it.
    pub org_hide_emphasis_markers: bool,
    /// Whether Org buffers show links' descriptions in their place (`org-link-descriptive`,
    /// ADR 0244). It applies to the buffers opened after it.
    pub org_link_descriptive: bool,
    /// Each mode's indentation, in the order of `config::MODES`, with where each property
    /// came from: the file or the compiled-in default.
    pub mode_indents: [(indent::Settings, indent::Origins); super::MODE_COUNT],
    /// How hosted sessions start (ADR 0121): read when one starts.
    pub sessions: super::settings::Sessions,
    /// `[dictation]`, read when a dictation starts (ADR 0175).
    pub dictation: super::Dictation,
    /// `[jejeje]`, read when `je` is looked for and when a jejeje command runs (ADR 0191).
    pub jejeje: super::Jejeje,
    /// `[flutter]`, read when a Flutter command runs (ADR 0343).
    pub flutter: super::Flutter,
    /// `[run]`, read when a run starts or is asked for (ADR 0361).
    pub run: super::RunSettings,
    /// `[sql]` (ADR 0348).
    pub sql: super::Sql,
    /// `[enghi]`, read when enghi's commands are hidden or shown and when one runs (ADR 0191).
    pub enghi: super::Enghi,
    /// `[projects]`, read when `project-switch-project` looks for projects (ADR 0197).
    pub projects: super::Projects,
    /// `[terminal]`, as the file gives it: it applies to the next terminal started (ADR 0120).
    pub terminal: super::Terminal,
    /// `[spaces]`: it applies to the next space made (ADR 0136).
    pub spaces: super::Spaces,
    /// `[lsp]` and the servers' table: it applies to the next server started (ADR 0138).
    pub lsp: super::Lsp,
    /// `[git]`: it applies to the next commit (ADR 0127, step 1b).
    pub git: super::GitSettings,
    /// `[browser] update`: whether the CEF updater looks about once a day (ADR 0206). Read at
    /// each of its wakes, so that turning it off applies from the next.
    pub browser_daily_check: bool,
    /// `[browser] hidden_pages`: how many pages shown in no window stay open (ADR 0206, B2b).
    /// Read after each event, so that a change applies at once.
    pub hidden_pages: usize,
    /// `[browser] search`: the search engine's address, with `%s` where the words go (ADR
    /// 0206, B4a). Read when an address is opened, so that a change applies at once.
    pub browser_search: String,
    /// `[browser] calendar`: the address `browser-calendar` shows (ADR 0253). Read when the
    /// calendar's page is made, so that a change applies to the next one.
    pub browser_calendar: String,
    /// `[browser] extensions`: the extensions to load (ADR 0206, B5). Read when the browser
    /// starts and at each check for updates, so that a change applies from the next.
    pub browser_extensions: Vec<String>,
    /// `[browser] brave_sites`: the hosts that open in Brave, not in oso (ADR 0206, B4f). Read
    /// after each event, so that a change applies at once.
    pub brave_sites: Vec<String>,
    /// `[browser] agent_sites`: the hosts an agent's pages may load (ADR 0206, B6a); none
    /// unless listed.
    pub agent_sites: Vec<String>,
    /// `[browser] agent_read_sites`: the sites whose pages of the person's agents may read
    /// unlent (ADR 0293); none unless listed. Applied only from oso's start, once the person
    /// said `y`; a later look only narrows what applies.
    pub agent_read_sites: Vec<String>,
    /// `[browser] start`: whether CEF starts ahead of the first page ("Starting ahead"); `None`
    /// leaves it to whether the browser was used lately. Read while oso is idle, so that a
    /// change applies at once.
    pub browser_start: Option<super::BrowserStart>,
}

/// How many pages shown in no window stay open unless `[browser] hidden_pages` says (ADR 0206).
pub const HIDDEN_PAGES: usize = 8;

/// `[ui] unfocused_translucency`'s default, in hundredths: a background alpha of 0.6 while
/// unfocused. 0.25 went unnoticed with a dark theme, 0.5 showed the desktop clearly (ADR 0257).
pub const UNFOCUSED_TRANSLUCENCY: u8 = 40;

impl InForce {
    /// The compiled-in values, for `themes`, the built-in themes' names, the default first:
    /// the default theme, the first two themes, ADR 0026's aids, no channel, no cleanup and
    /// migemo on.
    pub fn compiled(themes: &[&str]) -> Self {
        let first = themes.first().copied().unwrap_or_default();
        // With one theme, the toggle stays on it, as the editor's own pair does.
        let second = themes.get(1).copied().unwrap_or(first);
        Self {
            theme: first.to_owned(),
            pair: [first.to_owned(), second.to_owned()],
            aids: VisualAids::default(),
            marks_as_images: true,
            unfocused_translucency: UNFOCUSED_TRANSLUCENCY,
            // `[ui] inactive_dim`'s default, in hundredths (ADR 0298).
            inactive_dim: 12,
            pane_cards: true,
            // `[ui] pane_gap`'s default, in points (ADR 0298).
            pane_gap: 6,
            font: None,
            font_size: oso_core::editor::TEXT_SIZE,
            line_height: None,
            // Off: a joined form is cut at its cells' edges (ADR 0052, ADR 0339).
            ligatures: false,
            motion: true,
            // `[ui] window_line`'s default, the header (ADR 0300, PR 3); the core's own
            // default, which tests start from, stays the modeline.
            window_line: WindowLine::Header,
            toasts: false,
            agent_channel_start: false,
            trim_whitespace: TrimOnSave::Off,
            indent_on_save: IndentOnSave::Off,
            format_on_save: vec![Mode::Dart],
            migemo: true,
            migemo_dictionary: None,
            jump: JumpInForce {
                keys: Keys::default(),
                timeout: JUMP_TIMEOUT,
            },
            key_list: super::KeyList::default(),
            electric_indent: true,
            electric_pair: true,
            org_startup_indented: false,
            org_modern: false,
            org_src_content_indentation: 2,
            org_hide_emphasis_markers: false,
            org_link_descriptive: true,
            // Each mode's own default (ADR 0164): two spaces in HTML or JavaScript, a tab in Go.
            mode_indents: std::array::from_fn(|index| {
                (super::MODES[index].1.default_indent(), Default::default())
            }),
            sessions: super::settings::Sessions::default(),
            dictation: super::Dictation::default(),
            jejeje: super::Jejeje::default(),
            flutter: super::Flutter::default(),
            run: super::RunSettings::default(),
            sql: super::Sql::default(),
            enghi: super::Enghi::default(),
            projects: super::Projects::default(),
            terminal: super::Terminal::default(),
            spaces: super::Spaces::default(),
            lsp: super::Lsp::default(),
            git: super::GitSettings::default(),
            browser_daily_check: true,
            hidden_pages: HIDDEN_PAGES,
            browser_search: super::browser::SEARCH.to_owned(),
            browser_calendar: super::browser::CALENDAR.to_owned(),
            browser_extensions: (super::browser::DEFAULT_EXTENSIONS.iter())
                .map(|&name| name.to_owned())
                .collect(),
            brave_sites: Vec::new(),
            agent_sites: Vec::new(),
            agent_read_sites: Vec::new(),
            browser_start: None,
        }
    }

    /// What `settings` give, and the compiled-in values for `themes` where they give nothing.
    pub fn of(settings: &Settings, themes: &[&str]) -> Self {
        let compiled = Self::compiled(themes);
        let aids = &settings.aids;
        let or = |set: Option<bool>, compiled: bool| set.unwrap_or(compiled);
        Self {
            theme: settings.theme.default.clone().unwrap_or(compiled.theme),
            pair: settings.theme.pair.clone().unwrap_or(compiled.pair),
            aids: VisualAids {
                whitespace: or(aids.whitespace, compiled.aids.whitespace),
                current_line: or(aids.current_line, compiled.aids.current_line),
                flash: or(aids.flash, compiled.aids.flash),
                line_numbers: or(aids.line_numbers, compiled.aids.line_numbers),
            },
            marks_as_images: or(settings.ui.marks, compiled.marks_as_images),
            unfocused_translucency: (settings.ui.unfocused_translucency)
                .unwrap_or(compiled.unfocused_translucency),
            inactive_dim: settings.ui.inactive_dim.unwrap_or(compiled.inactive_dim),
            pane_cards: or(settings.ui.pane_cards, compiled.pane_cards),
            pane_gap: settings.ui.pane_gap.unwrap_or(compiled.pane_gap),
            font: settings.ui.font.as_deref().map(std::sync::Arc::from),
            font_size: settings.ui.font_size.unwrap_or(compiled.font_size),
            line_height: settings.ui.line_height.or(compiled.line_height),
            ligatures: or(settings.ui.ligatures, compiled.ligatures),
            motion: or(settings.ui.motion, compiled.motion),
            window_line: settings.ui.window_line.unwrap_or(compiled.window_line),
            toasts: or(settings.ui.toasts, compiled.toasts),
            agent_channel_start: settings
                .agent_channel_start
                .unwrap_or(compiled.agent_channel_start),
            trim_whitespace: (settings.save.trim_whitespace).unwrap_or(compiled.trim_whitespace),
            indent_on_save: settings.save.indent.unwrap_or(compiled.indent_on_save),
            format_on_save: (settings.save.format.clone()).unwrap_or(compiled.format_on_save),
            migemo: or(settings.search.migemo, compiled.migemo),
            migemo_dictionary: settings.search.migemo_dictionary.clone(),
            jump: JumpInForce {
                keys: (settings.jump.keys.clone()).unwrap_or(compiled.jump.keys),
                timeout: settings.jump.timeout.unwrap_or(compiled.jump.timeout),
            },
            key_list: settings.key_list.clone(),
            electric_indent: or(settings.indent.electric, compiled.electric_indent),
            electric_pair: or(settings.editing.auto_pair, compiled.electric_pair),
            org_startup_indented: or(settings.org.startup_indented, compiled.org_startup_indented),
            org_modern: or(settings.org.modern, compiled.org_modern),
            org_src_content_indentation: (settings.org.src_content_indentation)
                .unwrap_or(compiled.org_src_content_indentation),
            org_hide_emphasis_markers: or(
                settings.org.hide_emphasis_markers,
                compiled.org_hide_emphasis_markers,
            ),
            org_link_descriptive: or(settings.org.link_descriptive, compiled.org_link_descriptive),
            mode_indents: std::array::from_fn(|index| {
                let mode = settings.modes.0[index];
                (mode.over(compiled.mode_indents[index].0), mode.origins())
            }),
            sessions: settings.sessions.clone(),
            dictation: settings.dictation.clone(),
            jejeje: settings.jejeje.clone(),
            flutter: settings.flutter.clone(),
            run: settings.run.clone(),
            sql: settings.sql.clone(),
            enghi: settings.enghi.clone(),
            projects: settings.projects.clone(),
            terminal: settings.terminal.clone(),
            spaces: settings.spaces.clone(),
            lsp: settings.lsp.clone(),
            git: settings.git.clone(),
            browser_daily_check: (settings.browser.update).unwrap_or(compiled.browser_daily_check),
            hidden_pages: (settings.browser.hidden_pages).unwrap_or(compiled.hidden_pages),
            browser_search: (settings.browser.search.clone()).unwrap_or(compiled.browser_search),
            browser_calendar: (settings.browser.calendar.clone())
                .unwrap_or(compiled.browser_calendar),
            browser_extensions: (settings.browser.extensions.clone())
                .unwrap_or(compiled.browser_extensions),
            brave_sites: (settings.browser.brave_sites.clone()).unwrap_or(compiled.brave_sites),
            agent_sites: (settings.browser.agent_sites.clone()).unwrap_or(compiled.agent_sites),
            agent_read_sites: (settings.browser.agent_read_sites.clone())
                .unwrap_or(compiled.agent_read_sites),
            browser_start: settings.browser.start.or(compiled.browser_start),
        }
    }

    /// What these settings come to after `before`, with the aids switched as `current` says,
    /// for a `look` at the file called `name`. Only what differs applies, each aid on its own.
    /// Only the launch's look starts the channel; a later one says that a changed value
    /// applies from the next start. The toggle's pair is applied on every look, as switching
    /// the theme sets it again.
    pub fn changes(&self, before: &Self, current: VisualAids, look: Look, name: &str) -> Changes {
        let (aids, theme, electric_indent, electric_pair) = if look.handed_over {
            (None, None, None, None)
        } else {
            let aids = self.aids_over(before, current);
            (
                (aids != current).then_some(aids),
                (self.theme != before.theme).then(|| self.theme.clone()),
                (self.electric_indent != before.electric_indent).then_some(self.electric_indent),
                (self.electric_pair != before.electric_pair).then_some(self.electric_pair),
            )
        };
        let start = self.agent_channel_start;
        let start_channel = look.launch && start && !look.group_writes;
        let later = if look.launch && start && look.group_writes {
            Some(format!(
                "{name}: [agent-channel] start not applied: other users in a group can change it"
            ))
        } else {
            (!look.launch && start != before.agent_channel_start).then(|| {
                format!("{name}: [agent-channel] start = {start} applies from the next start")
            })
        };
        let (agent_starts, agent_starts_later) = self.agent_starts(before, look, name);
        let (agent_restarts, agent_restarts_later) = launch_switch(
            "[sessions] agents_restart_without_asking",
            (
                self.sessions.agents_restart_without_asking,
                before.sessions.agents_restart_without_asking,
            ),
            look,
            name,
        );
        let (agent_removals, agent_removals_later) = launch_switch(
            "[sessions] orchestrators_remove_worktrees_without_asking",
            (
                self.sessions.orchestrators_remove_worktrees_without_asking,
                before
                    .sessions
                    .orchestrators_remove_worktrees_without_asking,
            ),
            look,
            name,
        );
        let (opencode_own, opencode_own_later) = self.opencode_own(before, look, name);
        let (agent_drivers, agent_drivers_later) = agent_drivers(self, before, look, name);
        let (orchestrators, orchestrators_later) = orchestrators(self, before, look, name);
        let (read_sites, read_sites_refused) = self.read_sites(before, look, name);
        // The state at oso's start; a later change never switches the frame under the person,
        // and a restart's state carries its own (ADR 0194).
        let enabled = self.spaces.enabled();
        let spaces_off = look.launch && !look.handed_over && !enabled;
        let spaces_later = (!look.launch && enabled != before.spaces.enabled()).then(|| {
            format!(
                "{name}: [spaces] enabled = {enabled} applies from the next start; \
                 C-c t s switches spaces now"
            )
        });
        Changes {
            aids,
            electric_indent,
            electric_pair,
            mode_indents: self.mode_indents != before.mode_indents,
            theme,
            start_channel,
            later,
            agent_starts,
            agent_starts_later,
            agent_restarts,
            agent_restarts_later,
            agent_removals,
            agent_removals_later,
            opencode_own,
            opencode_own_later,
            agent_drivers,
            agent_drivers_later,
            orchestrators,
            orchestrators_later,
            spaces_off,
            spaces_later,
            read_sites,
            read_sites_refused,
        }
    }

    /// `[sessions] opencode_permissions` on this look, by [`launch_switch`]'s rules (ADR 0341).
    fn opencode_own(
        &self,
        before: &Self,
        look: Look,
        name: &str,
    ) -> (Option<bool>, Option<String>) {
        let own = |in_force: &Self| in_force.sessions.drivers.own_permissions;
        launch_value(
            "[sessions] opencode_permissions",
            (own(self), own(before)),
            permissions,
            look,
            name,
        )
    }

    /// `[browser] agent_read_sites` on this look (ADR 0293): the launch's, none from a file a
    /// group can change, which is said; a later look's only if it changed it, for the app to
    /// narrow what applies by.
    fn read_sites(
        &self,
        before: &Self,
        look: Look,
        name: &str,
    ) -> (Option<Vec<String>>, Option<String>) {
        let now = &self.agent_read_sites;
        if look.launch {
            if !now.is_empty() && look.group_writes {
                let refused = format!(
                    "{name}: [browser] agent_read_sites not applied: other users in a group can \
                     change it"
                );
                return (Some(Vec::new()), Some(refused));
            }
            return (Some(now.clone()), None);
        }
        ((*now != before.agent_read_sites).then(|| now.clone()), None)
    }

    /// Whether agents start sessions without asking, decided at the launch's look only and
    /// never from a file a group can change; a later change says it applies from the next
    /// start, so a session that writes the file gains nothing in this oso (ADR 0135).
    fn agent_starts(
        &self,
        before: &Self,
        look: Look,
        name: &str,
    ) -> (Option<AgentStarts>, Option<String>) {
        let (now, then) = (
            AgentStarts::of(&self.sessions),
            AgentStarts::of(&before.sessions),
        );
        if look.launch {
            if now.on && look.group_writes {
                let refused = format!(
                    "{name}: [sessions] agents_start_without_asking not applied: other users in \
                     a group can change it"
                );
                return (Some(AgentStarts { on: false, ..now }), Some(refused));
            }
            return (Some(now), None);
        }
        let later = if now.on != then.on {
            Some(format!(
                "{name}: [sessions] agents_start_without_asking = {} applies from the next start",
                now.on
            ))
        } else {
            (now.limit != then.limit).then(|| {
                format!(
                    "{name}: [sessions] agents_start_limit = {} applies from the next start",
                    spelled(now.limit)
                )
            })
        };
        (None, later)
    }

    /// `current`, with each aid whose setting differs here from `before` switched as it is
    /// here; an aid whose setting is the same keeps the switch made at run time.
    fn aids_over(&self, before: &Self, current: VisualAids) -> VisualAids {
        let pick = |now: bool, then: bool, current: bool| if now == then { current } else { now };
        let (now, then) = (self.aids, before.aids);
        VisualAids {
            whitespace: pick(now.whitespace, then.whitespace, current.whitespace),
            current_line: pick(now.current_line, then.current_line, current.current_line),
            flash: pick(now.flash, then.flash, current.flash),
            line_numbers: pick(now.line_numbers, then.line_numbers, current.line_numbers),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::sessions::driver::Driver;
    use oso_core::buffer::Mode;
    use oso_core::editor::{IndentOnSave, TrimOnSave, VisualAids};
    use oso_core::indent;

    use super::super::launch_only::LaunchOnly;
    use super::{AgentStarts, Changes, HIDDEN_PAGES, InForce, JUMP_TIMEOUT, JumpInForce, Look};
    use crate::config::{AgentDrivers, Settings};
    use crate::sessions::tools::StartLimit;
    use oso_core::frame::WindowLine;
    use std::time::Duration;

    use oso_core::jump::Keys;

    use crate::config::Ui;
    use crate::config::jump::Jump;
    use crate::config::save::Save;
    use crate::config::settings::{Aids, Search, ThemeSetting};

    const THEMES: &[&str] = &["dusk", "light", "dark"];

    #[test]
    fn what_the_file_leaves_out_is_compiled_in() {
        let compiled = InForce::compiled(THEMES);
        assert_eq!(
            compiled,
            InForce {
                theme: "dusk".to_owned(),
                pair: ["dusk".to_owned(), "light".to_owned()],
                aids: VisualAids::default(),
                marks_as_images: true,
                unfocused_translucency: 40,
                inactive_dim: 12,
                pane_cards: true,
                pane_gap: 6,
                font: None,
                font_size: 130,
                line_height: None,
                ligatures: false,
                motion: true,
                window_line: WindowLine::Header,
                toasts: false,
                agent_channel_start: false,
                trim_whitespace: TrimOnSave::Off,
                indent_on_save: IndentOnSave::Off,
                format_on_save: vec![Mode::Dart],
                migemo: true,
                migemo_dictionary: None,
                jump: JumpInForce {
                    keys: Keys::default(),
                    timeout: JUMP_TIMEOUT,
                },
                key_list: crate::config::KeyList::default(),
                electric_indent: true,
                electric_pair: true,
                org_startup_indented: false,
                org_modern: false,
                org_src_content_indentation: 2,
                org_hide_emphasis_markers: false,
                org_link_descriptive: true,
                // Each mode's own default: two spaces in HTML, a tab in Go (ADR 0164).
                mode_indents: crate::config::MODES
                    .map(|(_, mode)| (mode.default_indent(), indent::Origins::default())),
                sessions: crate::config::settings::Sessions::default(),
                dictation: crate::config::Dictation::default(),
                jejeje: crate::config::Jejeje::default(),
                flutter: crate::config::Flutter::default(),
                run: crate::config::RunSettings::default(),
                sql: crate::config::Sql::default(),
                enghi: crate::config::Enghi::default(),
                projects: crate::config::Projects::default(),
                terminal: crate::config::Terminal::default(),
                spaces: crate::config::Spaces::default(),
                lsp: crate::config::Lsp::default(),
                git: crate::config::GitSettings::default(),
                browser_daily_check: true,
                hidden_pages: HIDDEN_PAGES,
                browser_search: crate::config::browser::SEARCH.to_owned(),
                browser_calendar: crate::config::browser::CALENDAR.to_owned(),
                browser_extensions: vec!["ublock-origin-lite".to_owned()],
                brave_sites: Vec::new(),
                agent_sites: Vec::new(),
                agent_read_sites: Vec::new(),
                browser_start: None,
            }
        );
        assert_eq!(InForce::of(&Settings::default(), THEMES), compiled);
    }

    #[test]
    fn what_org_hides_is_in_force_as_the_file_says() {
        let settings = Settings {
            org: crate::config::org::Org {
                hide_emphasis_markers: Some(true),
                link_descriptive: Some(false),
                ..crate::config::org::Org::default()
            },
            ..Settings::default()
        };
        let in_force = InForce::of(&settings, THEMES);
        assert!(in_force.org_hide_emphasis_markers);
        assert!(!in_force.org_link_descriptive);
    }

    #[test]
    #[expect(clippy::too_many_lines, reason = "one line for each value in force")]
    fn what_the_file_gives_is_in_force() {
        let settings = Settings {
            theme: ThemeSetting {
                default: Some("dark".to_owned()),
                pair: Some(["dark".to_owned(), "light".to_owned()]),
            },
            aids: Aids {
                whitespace: Some(false),
                line_numbers: Some(true),
                ..Aids::default()
            },
            ui: Ui {
                marks: Some(false),
                unfocused_translucency: Some(25),
                inactive_dim: Some(20),
                pane_cards: Some(false),
                pane_gap: Some(10),
                font: Some(vec!["Monaco".to_owned()]),
                font_size: Some(150),
                line_height: Some(130),
                ligatures: Some(true),
                motion: Some(false),
                window_line: Some(WindowLine::Modeline),
                toasts: Some(true),
            },
            agent_channel_start: Some(true),
            save: Save {
                trim_whitespace: Some(TrimOnSave::All),
                indent: Some(IndentOnSave::Edited),
                format: Some(vec![Mode::Go]),
            },
            search: Search {
                migemo: Some(false),
                migemo_dictionary: Some("~/dict/migemo-dict".to_owned()),
            },
            jump: Jump {
                keys: Some(Keys::new("hjlm").unwrap()),
                timeout: Some(Duration::from_secs(1)),
            },
            org: crate::config::org::Org {
                startup_indented: Some(true),
                modern: Some(true),
                src_content_indentation: Some(0),
                ..crate::config::org::Org::default()
            },
            ..Settings::default()
        };
        assert_eq!(
            InForce::of(&settings, THEMES),
            InForce {
                theme: "dark".to_owned(),
                pair: ["dark".to_owned(), "light".to_owned()],
                aids: VisualAids {
                    whitespace: false,
                    current_line: true,
                    flash: true,
                    line_numbers: true,
                },
                marks_as_images: false,
                unfocused_translucency: 25,
                inactive_dim: 20,
                pane_cards: false,
                pane_gap: 10,
                font: Some(std::sync::Arc::from(["Monaco".to_owned()])),
                font_size: 150,
                line_height: Some(130),
                ligatures: true,
                motion: false,
                window_line: WindowLine::Modeline,
                toasts: true,
                agent_channel_start: true,
                trim_whitespace: TrimOnSave::All,
                indent_on_save: IndentOnSave::Edited,
                format_on_save: vec![Mode::Go],
                migemo: false,
                migemo_dictionary: Some("~/dict/migemo-dict".to_owned()),
                jump: JumpInForce {
                    keys: Keys::new("hjlm").unwrap(),
                    timeout: Duration::from_secs(1),
                },
                key_list: crate::config::KeyList::default(),
                electric_indent: true,
                electric_pair: true,
                org_startup_indented: true,
                org_modern: true,
                org_src_content_indentation: 0,
                org_hide_emphasis_markers: false,
                org_link_descriptive: true,
                // Each mode's own default: two spaces in HTML, a tab in Go (ADR 0164).
                mode_indents: crate::config::MODES
                    .map(|(_, mode)| (mode.default_indent(), indent::Origins::default())),
                sessions: crate::config::settings::Sessions::default(),
                dictation: crate::config::Dictation::default(),
                jejeje: crate::config::Jejeje::default(),
                flutter: crate::config::Flutter::default(),
                run: crate::config::RunSettings::default(),
                sql: crate::config::Sql::default(),
                enghi: crate::config::Enghi::default(),
                projects: crate::config::Projects::default(),
                terminal: crate::config::Terminal::default(),
                spaces: crate::config::Spaces::default(),
                lsp: crate::config::Lsp::default(),
                git: crate::config::GitSettings::default(),
                browser_daily_check: true,
                hidden_pages: HIDDEN_PAGES,
                browser_search: crate::config::browser::SEARCH.to_owned(),
                browser_calendar: crate::config::browser::CALENDAR.to_owned(),
                browser_extensions: vec!["ublock-origin-lite".to_owned()],
                brave_sites: Vec::new(),
                agent_sites: Vec::new(),
                agent_read_sites: Vec::new(),
                browser_start: None,
            }
        );
    }

    const LATER: Look = Look {
        launch: false,
        handed_over: false,
        group_writes: false,
    };
    const LAUNCH: Look = Look {
        launch: true,
        handed_over: false,
        group_writes: false,
    };

    fn changes(now: &InForce, before: &InForce, look: Look) -> Changes {
        now.changes(before, VisualAids::default(), look, "config.toml")
    }

    #[test]
    fn nothing_changed_changes_nothing() {
        let compiled = InForce::compiled(THEMES);
        let none = Changes {
            aids: None,
            electric_indent: None,
            electric_pair: None,
            mode_indents: false,
            theme: None,
            start_channel: false,
            later: None,
            agent_starts: None,
            agent_starts_later: None,
            agent_restarts: None,
            agent_restarts_later: None,
            agent_removals: None,
            agent_removals_later: None,
            opencode_own: None,
            opencode_own_later: None,
            agent_drivers: None,
            agent_drivers_later: None,
            orchestrators: None,
            orchestrators_later: None,
            spaces_off: false,
            spaces_later: None,
            read_sites: None,
            read_sites_refused: None,
        };
        assert_eq!(changes(&compiled, &compiled, LATER), none);
        let off = Some(AgentStarts {
            on: false,
            limit: StartLimit::Most(4),
        });
        assert_eq!(
            changes(&compiled, &compiled, LAUNCH),
            Changes {
                agent_starts: off,
                agent_restarts: Some(false),
                agent_removals: Some(false),
                opencode_own: Some(false),
                agent_drivers: Some(AgentDrivers::Own),
                orchestrators: Some(Driver::Claude),
                read_sites: Some(Vec::new()),
                ..none
            }
        );
    }

    #[test]
    fn read_sites_come_at_the_launch_never_from_a_group_s_file_and_later_only_when_changed() {
        let before = InForce::compiled(THEMES);
        let mut now = before.clone();
        now.agent_read_sites = vec!["docs.rs".to_owned()];
        let launch = changes(&now, &before, LAUNCH);
        assert_eq!(launch.read_sites, Some(vec!["docs.rs".to_owned()]));
        assert_eq!(launch.read_sites_refused, None);
        let group = Look {
            group_writes: true,
            ..LAUNCH
        };
        let refused = changes(&now, &before, group);
        assert_eq!(refused.read_sites, Some(Vec::new()));
        assert!(
            (refused.read_sites_refused.as_deref())
                .is_some_and(|said| said.contains("agent_read_sites not applied")),
            "{refused:?}"
        );
        assert_eq!(
            changes(&now, &before, LATER).read_sites,
            Some(vec!["docs.rs".to_owned()])
        );
        assert_eq!(changes(&now, &now, LATER).read_sites, None);
        // What a restart would apply names it.
        let launched = LaunchOnly::of(&before, false);
        let next = LaunchOnly::of(&now, false);
        assert_eq!(
            launched.changed(&next),
            ["[browser] agent_read_sites = [\"docs.rs\"]"]
        );
        assert_eq!(LaunchOnly::of(&now, true).read_sites, Vec::<String>::new());
    }

    #[test]
    fn a_changed_default_switches_the_theme_and_an_unchanged_one_keeps_the_choice() {
        let before = InForce::compiled(THEMES);
        let mut now = before.clone();
        now.theme = "light".to_owned();
        assert_eq!(
            changes(&now, &before, LAUNCH).theme.as_deref(),
            Some("light")
        );
        assert_eq!(changes(&now, &now, LATER).theme, None);
    }

    #[test]
    fn only_the_launchs_look_starts_the_channel_and_a_later_change_waits_for_a_start() {
        let off = InForce::compiled(THEMES);
        let mut on = off.clone();
        on.agent_channel_start = true;
        let launch = changes(&on, &off, LAUNCH);
        assert!(launch.start_channel);
        assert_eq!(launch.later, None);
        let later = changes(&on, &off, LATER);
        assert!(!later.start_channel);
        assert_eq!(
            later.later.as_deref(),
            Some("config.toml: [agent-channel] start = true applies from the next start")
        );
        let stop = changes(&off, &on, LATER);
        assert!(!stop.start_channel);
        assert_eq!(
            stop.later.as_deref(),
            Some("config.toml: [agent-channel] start = false applies from the next start")
        );
        assert_eq!(changes(&on, &on, LATER).later, None, "unchanged");
        assert!(!changes(&off, &off, LAUNCH).start_channel);
    }

    #[test]
    fn after_a_handoff_the_theme_and_aids_are_taken_as_they_are_and_the_channel_applies() {
        let before = InForce::compiled(THEMES);
        let mut now = before.clone();
        now.theme = "dark".to_owned();
        now.aids.line_numbers = true;
        now.agent_channel_start = true;
        let look = Look {
            handed_over: true,
            ..LAUNCH
        };
        let handed = changes(&now, &before, look);
        assert_eq!((handed.aids, handed.theme), (None, None));
        assert!(handed.start_channel, "as at a launch");
        let unhanded = changes(&now, &before, LAUNCH);
        assert_eq!(unhanded.theme.as_deref(), Some("dark"));
        assert_eq!(unhanded.aids.map(|aids| aids.line_numbers), Some(true));
    }

    #[test]
    fn a_file_a_group_can_change_does_not_start_the_channel_and_says_why() {
        let off = InForce::compiled(THEMES);
        let mut on = off.clone();
        on.agent_channel_start = true;
        on.aids.line_numbers = true;
        let look = Look {
            group_writes: true,
            ..LAUNCH
        };
        let changes = changes(&on, &off, look);
        assert!(!changes.start_channel);
        assert_eq!(
            changes.later.as_deref(),
            Some(
                "config.toml: [agent-channel] start not applied: other users in a group can \
                 change it"
            )
        );
        assert!(changes.aids.is_some(), "the other settings apply");
    }

    #[test]
    fn agents_restart_without_asking_only_from_the_launch_and_never_from_a_group_s_file() {
        let off = InForce::compiled(THEMES);
        let mut on = off.clone();
        on.sessions.agents_restart_without_asking = true;
        let launch = changes(&on, &off, LAUNCH);
        assert_eq!(
            (launch.agent_restarts, launch.agent_restarts_later),
            (Some(true), None)
        );
        let later = changes(&on, &off, LATER);
        assert_eq!(later.agent_restarts, None);
        assert_eq!(
            later.agent_restarts_later.as_deref(),
            Some(
                "config.toml: [sessions] agents_restart_without_asking = true applies from the \
                 next start"
            )
        );
        assert_eq!(changes(&on, &on, LATER).agent_restarts_later, None);
        let look = Look {
            group_writes: true,
            ..LAUNCH
        };
        let group = changes(&on, &off, look);
        assert_eq!(group.agent_restarts, Some(false));
        assert_eq!(
            group.agent_restarts_later.as_deref(),
            Some(
                "config.toml: [sessions] agents_restart_without_asking not applied: other \
                 users in a group can change it"
            )
        );
    }

    #[test]
    fn orchestrator_removals_only_from_the_launch_and_never_from_a_group_s_file() {
        let off = InForce::compiled(THEMES);
        let mut on = off.clone();
        on.sessions.orchestrators_remove_worktrees_without_asking = true;
        let launch = changes(&on, &off, LAUNCH);
        assert_eq!(
            (launch.agent_removals, launch.agent_removals_later),
            (Some(true), None)
        );
        // A later look changes nothing in this oso, and says when it will.
        let later = changes(&on, &off, LATER);
        assert_eq!(later.agent_removals, None);
        assert_eq!(
            later.agent_removals_later.as_deref(),
            Some(
                "config.toml: [sessions] orchestrators_remove_worktrees_without_asking = true \
                 applies from the next start"
            )
        );
        assert_eq!(changes(&on, &on, LATER).agent_removals_later, None);
        let group = Look {
            group_writes: true,
            ..LAUNCH
        };
        let group = changes(&on, &off, group);
        assert_eq!(group.agent_removals, Some(false), "a group's file");
        assert_eq!(
            group.agent_removals_later.as_deref(),
            Some(
                "config.toml: [sessions] orchestrators_remove_worktrees_without_asking not \
                 applied: other users in a group can change it"
            )
        );
    }

    #[test]
    fn opencode_s_own_permissions_apply_only_from_the_launch_and_never_from_a_group_s_file() {
        let ask = InForce::compiled(THEMES);
        let mut own = ask.clone();
        own.sessions.drivers.own_permissions = true;
        let of = |now: &InForce, before: &InForce, look| {
            let changes = changes(now, before, look);
            (changes.opencode_own, changes.opencode_own_later)
        };
        assert_eq!(of(&own, &ask, LAUNCH), (Some(true), None));
        assert_eq!(of(&ask, &ask, LAUNCH), (Some(false), None));
        let later = |to: &str| {
            let key = "config.toml: [sessions] opencode_permissions";
            (
                None,
                Some(format!("{key} = \"{to}\" applies from the next start")),
            )
        };
        assert_eq!(of(&own, &ask, LATER), later("own"));
        assert_eq!(of(&ask, &own, LATER), later("ask"));
        assert_eq!(of(&own, &own, LATER), (None, None));
        let group = Look {
            group_writes: true,
            ..LAUNCH
        };
        let refused = "config.toml: [sessions] opencode_permissions not applied: other users in \
                       a group can change it";
        assert_eq!(
            of(&own, &ask, group),
            (Some(false), Some(refused.to_owned()))
        );
    }

    #[test]
    fn the_drivers_for_agents_apply_only_from_the_launch_and_never_from_a_group_s_file() {
        let listed = AgentDrivers::Listed {
            claude: true,
            opencode: true,
        };
        let own = InForce::compiled(THEMES);
        let mut both = own.clone();
        both.sessions.drivers.for_agents = listed;
        let of = |now: &InForce, before: &InForce, look| {
            let changes = changes(now, before, look);
            (changes.agent_drivers, changes.agent_drivers_later)
        };
        let key = "config.toml: [sessions] agent_drivers";
        assert_eq!(of(&both, &own, LAUNCH), (Some(listed), None));
        let later = format!("{key} = [\"claude\", \"opencode\"] applies from the next start");
        assert_eq!(of(&both, &own, LATER), (None, Some(later)));
        let later = format!("{key} = (no list) applies from the next start");
        assert_eq!(of(&own, &both, LATER), (None, Some(later)));
        let group = Look {
            group_writes: true,
            ..LAUNCH
        };
        let refused = format!("{key} not applied: other users in a group can change it");
        assert_eq!(
            of(&both, &own, group),
            (Some(AgentDrivers::Own), Some(refused))
        );
        let (none, all) = (LaunchOnly::of(&own, false), LaunchOnly::of(&both, false));
        assert_eq!(LaunchOnly::of(&both, true), none);
        assert_eq!(
            none.changed(&all),
            ["[sessions] agent_drivers = [\"claude\", \"opencode\"]"]
        );
    }

    #[test]
    fn the_orchestrators_driver_applies_only_from_the_launch_and_never_from_a_group_s_file() {
        let claude = InForce::compiled(THEMES);
        let mut opencode = claude.clone();
        opencode.spaces.orchestrators = Driver::Opencode;
        let of = |now: &InForce, before: &InForce, look| {
            let changes = changes(now, before, look);
            (changes.orchestrators, changes.orchestrators_later)
        };
        let key = "config.toml: [spaces] orchestrator-driver";
        assert_eq!(
            of(&opencode, &claude, LAUNCH),
            (Some(Driver::Opencode), None)
        );
        let later = |to: &str| Some(format!("{key} = \"{to}\" applies from the next start"));
        assert_eq!(of(&opencode, &claude, LATER), (None, later("opencode")));
        assert_eq!(of(&claude, &opencode, LATER), (None, later("claude")));
        let group = Look {
            group_writes: true,
            ..LAUNCH
        };
        let refused = format!("{key} not applied: other users in a group can change it");
        assert_eq!(
            of(&opencode, &claude, group),
            (Some(Driver::Claude), Some(refused))
        );
    }

    #[test]
    fn what_a_restart_would_apply_names_each_launch_only_setting_it_changes() {
        let off = InForce::compiled(THEMES);
        let launched = LaunchOnly::of(&off, false);
        assert_eq!(launched, LaunchOnly::default());
        assert_eq!(launched.changed(&launched), Vec::<String>::new());
        let mut on = off.clone();
        on.agent_channel_start = true;
        on.sessions.agents_start_without_asking = true;
        on.sessions.agents_start_limit = Some(StartLimit::Unlimited);
        on.sessions.agents_restart_without_asking = true;
        assert_eq!(
            launched.changed(&LaunchOnly::of(&on, false)),
            [
                "[agent-channel] start = true",
                "[sessions] agents_start_without_asking = true",
                "[sessions] agents_start_limit = \"none\"",
                "[sessions] agents_restart_without_asking = true",
            ]
        );
        // From a file a group can change, only the limit would apply.
        assert_eq!(
            launched.changed(&LaunchOnly::of(&on, true)),
            ["[sessions] agents_start_limit = \"none\""]
        );
        // A setting taken away counts too.
        assert_eq!(
            LaunchOnly::of(&on, false).changed(&launched).len(),
            4,
            "each one turned off"
        );
    }

    #[test]
    fn agents_start_without_asking_only_from_the_launch_and_never_from_a_group_s_file() {
        let off = InForce::compiled(THEMES);
        let mut on = off.clone();
        on.sessions.agents_start_without_asking = true;
        on.sessions.agents_start_limit = Some(StartLimit::Most(2));
        let launch = changes(&on, &off, LAUNCH);
        assert_eq!(
            launch.agent_starts,
            Some(AgentStarts {
                on: true,
                limit: StartLimit::Most(2)
            })
        );
        assert_eq!(launch.agent_starts_later, None);
        // A later look changes nothing in this oso, and says when it will.
        let later = changes(&on, &off, LATER);
        assert_eq!(later.agent_starts, None);
        assert_eq!(
            later.agent_starts_later.as_deref(),
            Some(
                "config.toml: [sessions] agents_start_without_asking = true applies from the \
                 next start"
            )
        );
        let mut fewer = on.clone();
        fewer.sessions.agents_start_limit = Some(StartLimit::Most(1));
        assert_eq!(
            changes(&fewer, &on, LATER).agent_starts_later.as_deref(),
            Some("config.toml: [sessions] agents_start_limit = 1 applies from the next start")
        );
        let mut unlimited = on.clone();
        unlimited.sessions.agents_start_limit = Some(StartLimit::Unlimited);
        assert_eq!(
            changes(&unlimited, &on, LATER)
                .agent_starts_later
                .as_deref(),
            Some(
                "config.toml: [sessions] agents_start_limit = \"none\" applies from the next \
                 start"
            )
        );
        assert_eq!(
            changes(&on, &on, LATER).agent_starts_later,
            None,
            "unchanged"
        );
        // A file a group can change does not apply it.
        let look = Look {
            group_writes: true,
            ..LAUNCH
        };
        let group = changes(&on, &off, look);
        assert_eq!(
            group.agent_starts,
            Some(AgentStarts {
                on: false,
                limit: StartLimit::Most(2)
            })
        );
        assert_eq!(
            group.agent_starts_later.as_deref(),
            Some(
                "config.toml: [sessions] agents_start_without_asking not applied: other users \
                 in a group can change it"
            )
        );
    }

    #[test]
    fn electric_pair_applies_when_it_changes_and_the_handoffs_wins() {
        let before = InForce::compiled(THEMES);
        assert!(before.electric_pair, "on unless the file says");
        let mut now = before.clone();
        now.electric_pair = false;
        assert_eq!(changes(&now, &before, LATER).electric_pair, Some(false));
        assert_eq!(changes(&now, &now, LATER).electric_pair, None);
        let look = Look {
            handed_over: true,
            ..LAUNCH
        };
        assert_eq!(changes(&now, &before, look).electric_pair, None);
    }

    #[test]
    fn electric_indent_and_the_modes_indentation_apply_when_they_change() {
        let before = InForce::compiled(THEMES);
        let mut now = before.clone();
        now.electric_indent = false;
        now.mode_indents[0].0 = indent::Settings::new(2, indent::Style::Tabs, 4).unwrap();
        let changed = changes(&now, &before, LATER);
        assert_eq!(
            (changed.electric_indent, changed.mode_indents),
            (Some(false), true)
        );
        let same = changes(&now, &now, LATER);
        assert_eq!((same.electric_indent, same.mode_indents), (None, false));
        let look = Look {
            handed_over: true,
            ..LAUNCH
        };
        assert_eq!(
            changes(&now, &before, look).electric_indent,
            None,
            "the handoff's wins"
        );
    }

    #[test]
    fn spaces_start_off_only_from_the_launch_and_a_later_change_waits_for_the_next_start() {
        let on = InForce::compiled(THEMES);
        let mut off = on.clone();
        off.spaces.enabled = Some(false);
        let launch = changes(&off, &on, LAUNCH);
        assert!(launch.spaces_off);
        assert_eq!(launch.spaces_later, None);
        assert!(!changes(&on, &on, LAUNCH).spaces_off, "on by default");
        let later = changes(&off, &on, LATER);
        assert!(!later.spaces_off, "never switched by a reload");
        assert_eq!(
            later.spaces_later.as_deref(),
            Some(
                "config.toml: [spaces] enabled = false applies from the next start; C-c t s \
                 switches spaces now"
            )
        );
        assert_eq!(changes(&off, &off, LATER).spaces_later, None);
    }

    #[test]
    fn a_restarts_handoff_before_the_launchs_look_keeps_the_spaces_it_carried() {
        let on = InForce::compiled(THEMES);
        let mut off = on.clone();
        off.spaces.enabled = Some(false);
        let handed = Look {
            handed_over: true,
            ..LAUNCH
        };
        let look = changes(&off, &on, handed);
        assert!(!look.spaces_off, "the state's spaces stand");
        assert_eq!(look.spaces_later, None);
    }

    #[test]
    fn with_one_theme_the_pair_is_it_twice() {
        let one = InForce::compiled(&["dusk"]);
        assert_eq!(one.pair, ["dusk".to_owned(), "dusk".to_owned()]);
    }

    #[test]
    fn only_an_aid_whose_setting_changed_overrides_its_switch() {
        let before = InForce::compiled(THEMES);
        let mut now = before.clone();
        now.aids.line_numbers = true;
        // Whitespace was switched off at run time, and its setting did not change.
        let current = VisualAids {
            whitespace: false,
            ..VisualAids::default()
        };
        assert_eq!(
            now.aids_over(&before, current),
            VisualAids {
                whitespace: false,
                line_numbers: true,
                ..VisualAids::default()
            }
        );
        assert_eq!(before.aids_over(&before, current), current, "no change");
        assert_eq!(
            before.aids_over(&now, current),
            current,
            "line numbers back off, as they already are"
        );
    }
}
