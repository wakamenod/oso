//! Which theme the frame is drawn in, and the pair `toggle-theme` switches between
//! (ADR 0089). The themes are the renderer's: the editor keeps their names, and the host
//! draws with the one chosen, or with the one `load-theme`'s prompt has selected while it is
//! the innermost (ADR 0291). Only drawing reads that one: the choice changes on `RET` alone,
//! so a prompt that closes any other way has nothing to put back.
//!
//! Must not depend on: `command`, `keymap` or the host's window.

use std::sync::Arc;

use super::Editor;
use crate::complete::Candidate;
use crate::minibuffer::{PromptError, PromptId};

/// The themes the host draws with, by name, and which one it draws with now.
#[derive(Debug, Default)]
pub(super) struct Themes {
    /// Each theme's name and what it is, such as `dark`, in the order the host gave them.
    names: Vec<(&'static str, &'static str)>,
    current: usize,
    /// What `toggle-theme` switches between: the first two, or the pair the host sets.
    pair: [usize; 2],
    /// The last prompt opened as `load-theme`'s; its selected theme is drawn while it is the
    /// innermost (ADR 0291).
    prompt: Option<PromptId>,
}

/// Why a theme could not be loaded.
#[derive(Debug, PartialEq, Eq)]
pub struct NoSuchTheme(pub String);

impl std::fmt::Display for NoSuchTheme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "No theme named {}", self.0)
    }
}

impl Editor {
    /// Takes the themes the host draws with, each a name and what it is, the default first,
    /// and draws with the one at `current`, or the default if there is none there.
    pub fn set_themes(&mut self, names: Vec<(&'static str, &'static str)>, current: usize) {
        let current = if current < names.len() { current } else { 0 };
        let pair = [0, usize::from(names.len() > 1)];
        self.themes = Themes {
            names,
            current,
            pair,
            prompt: self.themes.prompt,
        };
    }

    /// Makes `toggle-theme` switch between the themes at `pair`, indices in the host's list.
    /// Two that are the same, or one past the list, leave the first two (ADR 0108).
    pub fn set_theme_pair(&mut self, pair: [usize; 2]) {
        let [first, second] = pair;
        let names = self.themes.names.len();
        self.themes.pair = if first != second && first < names && second < names {
            pair
        } else {
            [0, usize::from(names > 1)]
        };
    }

    /// The index, in the host's list, of the theme to draw with.
    pub fn theme(&self) -> usize {
        self.themes.current
    }

