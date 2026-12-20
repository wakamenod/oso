//! What image-mode's keys ask of the host (ADR 0231, step 4b): to change how a window shows the
//! picture of its image-mode buffer, its size, its turn and flip, or where it is scrolled, to
//! visit the next picture in its directory, or to play an animation, show another of its frames
//! or change its speed (step 4c); and `C-c C-c`, which shows a picture's file as text and back,
//! as Emacs's `image-toggle-display` does. pdf-view-mode's keys ask through the same queue, to
//! change a window's page of a PDF or how it fits (step 5b), and to search its text (step 6b),
//! its prompt floated low while it would hide the match (step 6b-2).
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or helper; the host
//! keeps each window's view of a picture and decodes off the UI thread.

use super::Editor;
use crate::buffer::{Buffer, BufferId, Mode};
use crate::frame::FloatFamily;
use crate::minibuffer::{self, Prompt, PromptId, PromptLayout};
use crate::window::WindowId;

mod inline;
pub use inline::ImageLink;

/// What image-mode's keys asked of the host, in order, what the host notes in each window's
/// modeline for the PDF it shows, its page (step 5), and which buffers show inline images.
#[derive(Default)]
pub(super) struct Views {
    requests: Vec<ImageRequest>,
    notes: Vec<(WindowId, String)>,
    /// The buffers whose inline images show (ADR 0246, PR 8).
    inline: inline::InlineImages,
}

/// What an image-mode command asks of the host: `change` to the view `window` has of `buffer`.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageRequest {
    pub window: WindowId,
    pub buffer: BufferId,
    pub change: ImageChange,
}

/// A change to how a window shows a picture, as Emacs's image-mode makes it.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageChange {
    /// Its size as shown times this, which is more than 0 (`i +`, `i -`, `C-<wheel>`).
    Zoom(f64),
    /// Fit it to the window as this says (`s w`, `s h`, `s i`, `s b`).
    Fit(ImageFit),
    /// This many times its own size, more than 0 (`s s`, `s p`, `s o`).
    Scale(f64),
    /// As it first showed: fitted down only, upright and not flipped (`s 0`).
    Initial,
    /// Turn it this many quarters clockwise, or back when below 0 (`i r`).
    Turn(i8),
    /// Turned this many quarters clockwise from upright, 0 to 3 (`s r`).
    Turned(u8),
    /// Flip it left to right (`i h`).
    Flip,
    /// Flip it top to bottom: half a turn and a flip, as Emacs does (`i v`).
    FlipVertically,
    /// Scroll it.
    Scroll(ImageScroll),
    /// Visit the picture this many after its own in its directory, before it if negative, in
    /// the order a listing of the directory shows (`n`, `p`), in place of its buffer. Not
    /// cyclic.
    Visit(i64),
    /// Open it in a window, from the float that shows it (ADR 0325).
    InWindow,
    /// Play its animation once through, from the frame it shows or from the first if it shows
    /// the last, or stop it if it plays (`RET`). The animation is the buffer's: every window
    /// that shows it shows the same frame.
    Animate,
    /// Show the frame this many after the one it shows, before it if negative, stopping at the
    /// first and the last (`f`, `b`).
    Frame(i64),
    /// Show this frame, counted from 1, or the first or the last past them (`F`).
    FrameNumber(i64),
    /// Change how fast its animation plays.
    Speed(ImageSpeed),
    /// Change the page of a PDF the window shows, or how it shows it (step 5b).
    Pdf(PdfChange),
}

