//! image-mode's commands (ADR 0231, step 4b): sizing, turning, flipping and scrolling the picture
//! the selected window shows, as Emacs's image-mode does, copying its file's name, visiting the
//! next picture in its directory, and showing its file as text and back (`C-c C-c`); and playing
//! an animation, showing its frames and changing its speed (step 4c). The scrolling commands
//! scroll a PDF's page too, within it, as pdf-view-mode keeps image-mode's (step 5c). Each change to a view, a
//! visit or an animation asks the host, which keeps each window's view of a picture, each
//! buffer's animation, and reads directories.
//!
//! Must not depend on: the view helper or its client, or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use oso_core::buffer::BufferId;
use oso_core::buffer::ImageFormat;
use oso_core::command::{ArgSpec, Args, Command, CommandError, CommandFn, Ctx, Prefix, Reach};
use oso_core::editor::{ImageChange, ImageFit, ImageRequest, ImageScroll, ImageSpeed, PdfChange};
use oso_core::frame::FloatFamily;

/// The prompt history of `s s` and `s p`.
const SCALE_HISTORY: &str = "image-scale";

/// The prompt history of `s r`.
const ROTATION_HISTORY: &str = "image-rotation";

/// The prompt history of `F`.
const FRAME_HISTORY: &str = "image-frame";

/// A view command that takes nothing.
const fn view(name: &'static str, doc: &'static str, run: CommandFn) -> Command {
    Command {
        name,
        doc,
        args: ArgSpec::None,
        reach: Reach::Look,
        run,
        state: None,
    }
}

/// A view command that takes a count.
const fn counted(name: &'static str, doc: &'static str, run: CommandFn) -> Command {
    Command {
        args: ArgSpec::Count,
        ..view(name, doc, run)
    }
}