    /// The name of the theme to draw with, if the host gave any.
    pub fn theme_name(&self) -> Option<&'static str> {
        self.themes
            .names
            .get(self.themes.current)
            .map(|&(name, _)| name)
    }

    /// Draws with the theme called `name` from the next frame on, and says so in the echo
    /// area.
    ///
    /// # Errors
    ///
    /// [`NoSuchTheme`] if the host gave no theme of that name. Nothing changes.
    pub fn load_theme(&mut self, name: &str) -> Result<(), NoSuchTheme> {
        let index = self
            .themes
            .names
            .iter()
            .position(|&(theme, _)| theme == name)
            .ok_or_else(|| NoSuchTheme(name.to_owned()))?;
        self.show_theme(index);
        Ok(())
    }

    /// Switches between the two themes of the pair. From a theme outside it, goes to the
    /// pair's first. Returns false if the host gave no theme.
    pub fn toggle_theme(&mut self) -> bool {
        if self.themes.names.is_empty() {
            return false;
        }
        let [first, second] = self.themes.pair;
        let next = if self.themes.current == first {
            second
        } else {
            first
        };
        self.show_theme(next);
        true
    }

    /// Opens `load-theme`'s prompt, which says `label`, keeps its answers in the history
    /// `history` and completes over the themes, with the current one selected. While it is the
    /// innermost, the frame is drawn in the theme it selects (ADR 0291).
    ///
    /// # Errors
    ///
    /// As [`Editor::open_completion`]. Nothing changes.
    pub fn open_theme_prompt(
        &mut self,
        label: impl Into<String>,
        history: &'static str,
    ) -> Result<PromptId, PromptError> {
        let id = self.open_completion(label, history, self.theme_candidates())?;
        let current = self.themes.current;
        let candidates = (self.prompts.last_mut()).and_then(|prompt| prompt.completion.as_mut());
        if let Some((candidates, _)) = candidates
            && let Some(place) = candidates.place_of(current)
        {
            candidates.select(place);
            self.keep_selection_in_view();
        }
        self.themes.prompt = Some(id);
        Ok(id)
    }

    /// The index, in the host's list, of the theme to draw the frame in: the one
    /// `load-theme`'s prompt selects while it is the innermost, else the current one
    /// (ADR 0291). Only drawing reads it; what is remembered is [`Editor::theme`].
    pub fn drawn_theme(&self) -> usize {
        self.previewed_theme().unwrap_or(self.themes.current)
    }

    /// The name of the theme to draw the frame in, as [`Editor::drawn_theme`] gives it.
    pub fn drawn_theme_name(&self) -> Option<&'static str> {
        self.themes
            .names
            .get(self.drawn_theme())
            .map(|&(name, _)| name)
    }

    /// The theme `load-theme`'s prompt selects, while it is the innermost and its selected
    /// row names one.
    fn previewed_theme(&self) -> Option<usize> {
        let prompt = self.prompt()?;
        if self.themes.prompt != Some(prompt.id()) {
            return None;
        }
        let selected = prompt.candidates()?.selected_candidate()?;
        self.themes
            .names
            .iter()
            .position(|&(name, _)| name == selected.text())
    }

    /// What `load-theme` completes over: every theme, with what it is, and the current one
    /// said to be so.
    fn theme_candidates(&self) -> Arc<[Candidate]> {
        self.themes
            .names
            .iter()
            .enumerate()
            .map(|(index, &(name, kind))| {
                let annotation = if index == self.themes.current {
                    format!("{kind}, current")
                } else {
                    kind.to_owned()
                };
                Candidate::new(name, "", annotation)
            })
            .collect()
    }

    fn show_theme(&mut self, index: usize) {
        self.themes.current = index;
        if let Some(name) = self.theme_name() {
            self.message(format!("Theme: {name}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> Editor {
        let mut editor = Editor::default();
        editor.set_themes(
            vec![("dark", "dark"), ("light", "light"), ("dusk", "dark")],
            0,
        );
        editor
    }

    #[test]
    fn a_theme_loads_by_its_name_and_an_unknown_one_changes_nothing() {
        let mut editor = editor();
        assert_eq!(editor.load_theme("dusk"), Ok(()));
        assert_eq!((editor.theme(), editor.theme_name()), (2, Some("dusk")));
        let error = editor.load_theme("sepia").unwrap_err();
        assert_eq!(error.to_string(), "No theme named sepia");
        assert_eq!(editor.theme(), 2);
    }

    #[test]
    fn the_toggle_switches_between_the_pair_and_comes_back_into_it() {
        let mut editor = editor();
        assert!(editor.toggle_theme());
        assert_eq!(editor.theme_name(), Some("light"));
        assert!(editor.toggle_theme());
        assert_eq!(editor.theme_name(), Some("dark"));
        editor.load_theme("dusk").unwrap();
        assert!(editor.toggle_theme());
        assert_eq!(
            editor.theme_name(),
            Some("dark"),
            "from outside the pair, its first"
        );
    }

    #[test]
    fn the_pair_can_be_set_and_a_wrong_one_gives_the_first_two() {
        let mut editor = editor();
        editor.set_theme_pair([2, 1]);
        assert!(editor.toggle_theme());
        assert_eq!(editor.theme_name(), Some("dusk"), "from outside, the first");
        assert!(editor.toggle_theme());
        assert_eq!(editor.theme_name(), Some("light"));
        for wrong in [[1, 1], [0, 3], [7, 1]] {
            editor.set_theme_pair(wrong);
            editor.load_theme("dark").unwrap();
            assert!(editor.toggle_theme());
            assert_eq!(editor.theme_name(), Some("light"), "{wrong:?}");
        }
    }

    #[test]
    fn with_no_themes_or_one_the_toggle_does_what_it_can() {
        let mut editor = Editor::default();
        assert!(!editor.toggle_theme());
        assert_eq!(editor.theme_name(), None);
        editor.set_themes(vec![("dark", "dark")], 0);
        assert!(editor.toggle_theme());
        assert_eq!(editor.theme_name(), Some("dark"));
    }

    #[test]
    fn a_remembered_theme_past_the_list_gives_the_default() {
        let mut editor = Editor::default();
        editor.set_themes(vec![("dark", "dark"), ("light", "light")], 7);
        assert_eq!(editor.theme(), 0);
    }

    /// What the frame is drawn in and what is chosen, by name.
    fn drawn_and_chosen(editor: &Editor) -> (Option<&str>, Option<&str>) {
        (editor.drawn_theme_name(), editor.theme_name())
    }

    #[test]
    fn the_prompt_opens_on_the_current_theme_and_draws_the_one_selected() {
        let mut editor = editor();
        editor.load_theme("light").unwrap();
        editor.open_theme_prompt("Load theme: ", "theme").unwrap();
        assert_eq!(
            drawn_and_chosen(&editor),
            (Some("light"), Some("light")),
            "opening changes nothing drawn"
        );
        // The list is in ADR 0076's order: dark, dusk, light.
        editor.move_completion(-1).unwrap();
        assert_eq!(drawn_and_chosen(&editor), (Some("dusk"), Some("light")));
        assert_eq!(editor.drawn_theme(), 2);
        assert_eq!(editor.theme(), 1, "nothing is chosen before RET");
        editor.move_completion(-1).unwrap();
        assert_eq!(drawn_and_chosen(&editor), (Some("dark"), Some("light")));
    }

    #[test]
    fn closing_the_prompt_draws_the_theme_chosen_again() {
        let mut editor = editor();
        editor.open_theme_prompt("Load theme: ", "theme").unwrap();
        editor.move_completion(1).unwrap();
        assert_eq!(drawn_and_chosen(&editor), (Some("dusk"), Some("dark")));
        editor.quit();
        assert!(editor.prompt().is_none());
        assert_eq!(drawn_and_chosen(&editor), (Some("dark"), Some("dark")));
    }

    #[test]
    fn a_prompt_over_it_draws_the_theme_chosen_until_it_closes() {
        let mut editor = editor();
        editor.open_theme_prompt("Load theme: ", "theme").unwrap();
        editor.move_completion(1).unwrap();
        editor
            .open_completion(
                "Other: ",
                "other",
                Arc::from([Candidate::new("dusk", "", "")]),
            )
            .unwrap();
        assert_eq!(
            drawn_and_chosen(&editor),
            (Some("dark"), Some("dark")),
            "only load-theme's own prompt previews"
        );
        editor.quit();
        assert_eq!(drawn_and_chosen(&editor), (Some("dusk"), Some("dark")));
    }

    #[test]
    fn the_prompt_selects_the_current_theme_over_its_history() {
        let mut editor = editor();
        editor.carry_history("theme", ["dusk".to_owned()]);
        editor.open_theme_prompt("Load theme: ", "theme").unwrap();
        let first = editor
            .prompt()
            .and_then(|p| p.candidates()?.get(0))
            .unwrap();
        assert_eq!(first.text(), "dusk", "the history comes first");
        assert_eq!(drawn_and_chosen(&editor), (Some("dark"), Some("dark")));
    }

    #[test]
    fn with_no_themes_nothing_is_drawn_or_selected() {
        let mut editor = Editor::default();
        editor.open_theme_prompt("Load theme: ", "theme").unwrap();
        assert_eq!(drawn_and_chosen(&editor), (None, None));
    }

    #[test]
    fn the_candidates_say_what_each_theme_is_and_which_is_current() {
        let mut editor = editor();
        editor.load_theme("light").unwrap();
        let candidates = editor.theme_candidates();
        let rows: Vec<_> = candidates
            .iter()
            .map(|c| (c.text(), c.annotation()))
            .collect();
        assert_eq!(
            rows,
            [
                ("dark", "dark"),
                ("light", "light, current"),
                ("dusk", "dark")
            ]
        );
    }
}