/// A change to a window's view of a PDF, as pdf-tools' pdf-view-mode makes it.
#[derive(Clone, Debug, PartialEq)]
pub enum PdfChange {
    /// Show the page this many after the one shown, before it if negative; past the first or
    /// the last, stay and say so (`n`, `p`).
    Next(i64),
    /// Show the first page (`M-<`).
    First,
    /// Show the last page (`M->`).
    Last,
    /// Show this page, counted from 1, if there is one (`M-g g`).
    Goto(i64),
    /// Show it at its size as shown times this, which is more than 0 (`+`, `-`).
    Zoom(f64),
    /// Show it as it first showed: the page fitted to the window (`0`).
    Reset,
    /// Show the whole page as large as the window takes (`P`).
    FitPage,
    /// Show the page as wide as the window (`W`).
    FitWidth,
    /// Show the page as tall as the window (`H`).
    FitHeight,
    /// Scroll the page within itself, staying on it (`C-f`, `C-a`, `RET`) (step 5c).
    Scroll(ImageScroll),
    /// Scroll the page by lines or windows, or at its edge show the next page from its top, or
    /// the previous one from its bottom; past the first or the last, say so (`SPC`, `DEL`).
    ScrollOrPage(ImageScroll),
    /// As [`PdfChange::ScrollOrPage`] by this many lines, but past the first or the last page,
    /// stay and say nothing (`C-n`, `C-p`).
    LineOrPage(i64),
    /// Turn the PDF's pages this many quarters clockwise, anticlockwise if negative, in each
    /// window that shows it (`R`).
    Rotate(i8),
    /// Show the page this many back in the window's history of pages, forward if negative;
    /// past its ends, stay and say so (`B`, `N`).
    Back(i64),
    /// Keep the page shown, its fit and its scroll in the buffer's register of this name (`m`).
    ToRegister(char),
    /// Show the page, the fit and the scroll kept in the buffer's register of this name (`'`).
    JumpToRegister(char),
    /// Show the PDF's outline, or act on it from its own buffer (`o`, step 5d).
    Outline(OutlineAct),
    /// Search the PDF's text as isearch searches a buffer's, or act on the search under way
    /// (step 6b).
    Search(PdfSearch),
    /// List the PDF's lines that match a pattern in a buffer of their own, or act on that list
    /// from its buffer (`M-s o`, step 6c).
    Occur(OccurAct),
    /// Open the PDF's file in the system's viewer, where oso does not show it (`C-c C-o`, ADR
    /// 0249).
    OpenExternally,
    /// Turn this recolour of the PDF's pages on in each window that shows it, or off if it is on
    /// (`C-c C-r m`, `C-c C-r t`, step 5e-2).
    Recolour(Recolour),
}

/// What a key of a PDF's search asks (step 6b), as pdf-tools' isearch does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfSearch {
    /// Read a string in a prompt and search the PDF for it as it is typed, from the window's
    /// top left, or from its bottom right if `backward` (`C-s`, `C-r`).
    Start { backward: bool },
    /// Go to the next match, or the one before if `backward`, on to the next page with one;
    /// past the last, fail, and then go round (`C-s`, `C-r` in its prompt).
    Step { backward: bool },
    /// End the search where it is (`RET`).
    Done,
}

/// What a key of pdf-tools' outline asks, from the PDF's window or the outline's own (step 5d).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineAct {
    /// Show the PDF's outline in a buffer of its own in another window, selected unless not
    /// `select` (`o`, `C-u o`).
    Show { select: bool },
    /// Show the page of the entry at point in the PDF's window, and select that window (`RET`).
    Follow,
    /// As [`OutlineAct::Follow`], then quit the outline's window (`M-RET`).
    FollowAndQuit,
    /// Show the page of the entry at point in the PDF's window, staying in the outline (`SPC`,
    /// `C-o`).
    Display,
    /// Select the PDF's window (`o`).
    SelectPdf,
    /// Move to the entry of the page the PDF's window shows (`.`).
    ToCurrentPage,
    /// Quit the outline's window and kill its buffer (`C-c C-q`).
    QuitAndKill,
}

/// How a PDF's pages are coloured again as they are drawn, as pdf-tools' minor modes do (step
/// 5e-2). One at a time, per buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recolour {
    /// Dark for reading at night: pdf-tools' midnight mode, which keeps each colour's hue and
    /// turns its lightness round between its colours, `#839496` on `#002b36`.
    Midnight,
    /// In the theme's text colours: pdf-tools' themed mode, which maps each colour's lightness
    /// onto the line from the theme's foreground to its background, losing its hue.
    Themed,
}

