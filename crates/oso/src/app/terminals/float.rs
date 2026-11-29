//! The floating terminal (ADR 0202), as the author's popterm: one terminal, `*float-terminal*`,
//! in the buffer float (ADR 0193), which `` C-` `` shows and hides and `C-M-p` moves. Hidden, its
//! program keeps running; once it ends, its buffer goes and the echo area says how it ended.
//! Where it shows is kept here for the instance, carried over a restart and never written.
//!
//! Must not depend on: how a frame is drawn, beyond the size of a cell.

use oso_core::buffer::BufferId;
use oso_core::editor::FloatAsk;
use oso_core::frame::{Bound, FloatPlace, Percent};
use oso_core::window::WindowId;
use oso_platform::process::pty::Size;

use crate::app::App;
use crate::terminal::hosted::Request;

/// The floating terminal's buffer's name.
pub(crate) const NAME: &str = "*float-terminal*";

/// Its share of the tiled area's columns and rows, as the author's popterm takes (ADR 0202).
const SHARE: Percent = Percent::new(62);

/// The fewest columns it takes, room allowing, as popterm's `popterm-posframe-min-width`.
const LEAST_COLUMNS: usize = 100;

/// Where the floating terminal shows (ADR 0202).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FloatAt {
    Top,
    #[default]
    Centre,
    Bottom,
}

impl FloatAt {
    /// Where `C-M-p` moves it from here: top, then the center, then the bottom, then the top.
    pub(crate) fn next(self) -> FloatAt {
        match self {
            FloatAt::Top => FloatAt::Centre,
            FloatAt::Centre => FloatAt::Bottom,
            FloatAt::Bottom => FloatAt::Top,
        }
    }

    /// Its name, in the carried state, the dev state and the echo area.
    pub(crate) fn name(self) -> &'static str {
        match self {
            FloatAt::Top => "top",
            FloatAt::Centre => "center",
            FloatAt::Bottom => "bottom",
        }
    }

    /// The place [`FloatAt::name`] names.
    pub(crate) fn from_name(name: &str) -> Option<FloatAt> {
        [FloatAt::Top, FloatAt::Centre, FloatAt::Bottom]
            .into_iter()
            .find(|at| at.name() == name)
    }

    /// Its place as the buffer float takes it: 62% of the tiled area's columns, at least 100,
    /// and 62% of its rows.
    pub(crate) fn place(self) -> FloatPlace {
        let columns = Bound {
            max: usize::MAX,
            share: SHARE,
            least: LEAST_COLUMNS,
        };
        let rows = Bound {
            max: usize::MAX,
            share: SHARE,
            least: 0,
        };
        match self {
            FloatAt::Top => FloatPlace::Top { columns, rows },
            FloatAt::Centre => FloatPlace::Centred { columns, rows },
            FloatAt::Bottom => FloatPlace::Bottom { columns, rows },
        }
    }
}

impl App {
    /// What a command asked of the floating terminal.
    pub(super) fn float_asked(&mut self, ask: FloatAsk) {
        match ask {
            FloatAsk::Toggle => self.float_toggle(),
            FloatAsk::CyclePosition => self.float_cycle_position(),
        }
        self.request_redraw();
    }

    /// The floating terminal's buffer while the buffer float shows it, and its window.
    pub(in crate::app) fn float_shown(&self) -> Option<(WindowId, BufferId)> {
        let float = self.terminals.map.float()?;
        if self.editor.buffer_float() != Some(float) || self.editor.buffer_float_layout().is_none()
        {
            return None;
        }
        let window = self.editor.current().0;
        (window.buffer() == float).then(|| (window.id(), float))
    }

    /// `` C-` ``: hides the floating terminal if the float holds it, or shows it, starting its
    /// shell the first time.
    fn float_toggle(&mut self) {
        let float = self.terminals.map.float();
        if float.is_some() && self.editor.buffer_float() == float {
            self.editor.close_buffer_float();
            return;
        }
        // One whose shell could not start is let go, and another starts.
        let live = float.filter(|id| {
            self.editor.buffer(*id).is_some()
                && (self.terminals.map.get(*id)).is_some_and(|hosted| hosted.ended.is_none())
        });
        match (live, float) {
            (Some(id), _) => self.show_float(id),
            (None, gone) => {
                if let Some(gone) = gone {
                    self.let_float_go(gone);
                }
                self.start_float();
            }
        }
    }

