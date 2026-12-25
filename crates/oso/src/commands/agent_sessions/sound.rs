//! The sound for what waits for the person (ADR 0358): `notify-quiet` stops it for a while, and
//! `notify-try` plays the next one once. The host has the clock and plays.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command asks the host for the rest.
//!
//! Both are `Person`: no agent makes a sound, or silences what calls the person.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::SessionRequest;

/// The sound's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "notify-quiet",
        doc: "Play no sound for what waits for you, for an hour, or as many minutes as a numeric prefix argument says; while it is quiet, sound again.\n\nWhat waits is still counted and told in words. It is not kept over a restart.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: quiet,
        state: None,
    },
    Command {
        name: "notify-try",
        doc: "Play the next sound for what waits for you once and say its name, at the volume `[sessions.notify]` sets: one of those `sound` names, or of all while it is `\"none\"`.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: try_sound,
        state: None,
    },
];

fn quiet(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let minutes = (args.prefix())
        .map(u32::try_from)
        .transpose()
        .ok()
        .filter(|minutes| *minutes != Some(0))
        .ok_or_else(|| CommandError::new("notify-quiet takes a number of minutes, 1 or more"))?;
    ctx.editor
        .request_session(SessionRequest::Quiet { minutes });
    Ok(())
}

fn try_sound(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_session(SessionRequest::TrySound);
    Ok(())
}
