//! The executable of oso's two browser helper apps, `oso Helper` and `oso Helper (Renderer)`
//! in `oso.app/Contents/Frameworks` (ADR 0206): CEF starts it for its GPU process, utilities
//! and renderers, and all it does is `oso_browser::run_helper`, which starts the sandbox, loads
//! the framework and runs the process CEF asked for. No oso code runs in a renderer.
//!
//! Must not depend on: `oso` or any crate but oso-browser; oso's own code stays in the browser
//! process.

fn main() {
    std::process::exit(oso_browser::run_helper());
}