/// image-mode's commands.
pub const COMMANDS: &[Command] = &[
    counted(
        "image-increase-size",
        "Show the picture larger, 20% a step.\n\nWith a numeric argument N, times 1 + N/10. The picture is then shown at that scale, whatever the window's size.",
        increase_size,
    ),
    counted(
        "image-decrease-size",
        "Show the picture smaller, 20% a step.\n\nWith a numeric argument N, times 1 - N/10, which must leave some of it.",
        decrease_size,
    ),
    view(
        "image-transform-fit-to-window",
        "Show the picture as large as the window takes both ways, larger or smaller.",
        |ctx, _| ask(ctx, ImageChange::Fit(ImageFit::Window)),
    ),
    view(
        "image-transform-fit-to-width",
        "Show the picture as wide as the window, larger or smaller; scroll it down and up.",
        |ctx, _| ask(ctx, ImageChange::Fit(ImageFit::Width)),
    ),
    view(
        "image-transform-fit-to-height",
        "Show the picture as tall as the window, larger or smaller; scroll it across.",
        |ctx, _| ask(ctx, ImageChange::Fit(ImageFit::Height)),
    ),
    view(
        "image-transform-fit-both",
        "Show the picture smaller to fit the window both ways, never larger, as it first shows.",
        |ctx, _| ask(ctx, ImageChange::Fit(ImageFit::Both)),
    ),
    view(
        "image-transform-reset-to-original",
        "Show the picture at its own size, one of its pixels to one of the screen's. Its turn and flip stay.",
        |ctx, _| ask(ctx, ImageChange::Scale(1.0)),
    ),
    view(
        "image-transform-reset-to-initial",
        "Show the picture as it first showed: smaller to fit the window if it must, upright and not flipped.",
        |ctx, _| ask(ctx, ImageChange::Initial),
    ),
    Command {
        name: "image-transform-set-scale",
        doc: "Show the picture at a scale of its own size read in a prompt, such as 2 or 0.5.",
        args: ArgSpec::Text {
            prompt: "Scale: ",
            history: SCALE_HISTORY,
        },
        reach: Reach::Look,
        run: set_scale,
        state: None,
    },
    Command {
        name: "image-transform-set-percent",
        doc: "Show the picture at a percentage of its own size read in a prompt, 100 if empty.",
        args: ArgSpec::Text {
            prompt: "Scale (% of original): ",
            history: SCALE_HISTORY,
        },
        reach: Reach::Look,
        run: set_percent,
        state: None,
    },
    counted(
        "image-rotate",
        "Turn the picture a quarter clockwise; with a prefix argument, a quarter back.\n\nThe turn comes before a flip, as in Emacs.",
        rotate,
    ),
    Command {
        name: "image-transform-set-rotation",
        doc: "Turn the picture to an angle read in a prompt, in degrees clockwise from upright.\n\nOnly quarter turns are shown: 0, 90, 180 or 270, or one of them plus whole turns.",
        args: ArgSpec::Number {
            prompt: "Rotation angle (in degrees): ",
            history: ROTATION_HISTORY,
        },
        reach: Reach::Look,
        run: set_rotation,
        state: None,
    },
    view(
        "image-flip-horizontally",
        "Flip the picture left to right, as shown.",
        |ctx, _| ask(ctx, ImageChange::Flip),
    ),
    view(
        "image-flip-vertically",
        "Flip the picture top to bottom, as shown: half a turn and a flip, as in Emacs.",
        |ctx, _| ask(ctx, ImageChange::FlipVertically),
    ),
    counted(
        "image-scroll-up",
        "Scroll the picture up by a window less two lines, stopping at its bottom.\n\nWith a numeric argument N, by N lines (down if N is negative), and with `C-u -` alone a window down.",
        |ctx, args| scroll(ctx, screen_or_lines(args, 1)),
    ),
    counted(
        "image-scroll-down",
        "Scroll the picture down by a window less two lines, stopping at its top.\n\nWith a numeric argument N, by N lines (up if N is negative), and with `C-u -` alone a window up.",
        |ctx, args| scroll(ctx, screen_or_lines(args, -1)),
    ),
    counted(
        "image-next-line",
        "Scroll the picture up by N lines, 1 with no argument, stopping at its bottom.",
        |ctx, args| scroll(ctx, ImageScroll::Lines(count(args))),
    ),
    counted(
        "image-previous-line",
        "Scroll the picture down by N lines, 1 with no argument, stopping at its top.",
        |ctx, args| scroll(ctx, ImageScroll::Lines(-count(args))),
    ),
    counted(
        "image-forward-hscroll",
        "Scroll the picture left by N columns, 1 with no argument, stopping at its right edge.",
        |ctx, args| scroll(ctx, ImageScroll::Columns(count(args))),
    ),
    counted(
        "image-backward-hscroll",
        "Scroll the picture right by N columns, 1 with no argument, stopping at its left edge.",
        |ctx, args| scroll(ctx, ImageScroll::Columns(-count(args))),
    ),
    view(
        "image-bol",
        "Scroll the picture across to its left edge.",
        |ctx, _| scroll(ctx, ImageScroll::Left),
    ),
    view(
        "image-eol",
        "Scroll the picture across to its right edge.",
        |ctx, _| scroll(ctx, ImageScroll::Right),
    ),
    view(
        "image-bob",
        "Scroll the picture to its top left corner.",
        |ctx, _| scroll(ctx, ImageScroll::Top),
    ),
    view(
        "image-eob",
        "Scroll the picture to its bottom right corner.",
        |ctx, _| scroll(ctx, ImageScroll::Bottom),
    ),
    Command {
        name: "image-mode-copy-file-name-as-kill",
        doc: "Copy the name of the picture's file, its whole path, to the kill ring and the clipboard.",
        args: ArgSpec::None,
        // It writes to the clipboard.
        reach: Reach::Person,
        run: copy_file_name,
        state: None,
    },
    Command {
        name: "image-next-file",
        doc: "Visit the next picture in this one's directory, in place of its buffer.\n\nWith a numeric argument N, the Nth picture after it, or before it if N is negative. The order is an open dired listing's of the directory, else the one a new listing would show; it stops at the last picture.",
        args: ArgSpec::Count,
        // It opens a file, as `C-x C-f` does.
        reach: Reach::Person,
        run: |ctx, args| ask(ctx, ImageChange::Visit(signed(args))),
        state: None,
    },
    Command {
        name: "image-previous-file",
        doc: "Visit the picture before this one in its directory, in place of its buffer.\n\nWith a numeric argument N, the Nth picture before it, or after it if N is negative. The order is an open dired listing's of the directory, else the one a new listing would show; it stops at the first picture.",
        args: ArgSpec::Count,
        // It opens a file, as `C-x C-f` does.
        reach: Reach::Person,
        run: |ctx, args| ask(ctx, ImageChange::Visit(signed(args).saturating_neg())),
        state: None,
    },
    Command {
        name: "image-open-in-window",
        doc: "Open the picture a conversation's viewer shows in the window beside, and close the viewer.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: open_in_window,
        state: None,
    },
    view(
        "image-toggle-display",
        "Show the picture's file as text, an SVG's in XML mode and another's in Fundamental mode, or a picture's file shown so as the picture again.\n\nAn SVG's text may then be edited; once saved, it shows as a picture again.",
        toggle_display,
    ),
    view(
        "image-toggle-animation",
        "Play the picture's animation once through, or stop it if it plays.\n\nIt plays from the frame shown, or from the first if the last shows. Every window that shows the picture shows the same frame.",
        |ctx, _| ask(ctx, ImageChange::Animate),
    ),
    counted(
        "image-next-frame",
        "Show the animation's next frame.\n\nWith a numeric argument N, the Nth frame after it, or before it if N is negative. It stops at the last frame.",
        |ctx, args| ask(ctx, ImageChange::Frame(signed(args))),
    ),
    counted(
        "image-previous-frame",
        "Show the animation's frame before this one.\n\nWith a numeric argument N, the Nth frame before it, or after it if N is negative. It stops at the first frame.",
        |ctx, args| ask(ctx, ImageChange::Frame(signed(args).saturating_neg())),
    ),
    Command {
        name: "image-goto-frame",
        doc: "Show the animation's frame of a number read in a prompt, or given as a numeric argument, counted from 1.\n\nPast the first or the last, it shows that one.",
        args: ArgSpec::Number {
            prompt: "Show frame number: ",
            history: FRAME_HISTORY,
        },
        reach: Reach::Look,
        run: goto_frame,
        state: None,
    },
    view(
        "image-increase-speed",
        "Play the picture's animation twice as fast.",
        |ctx, _| ask(ctx, ImageChange::Speed(ImageSpeed::Faster)),
    ),
    view(
        "image-decrease-speed",
        "Play the picture's animation half as fast.",
        |ctx, _| ask(ctx, ImageChange::Speed(ImageSpeed::Slower)),
    ),
    view(
        "image-reverse-speed",
        "Play the picture's animation the other way: backwards if it played forwards.",
        |ctx, _| ask(ctx, ImageChange::Speed(ImageSpeed::Reverse)),
    ),
    view(
        "image-reset-speed",
        "Play the picture's animation at the speed its file says, the way it plays now.",
        |ctx, _| ask(ctx, ImageChange::Speed(ImageSpeed::Reset)),
    ),
];

