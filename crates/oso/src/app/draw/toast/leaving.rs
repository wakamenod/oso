//! A toast that goes: a picture of it, kept from the last frame that showed it, fades where it
//! was (ADR 0299, "Motion, as amended"). It is no toast of the editor's any more, so it takes no
//! click and no key.
//!
//! Must not depend on: key presses or commands. How far it has faded is the clock's to say.
//!
//! - A message's and the keys tell's each have a place and a clock of their own, so a tell may
//!   fade while the message its key gave opens.
//! - Nothing fades where its place is another's or gone: a tell the key list takes over, a
//!   window that got another size, or a selected page, which a float would freeze (ADR 0323).
//! - Over a selected page a toast is a chip, which has its picture already: only how it is drawn
//!   is kept here ([`Leaving::chips`]), for the page's dress to follow.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FrameSize};
use oso_core::window::WindowId;
use oso_render::{Lift, Pane, PaneId, Span};

use super::{ROWS, TOAST_PANES, Toast, ToastSpans, origin, over_page, push};
use crate::app::draw::on_grid;
use crate::app::motion::{Group, Motion};

/// The clock of each, a message's toast first.
const GROUPS: [Group; 2] = [Group::Toast, Group::Tell];

/// The first of the panes of each that fades, past those of a toast that shows.
const PANES: [u32; 2] = [TOAST_PANES + 32, TOAST_PANES + 48];

/// What is kept of a toast to draw it once it is gone.
#[derive(Debug)]
struct Kept {
    toast: Toast,
    text: String,
    /// What came after its text, as [`Toast::spans`] takes it.
    about: String,
    /// Where the grid it is on starts, and the frame's size.
    origin: [u32; 2],
    size: FrameSize,
}

/// A toast's chip over a page (ADR 0323): the page, the frame's size, and how it is drawn.
#[derive(Clone, Copy, Debug)]
struct Chip {
    page: (WindowId, BufferId, FrameSize),
    /// Whether it is a toast's that still shows, and does not fade.
    shows: bool,
    lift: Lift,
}

/// The last toast of each kind, while it shows or fades.
#[derive(Debug, Default)]
pub(in crate::app::draw) struct Leaving {
    kept: [Option<Kept>; 2],
    chips: [Option<Chip>; 2],
}

/// The toasts that fade in a frame, with where their grids start and how far they are.
pub(in crate::app::draw) type Fading<'a> = [Option<(ToastSpans<'a>, [u32; 2], Lift)>; 2];

impl Leaving {
    /// The frame shows `shown`, the toast of `text` and what comes after it, or none, and the key list if `listed`:
    /// keeps it, and gives those that fade in this frame.
    pub(in crate::app::draw) fn frame(
        &mut self,
        editor: &Editor,
        (shown, (text, about), listed): (Option<&ToastSpans<'_>>, (&str, &str), bool),
        motion: &mut Motion,
    ) -> Fading<'_> {
        let size = editor.frame().size();
        let on_page = over_page(editor);
        let shown = shown.map(|spans| &spans.toast);
        self.take_chips(editor, (shown, listed), motion);
        for (index, kept) in self.kept.iter_mut().enumerate() {
            let own = shown.filter(|toast| !toast.on_page && usize::from(toast.tell) == index);
            if let Some(toast) = own {
                let origin = origin(editor);
                let same = kept.as_ref().is_some_and(|kept| {
                    (&kept.toast, &kept.text[..], &kept.about[..]) == (toast, text, about)
                        && (kept.origin, kept.size) == (origin, size)
                });
                if !same {
                    *kept = Some(Kept {
                        toast: toast.clone(),
                        text: text.to_owned(),
                        about: about.to_owned(),
                        origin,
                        size,
                    });
                }
            } else if on_page
                || (listed && index == 1)
                || kept.as_ref().is_some_and(|kept| kept.size != size)
            {
                *kept = None;
            }
        }
        let [message, tell] = &mut self.kept;
        let shows = |index: usize| {
            shown.is_some_and(|toast| !toast.on_page && usize::from(toast.tell) == index)
        };
        [
            fading(message, (GROUPS[0], shows(0)), motion),
            fading(tell, (GROUPS[1], shows(1)), motion),
        ]
    }