/// What a key of pdf-tools' occur asks (step 6c), from the PDF's window, the search's prompt or
/// the list's own buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OccurAct {
    /// Read a pattern in a prompt that offers the last one, a regexp, or a string if `literal`
    /// (`M-s o`, `C-u M-s o`).
    Read { literal: bool },
    /// List the lines that match `pattern`, as the prompt read it: empty for the one it offered.
    Start { pattern: String },
    /// End the search under way where it is, and list the lines its string matches (`M-s o` in
    /// its prompt).
    FromSearch,
    /// Show the match of the line at point in the PDF's window, and select it (`RET`).
    Goto,
    /// Show the match of the line at point in the PDF's window, staying in the list (`C-o`,
    /// `SPC`).
    View,
    /// List the lines that match the list's pattern again (`g`).
    Again,
}

/// A change to how fast an animation plays, as Emacs's image-mode makes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageSpeed {
    /// Twice as fast (`a +`).
    Faster,
    /// Half as fast (`a -`).
    Slower,
    /// The other way, backwards from forwards (`a r`).
    Reverse,
    /// At the speed its file says, keeping its way (`a 0`).
    Reset,
}

/// How a picture larger than its window fits it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFit {
    /// As large as fits both ways, up or down (`s w`, `fit-window`).
    Window,
    /// As wide as the window, scrolled down and up (`s i`, `fit-width`).
    Width,
    /// As tall as the window, scrolled across (`s h`, `fit-height`).
    Height,
    /// Down only to fit both ways (`s b`, `image-auto-resize` `t`), as it first shows.
    Both,
}

/// Where a picture larger than its window is scrolled to, always within it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageScroll {
    /// Down by this many lines of text, up when below 0 (`C-n`, `C-p`; `SPC` with a number).
    Lines(i64),
    /// Right by this many columns of text, left when below 0 (`C-f`, `C-b`).
    Columns(i64),
    /// Down by this many windows less two lines, up when below 0 (`SPC`, `S-SPC`, `DEL`).
    Screens(i64),
    /// To its left edge (`C-a`).
    Left,
    /// To its right edge (`C-e`).
    Right,
    /// To its top left (`M-<`).
    Top,
    /// To its bottom right (`M->`).
    Bottom,
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_image(&mut self, request: ImageRequest) {
        self.views.requests.push(request);
    }

    /// What image-mode commands asked of the host, oldest first.
    pub fn take_image_requests(&mut self) -> Vec<ImageRequest> {
        std::mem::take(&mut self.views.requests)
    }

    /// Notes `note` in the modeline of `window` while it shows a PDF, after its mode, as
    /// pdf-tools' `P3/12` is a window's (ADR 0231, step 5); an empty one notes nothing.
    pub fn set_view_note(&mut self, window: WindowId, note: String) {
        // A closed window's note goes too.
        let windows = &self.windows;
        self.views
            .notes
            .retain(|(each, _)| *each != window && windows.iter().any(|shown| shown.id() == *each));
        if !note.is_empty() {
            self.views.notes.push((window, note));
        }
    }

    /// What the host notes in `window`'s modeline for its PDF, if anything.
    pub fn view_note(&self, window: WindowId) -> &str {
        self.views
            .notes
            .iter()
            .find(|(each, _)| *each == window)
            .map_or("", |(_, note)| note)
    }

    /// Floats the open prompt `prompt` at the tiled area's bottom with `low`, else where
    /// prompts open, as a PDF's search asks while the float would hide its match (ADR 0231,
    /// step 6b-2; ADR 0241, as amended). A prompt not open is left as it is.
    pub fn set_prompt_low(&mut self, prompt: PromptId, low: bool) {
        let Some(each) = self.prompts.iter_mut().find(|each| each.id == prompt) else {
            return;
        };
        if each.low == low {
            return;
        }
        each.low = low;
        if self.prompts.last().is_some_and(|last| last.id == prompt) {
            self.relayout_prompt();
        }
    }

    /// Where `prompt`, a prompt of text with no candidates, floats with `message`, saying
    /// `label`: low if its owner asked.
    pub(super) fn text_prompt_layout(
        &self,
        prompt: &Prompt,
        label: &str,
        message: Option<&str>,
    ) -> PromptLayout {
        let place = (0, prompt.low);
        minibuffer::layout_for(
            self.float_anchor(FloatFamily::Ask),
            label,
            prompt.kind,
            message,
            place,
        )
    }

    /// Shows the picture of the image-mode buffer `id` as its file's text, in Fundamental mode
    /// with the mode's indentation, marked so that [`Editor::show_as_picture`] shows it as a
    /// picture again, as Emacs's `image-mode-as-text` does. Returns whether it did: not for a
    /// buffer that shows no picture.
    pub fn show_picture_as_text(&mut self, id: BufferId) -> bool {
        let Some(Mode::Image(format)) = self.buffer(id).map(Buffer::mode) else {
            return false;
        };
        if !self.set_buffer_mode(id, Mode::Fundamental) {
            return false;
        }
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.mark_picture_as_text(format);
        }
        true
    }

    /// Shows the buffer `id`, whose picture [`Editor::show_picture_as_text`] showed as text, as
    /// that picture again, in image-mode.
    ///
    /// # Errors
    ///
    /// If it shows no picture as text, or its text was changed: the picture is read from its
    /// file, which would not show the change.
    pub fn show_as_picture(&mut self, id: BufferId) -> Result<(), &'static str> {
        let buffer = self.buffer(id).ok_or(NOT_AS_TEXT)?;
        let format = buffer.picture_as_text().ok_or(NOT_AS_TEXT)?;
        if buffer.is_modified() {
            return Err("Save the picture's text first: it is shown from its file");
        }
        if self.set_buffer_mode(id, Mode::Image(format)) {
            Ok(())
        } else {
            Err(NOT_AS_TEXT)
        }
    }
}