/// Whether the selected window is the picture viewer's float (ADR 0325).
fn in_viewer(ctx: &Ctx<'_>) -> bool {
    let editor = &ctx.editor;
    editor.buffer_float_layout().is_some() && editor.buffer_float_family() == FloatFamily::Picture
}

/// The viewer's picture in a window, where its file's text and its animation show too.
fn open_in_window(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !in_viewer(ctx) {
        return Err(CommandError::new("No picture is shown in a float"));
    }
    ask(ctx, ImageChange::InWindow)
}

/// The image-mode buffer the selected window shows, or why there is none.
fn picture(ctx: &Ctx<'_>) -> Result<BufferId, CommandError> {
    let (window, buffer) = ctx.editor.current();
    if buffer.is_image() {
        Ok(window.buffer())
    } else {
        Err(CommandError::new("Not a picture shown in image-mode"))
    }
}

/// Asks the host for `change` to the selected window's view of its picture.
fn ask(ctx: &mut Ctx<'_>, change: ImageChange) -> Result<(), CommandError> {
    let buffer = picture(ctx)?;
    let window = ctx.editor.window().id();
    ctx.editor.request_image(ImageRequest {
        window,
        buffer,
        change,
    });
    ctx.request_redraw();
    Ok(())
}

/// Asks the host to scroll the selected window's picture, or its PDF's page within it.
fn scroll(ctx: &mut Ctx<'_>, scroll: ImageScroll) -> Result<(), CommandError> {
    if ctx.editor.current().1.is_pdf() {
        return super::pdfs::ask(ctx, PdfChange::Scroll(scroll));
    }
    ask(ctx, ImageChange::Scroll(scroll))
}

/// The count `args` give, 1 with none.
fn count(args: Args) -> i64 {
    i64::try_from(args.count()).unwrap_or(i64::MAX)
}

