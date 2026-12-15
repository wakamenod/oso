//! The native sessions' hosts (ADR 0312, step 6b): `session-hosts` lists every host in oso's
//! private directory in `*Session Hosts*`, of any state directory, and `session-host-stop` stops
//! the one at point there, after the person's `y`; `session-host-attach` attaches it (step 7a).
//! The host looks at them on a thread of its own, attaches and signals.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host.
//!
//! `session-hosts` is `Look`, as ADR 0312's section 8 has it: it shows a list and changes
//! nothing, and an agent's waits while a native session's request is in sight, as it changes
//! the window; so is `session-hosts-refresh`, its `g` in the list. `g` is bound to a command of
//! its own: `M-x` leaves out a command bound only in a keymap not active, and `session-hosts`
//! must be listed everywhere. `session-host-stop` is `Person`: it ends a process.
//! `session-host-attach` is `Person`: it takes a session over from a host no oso has (ADR 0312,
//! section 9).

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::SessionRequest;

/// Key sequences and the commands they run in `*Session Hosts*`.
pub const KEYS: &[(&str, &str)] = &[
    ("a", "session-host-attach"),
    ("k", "session-host-stop"),
    ("g", "session-hosts-refresh"),
    ("n", "next-line"),
    ("p", "previous-line"),
    ("q", "quit-window"),
    ("?", "describe-mode"),
];

/// The hosts' commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "session-hosts",
        doc: "List the native sessions' hosts in `*Session Hosts*`.

A host keeps a native session's `claude` running while no oso is attached, after a crash, for 30 minutes at most. Each row says the host's process ID, its session, whether it belongs to this oso's state directory or another's, whether it is attached here, to another oso, or orphaned and for how long, and whether its `claude` runs; or why it could not be looked at: unreachable, unverified, from an older or a newer oso. Looking changes nothing: no host is attached, and none waits longer. In the list, `a` attaches the host at point and `k` stops it.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: session_hosts,
        state: None,
    },
    Command {
        name: "session-hosts-refresh",
        doc: "In `*Session Hosts*`, look at every host again and list them (`g`).",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: session_hosts_refresh,
        state: None,
    },
    Command {
        name: "session-host-stop",
        doc: "In `*Session Hosts*`, stop the host at point (`k`), after a question.

The host ends its `claude` as a stop does, then itself. A host attached to this oso is stopped as `session-stop` stops its session. Any other is sent `SIGTERM`, only while its process is the one that started when it was listed, and only one proven a session host of this oso's build. `session-stop` on a stopped session whose host another oso runs asks the same.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: session_host_stop,
        state: None,
    },
    Command {
        name: "session-host-attach",
        doc: "In `*Session Hosts*`, attach the host at point to this oso (`a`), and take over its session.

Only an orphaned host of this oso's state directory whose session is stopped here is attached: one another oso of this state directory left when it crashed, which no oso takes by itself while this one runs. The session goes on where its `claude` is, as after a crash. Any other row says why not.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: session_host_attach,
        state: None,
    },
];

fn session_hosts(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    ctx.editor.request_session(SessionRequest::Hosts);
    Ok(())
}

fn session_hosts_refresh(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if ctx.editor.current().1.mode() != Mode::SessionHosts {
        return Err(CommandError::new("Not in *Session Hosts*"));
    }
    ctx.editor.request_session(SessionRequest::Hosts);
    Ok(())
}

fn session_host_stop(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    // The yes to its question runs it again once the question has closed, from whatever buffer
    // asked it: the host finds the stop asked, or the row at point in the list.
    ctx.editor.request_session(SessionRequest::HostStop);
    Ok(())
}

fn session_host_attach(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    ctx.editor.request_session(SessionRequest::HostAttach);
    Ok(())
}