    /// Takes away the floating terminal `id`'s buffer, and its terminal at once, so that a
    /// new one is the only floating terminal from now on.
    fn let_float_go(&mut self, id: BufferId) {
        if self.editor.buffer_float() == Some(id) {
            self.editor.close_buffer_float();
        }
        self.editor.kill_buffer(id);
        // Dropping it hangs it up; its thread finishes on its own.
        drop(self.terminals.map.retain(|kept| kept != id));
    }

    /// `C-M-p`: the next place, where the float moves at once if it holds the floating
    /// terminal. The PTY keeps its size, as each place's is the same.
    fn float_cycle_position(&mut self) {
        let at = self.terminals.float_at.next();
        self.terminals.float_at = at;
        match self.terminals.map.float() {
            Some(id) if self.editor.buffer_float() == Some(id) => self.show_float(id),
            _ => self.editor.message(format!(
                "The floating terminal will show at the {}",
                at.name()
            )),
        }
    }

    /// Shows the floating terminal `id` in the float, where it shows now, and gives its PTY the
    /// float's size.
    fn show_float(&mut self, id: BufferId) {
        if let Err(refused) = self
            .editor
            .open_terminal_float(id, self.terminals.float_at.place())
        {
            self.editor.message(refused.to_string());
            return;
        }
        if let Some((window, _)) = self.float_shown() {
            self.terminals.map.selected(id, window);
        }
    }

    /// Starts the floating terminal's shell, as `terminal` starts one, in its float.
    fn start_float(&mut self) {
        // Where `terminal` would start it, from the buffer selected before the float.
        let cwd = self.terminal_directory();
        let project = self.terminal_project();
        let id = self.editor.add_terminal_buffer(NAME);
        self.terminals.map.add_float(id);
        // It stands where it starts until its program says otherwise (ADR 0141).
        if let Some(cwd) = &cwd {
            self.editor.set_buffer_directory(id, cwd.clone());
        }
        self.show_float(id);
        // From now on, until it ends or fails: a restart or an exit started before the shell
        // is found would end the child about to start.
        self.editor.set_running(id, true);
        let size = (self.float_shown())
            .and_then(|(window, _)| self.window_size(window))
            .unwrap_or(Size {
                rows: 24,
                columns: 80,
                width: 0,
                height: 0,
            });
        if let Some(hosted) = self.terminals.map.get_mut(id) {
            hosted.sized = Some(size);
        }
        let request = Request {
            buffer: id,
            settings: self.terminal_settings(),
            cwd,
            project,
            size,
            palette: self.terminal_palette(),
        };
        self.start_shell(request);
    }

    /// Once the floating terminal `id`'s program ended: the float or a window that showed it
    /// no longer does, its buffer goes, and the echo area says how it ended (ADR 0202).
    /// Whether `id` was the floating terminal's.
    pub(super) fn float_ended(&mut self, id: BufferId, how: &str) -> bool {
        if self.terminals.map.float() != Some(id) {
            return false;
        }
        self.let_float_go(id);
        self.editor.message(format!("{NAME} {how}"));
        self.request_redraw();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::FloatAt;

    #[test]
    fn c_m_p_goes_top_center_bottom_and_round() {
        let mut at = FloatAt::default();
        assert_eq!(at, FloatAt::Centre);
        let mut seen = Vec::new();
        for _ in 0..4 {
            at = at.next();
            seen.push(at.name());
        }
        assert_eq!(seen, ["bottom", "top", "center", "bottom"]);
        for at in [FloatAt::Top, FloatAt::Centre, FloatAt::Bottom] {
            assert_eq!(FloatAt::from_name(at.name()), Some(at));
        }
        assert_eq!(FloatAt::from_name("middle"), None);
    }
}