/// The number `args` give, negative too, 1 with none, as Emacs's `p` reads one.
fn signed(args: Args) -> i64 {
    let value = args.raw().map_or(1, Prefix::value);
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// A window `toward` with no number, `C-u -` alone a window the other way, or a number of lines.
pub(super) fn screen_or_lines(args: Args, toward: i64) -> ImageScroll {
    match args.raw() {
        None => ImageScroll::Screens(toward),
        Some(Prefix::Negative) => ImageScroll::Screens(-toward),
        Some(prefix) => {
            let lines = i64::try_from(prefix.value()).unwrap_or(i64::MAX);
            ImageScroll::Lines(lines.saturating_mul(toward))
        }
    }
}

/// The steps of 10% `args` give `i +` and `i -`: 2 with no argument, as in Emacs.
fn steps(args: Args) -> f64 {
    let steps = args.raw().map_or(2, Prefix::value);
    // A count past a few thousand steps sizes nothing a window can show.
    f64::from(i32::try_from(steps).unwrap_or(i32::MAX))
}

fn zoom(ctx: &mut Ctx<'_>, factor: f64) -> Result<(), CommandError> {
    if factor <= 0.0 {
        return Err(CommandError::new("The picture cannot be shown that small"));
    }
    ask(ctx, ImageChange::Zoom(factor))
}

fn increase_size(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    zoom(ctx, 1.0 + steps(args) / 10.0)
}

fn decrease_size(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    zoom(ctx, 1.0 - steps(args) / 10.0)
}

/// A scale more than 0 read from `typed`, or why not.
fn positive(typed: &str) -> Result<f64, CommandError> {
    typed
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|scale| scale.is_finite() && *scale > 0.0)
        .ok_or_else(|| CommandError::new(format!("Not a positive number: {}", typed.trim())))
}

fn set_scale(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let scale = positive(ctx.answer().unwrap_or_default())?;
    ask(ctx, ImageChange::Scale(scale))
}

/// The default `image-transform-set-percent`'s prompt offers, which an empty answer takes as
/// well when the agent channel gives one (ADR 0315).
pub(crate) fn prompt_default(name: &str) -> Option<String> {
    (name == "image-transform-set-percent").then(|| "100".to_owned())
}

fn set_percent(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let typed = ctx.answer().unwrap_or_default();
    let percent = if typed.trim().is_empty() {
        100.0
    } else {
        positive(typed)?
    };
    ask(ctx, ImageChange::Scale(percent / 100.0))
}

fn rotate(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let turn = if args.raw().is_some() { -1 } else { 1 };
    ask(ctx, ImageChange::Turn(turn))
}

fn set_rotation(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let degrees = ctx
        .number()
        .ok_or_else(|| CommandError::new("No angle given"))?;
    let degrees = degrees.rem_euclid(360);
    if degrees % 90 != 0 {
        return Err(CommandError::new(
            "Only quarter turns are shown here: 0, 90, 180 or 270 degrees",
        ));
    }
    let turns = u8::try_from(degrees / 90).unwrap_or_default();
    ask(ctx, ImageChange::Turned(turns))
}

fn goto_frame(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let frame = ctx
        .number()
        .ok_or_else(|| CommandError::new("No frame number given"))?;
    ask(ctx, ImageChange::FrameNumber(frame))
}

fn copy_file_name(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let id = picture(ctx)?;
    let buffer = ctx.editor.buffer(id);
    let Some(path) = buffer.and_then(|buffer| buffer.path()) else {
        return Err(CommandError::new("The picture has no file"));
    };
    let path = path.display().to_string();
    let secret = buffer.is_some_and(oso_core::buffer::Buffer::is_secret);
    ctx.editor.kill_new(&path, secret);
    ctx.editor.message(path);
    Ok(())
}

/// `C-c C-c`: the picture as text, or back, saying how to go the other way, as Emacs does: back
/// only for a picture whose file is text.
fn toggle_display(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    // The viewer shows pictures only (ADR 0325).
    if in_viewer(ctx) {
        ctx.editor
            .message("Open the picture in a window first (RET)");
        ctx.request_redraw();
        return Ok(());
    }
    let (_, buffer) = ctx.editor.current();
    let (shown_as_text, is_image) = (buffer.picture_as_text(), buffer.is_image());
    let id = ctx.editor.window().buffer();
    if is_image {
        ctx.editor.show_picture_as_text(id);
        ctx.editor
            .message("Type C-c C-c to view the image as an image");
    } else if let Some(format) = shown_as_text {
        ctx.editor.show_as_picture(id).map_err(CommandError::new)?;
        if format == ImageFormat::Svg {
            ctx.editor.message("Type C-c C-c to view the image as text");
        }
    } else {
        return Err(CommandError::new(
            "Not a picture, nor a picture's file shown as text",
        ));
    }
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests;