/// Why `C-c C-c` shows no picture.
const NOT_AS_TEXT: &str = "Not a picture's file shown as text";

#[cfg(test)]
mod tests {
    use super::{ImageChange, ImageRequest, ImageScroll};
    use crate::buffer::{Buffer, ImageFormat, Mode, ReadOnly};
    use crate::display_map::TabWidth;
    use crate::editor::Editor;
    use crate::editor::edit_tests::self_insert;
    use crate::load::decode_all;

    #[test]
    fn a_prompt_floats_low_when_asked_and_only_the_innermost_moves_at_once() {
        use crate::frame::FrameSize;
        use crate::minibuffer::Kind;
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 34,
            columns: 100,
        });
        let kind = Kind::Text { history: None };
        let outer = editor.open_prompt("I-search: ", kind).unwrap();
        let usual = editor.prompt_layout().unwrap().regions;
        editor.set_prompt_low(outer, true);
        let low = editor.prompt_layout().unwrap().regions;
        assert!(
            low.outer.row > usual.outer.row + usual.outer.rows,
            "below where it was"
        );
        assert_eq!(
            (low.outer.rows, low.outer.columns),
            (usual.outer.rows, usual.outer.columns)
        );
        let input = editor.prompt_layout().unwrap().input;
        let size = editor.window().size();
        assert_eq!((size.rows, size.columns), (1, input.columns));
        // A prompt opened over it opens where prompts do; the flag goes with its own prompt.
        let inner = editor.open_prompt("Inner: ", kind).unwrap();
        assert!(editor.prompt_layout().unwrap().regions.outer.row < low.outer.row);
        editor.set_prompt_low(outer, false);
        editor.set_prompt_low(inner, true);
        assert_eq!(
            editor.prompt_layout().unwrap().regions.outer.row,
            low.outer.row
        );
        editor.quit();
        let back = editor.prompt_layout().unwrap().regions;
        assert_eq!(back.outer.row, usual.outer.row, "its own flag, off");
    }

    #[test]
    fn requests_are_taken_in_order_once() {
        let mut editor = Editor::default();
        let (window, buffer) = (editor.window().id(), editor.window().buffer());
        let request = |change| ImageRequest {
            window,
            buffer,
            change,
        };
        editor.request_image(request(ImageChange::Turn(1)));
        editor.request_image(request(ImageChange::Scroll(ImageScroll::Top)));
        assert_eq!(
            editor.take_image_requests(),
            [
                request(ImageChange::Turn(1)),
                request(ImageChange::Scroll(ImageScroll::Top))
            ]
        );
        assert!(editor.take_image_requests().is_empty());
    }

    /// An editor whose selected window shows `name`'s file loaded with `bytes`.
    fn showing(name: &str, bytes: &[u8]) -> (Editor, crate::buffer::BufferId) {
        let mut editor = Editor::default();
        let mut buffer = Buffer::visiting(format!("/p/{name}").into());
        buffer.apply_load(decode_all(bytes, TabWidth::default()));
        let id = editor.add_buffer(buffer);
        editor.show(id);
        (editor, id)
    }

    #[test]
    fn c_c_c_c_shows_a_picture_as_text_and_back() {
        let (mut editor, id) = showing("a.svg", b"<svg/>");
        let buffer = |editor: &Editor| -> (Mode, Option<ImageFormat>, Option<ReadOnly>) {
            let buffer = editor.buffer(id).unwrap();
            (buffer.mode(), buffer.picture_as_text(), buffer.read_only())
        };
        assert_eq!(buffer(&editor).0, Mode::Image(ImageFormat::Svg));
        assert_eq!(buffer(&editor).1, None);
        assert!(
            editor.show_as_picture(id).is_err(),
            "it shows the picture already"
        );

        assert!(editor.show_picture_as_text(id));
        assert_eq!(buffer(&editor).0, Mode::Fundamental);
        assert_eq!(buffer(&editor).1, Some(ImageFormat::Svg));
        assert_eq!(buffer(&editor).2, None, "an SVG's text may be edited");
        assert!(!editor.show_picture_as_text(id), "it shows no picture now");

        assert_eq!(editor.show_as_picture(id), Ok(()));
        assert_eq!(buffer(&editor).0, Mode::Image(ImageFormat::Svg));
        assert_eq!(buffer(&editor).1, None);
        assert_eq!(buffer(&editor).2, Some(ReadOnly::Image));
    }

    #[test]
    fn another_mode_forgets_the_picture_and_changed_text_waits_for_a_save() {
        let (mut editor, id) = showing("a.svg", b"<svg/>");
        assert!(editor.show_picture_as_text(id));
        assert!(editor.set_buffer_mode(id, Mode::Html));
        assert_eq!(editor.buffer(id).unwrap().picture_as_text(), None);
        assert!(editor.show_as_picture(id).is_err());

        assert!(editor.set_buffer_mode(id, Mode::Image(ImageFormat::Svg)));
        assert!(editor.show_picture_as_text(id));
        self_insert(&mut editor, "x");
        assert_eq!(
            editor.show_as_picture(id),
            Err("Save the picture's text first: it is shown from its file")
        );
        assert_eq!(editor.buffer(id).unwrap().mode(), Mode::Fundamental);
    }

    #[test]
    fn an_animation_s_frame_follows_its_mode_with_no_position_or_encoding() {
        let (mut editor, id) = showing("a.gif", b"GIF89a");
        let modeline = |editor: &Editor| {
            let mut status = crate::editor::Status::default();
            editor.status_into(editor.tiled().0.id(), &mut status);
            status.modeline()
        };
        assert!(!modeline(&editor).contains("Image[gif] ["), "no note yet");
        editor.set_mode_note(id, "[2/12]".into());
        let line = modeline(&editor);
        assert!(line.contains("a.gif  Image[gif] [2/12]"), "{line}");
        assert!(!line.contains("1:0") && !line.contains("LF"), "{line}");
    }

    #[test]
    fn a_pdf_s_page_is_its_window_s_in_place_of_a_position() {
        let (mut editor, _) = showing("a.pdf", b"%PDF-1.7\n");
        let window = editor.tiled().0.id();
        let modeline = |editor: &Editor| {
            let mut status = crate::editor::Status::default();
            editor.status_into(window, &mut status);
            status.modeline()
        };
        assert!(modeline(&editor).contains("a.pdf  PDFView"), "no page yet");
        editor.set_view_note(window, "P3/12".into());
        let line = modeline(&editor);
        assert!(line.contains("a.pdf  P3/12  PDFView"), "{line}");
        assert!(!line.contains("1:0") && !line.contains("LF"), "{line}");
        // A recolour's lighter follows the mode, as pdf-tools' minor modes' do (step 5e-2).
        let pdf = editor.window().buffer();
        editor.set_mode_note(pdf, "Mid".into());
        let line = modeline(&editor);
        assert!(line.contains("a.pdf  P3/12  PDFView Mid"), "{line}");
        editor.set_mode_note(pdf, String::new());
        editor.set_view_note(window, String::new());
        assert_eq!(editor.view_note(window), "");
    }
}