    /// The chips over the selected page in the frame: one that shows, and one that fades until it
    /// is gone, or its page is, or the key list takes its place.
    fn take_chips(
        &mut self,
        editor: &Editor,
        (shown, listed): (Option<&Toast>, bool),
        motion: &mut Motion,
    ) {
        let window = editor.tiled().0;
        let page = (window.id(), window.buffer(), editor.frame().size());
        let on_page = over_page(editor);
        for (index, chip) in self.chips.iter_mut().enumerate() {
            let shows =
                shown.is_some_and(|toast| toast.on_page && usize::from(toast.tell) == index);
            let stays = on_page
                && !(listed && index == 1)
                && chip.as_ref().is_some_and(|chip| chip.page == page);
            let lift = if shows {
                Some(motion.shown(GROUPS[index]))
            } else if stays {
                motion.leaving(GROUPS[index])
            } else {
                None
            };
            *chip = lift.map(|lift| Chip { page, shows, lift });
        }
    }

    #[cfg(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    ))]
    /// How the last frame's chips over the selected page are drawn, a message's first; none for
    /// one that does not show.
    pub(in crate::app::draw) fn chips(&self) -> [Option<Lift>; 2] {
        self.chips.map(|chip| chip.map(|chip| chip.lift))
    }

    /// The frame was not presented, so no other is due for the motion: a chip that shows is in
    /// its place, and one that fades is gone.
    pub(in crate::app::draw) fn settle(&mut self) {
        for chip in &mut self.chips {
            *chip = chip.filter(|chip| chip.shows);
            if let Some(chip) = chip {
                chip.lift = Lift::NONE;
            }
        }
    }
}

/// `kept` as it fades, unless it still `shows`; it goes once it has faded.
fn fading<'a>(
    kept: &'a mut Option<Kept>,
    (group, shows): (Group, bool),
    motion: &mut Motion,
) -> Option<(ToastSpans<'a>, [u32; 2], Lift)> {
    if shows {
        return None;
    }
    let lift = kept.as_ref().and_then(|_| motion.leaving(group));
    if lift.is_none() {
        *kept = None;
    }
    let kept = kept.as_ref()?;
    Some((
        kept.toast.clone().spans(&kept.text, &kept.about),
        kept.origin,
        lift?,
    ))
}

/// The rows of each toast that fades.
pub(in crate::app::draw) fn lines<'a>(
    fading: &'a Fading<'a>,
) -> [Option<[&'a [Span<'a>]; ROWS]>; 2] {
    [0, 1].map(|index| fading[index].as_ref().map(|(spans, ..)| spans.lines()))
}

/// The cells the panels of those that fade cover.
pub(in crate::app::draw) fn cells(fading: &Fading<'_>) -> impl Iterator<Item = CellRect> {
    (fading.iter().flatten()).map(|(spans, ..)| spans.outer())
}

/// Adds the panes of those that fade to `list`, as a toast's are.
pub(in crate::app::draw) fn panes<'a>(
    fading: &'a Fading<'a>,
    lines: &'a [Option<[&'a [Span<'a>]; ROWS]>; 2],
    marks_as_text: bool,
    list: &mut Vec<Pane<'a>>,
) {
    for ((fading, lines), ids) in fading.iter().zip(lines).zip(PANES) {
        let (Some((spans, origin, lift)), Some(lines)) = (fading, lines) else {
            continue;
        };
        let from = list.len();
        on_grid(list, *origin, |list| {
            push((PaneId(ids), spans, lines), marks_as_text, list);
        });
        for pane in &mut list[from..] {
            pane.lift = *lift;
        }
    }
}

#[cfg(test)]
mod tests;
