//! The line that starts a session's `claude`: its program and arguments, made of an order.
//!
//! Must not depend on: `app` or the UI thread; it runs on the session's start thread.

use oso_platform::process::Executable;

use super::super::command::{self, Line, Start};
use super::super::identity::SessionId;
use super::super::launch::{self, Launch};
use super::super::settings;
use super::{Extra, Kind, Order, Runs, TerminalOrder};

/// The permission mode, model and effort a session's line passes: a native session's own, or
/// what a native session held for the TUI it is handed to (ADR 0165, part 4d), which is a
/// resume; none for any other terminal's start. With no model chosen so, the session's `own`,
/// which a tool started it with (ADR 0121, "A start's model, as amended").
pub(super) fn chosen_flags<'a>(
    kind: &Kind,
    runs: &'a Runs,
    own: Option<&'a str>,
) -> (
    Option<crate::channel::protocol::mode::PermissionMode>,
    Option<&'a str>,
    Option<&'a str>,
) {
    match runs {
        Runs::Native(native) => (
            native.permission_mode,
            native.model.as_deref().or(own),
            native.effort,
        ),
        Runs::Terminal(TerminalOrder {
            handed: Some(handed),
            ..
        }) if matches!(kind, Kind::Resume(_)) => (
            handed.permission_mode,
            handed.model.as_deref().or(own),
            handed.effort,
        ),
        Runs::Terminal(_) => (None, own, None),
    }
}

/// The program and arguments that start the session `id` as `order` says, in `shell`: a
/// native one in a space's directory, `gated`, with the person's own settings alone
/// (ADR 0176). Every native one, and no terminal's, has Remote Control turned off (ADR 0165), but
/// one it connects (ADR 0181).
pub(super) fn launch_of(
    order: &Order,
    id: &SessionId,
    shell: &Executable,
    extra: &Extra,
    gated: bool,
) -> Result<Launch, String> {
    let claude = launch::configured(order.claude.as_deref())?;
    let oso = std::env::current_exe()
        .map_err(|e| format!("The session did not start: oso cannot find itself: {e}"))?;
    let start = match &order.kind {
        Kind::New => Start::New { id },
        Kind::Resume(_) => Start::Resume { id },
        Kind::Fork(from) => Start::Fork { from, id },
    };
    let settings = settings::settings(
        &oso,
        &settings::Parts {
            steer_worktrees: order.steer_worktrees,
            tells: matches!(&order.runs, Runs::Terminal(terminal) if terminal.tells)
                .then(std::process::id),
            reports: order.reports,
            tells_person: order.runs.native(),
            devices: cfg!(target_os = "macos"),
            remote_control: order.runs.remote_control(),
            thought_summaries: order.runs.native(),
        },
    )
    .map_err(|e| format!("The session did not start: {e}"))?;
    let (permission_mode, model, effort) =
        chosen_flags(&order.kind, &order.runs, order.model.as_deref());
    let line = Line {
        start,
        name: &order.name,
        oso: &oso,
        oso_pid: std::process::id(),
        system_prompt: extra.system_prompt.as_deref(),
        brief: order.brief.as_deref(),
        settings: settings.as_deref(),
        add_dirs: &extra.add_dirs,
        native: order.runs.native(),
        user_settings_only: gated && order.runs.native(),
        permission_mode,
        model,
        effort,
    };
    let args = command::arguments(&line).map_err(|e| format!("The session did not start: {e}"))?;
    launch::launch(shell, claude.as_ref(), args, order.project.as_deref())
        .map_err(|e| format!("The session did not start: {e}"))
}
