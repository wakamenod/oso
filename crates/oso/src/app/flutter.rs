//! Flutter and Dart in the app (ADR 0343): which SDK a project's language server comes from
//! (step 4), Flutter's tool started (`tool`), read (`pipes`) and its protocol (`wire`),
//! `flutter daemon` (`daemon`, over `talk`), the devices chosen (`devices`) and what is kept for
//! each package (`kept`, step 6), the simulators shared with the device pane (`simulators`, ADR 0357,
//! step 6), an app run (`runs`, each on a thread of `run`, step 7) with the
//! arguments given it (`arguments`), the places its log names (`places`), `flutter pub get` (`gets`,
//! by `run` too), and whether a package was visited (`visited`).
//! Tests come in a later step.
//!
//! Must not depend on: the window system or the drawing.

mod arguments;
mod daemon;
mod devices;
pub(super) mod find;
mod gets;
mod kept;
pub(super) mod near;
mod pipes;
mod places;
mod run;
mod runs;
pub(super) mod simulators;
mod talk;
mod tool;
mod visited;
mod wire;

pub(super) use arguments::split;

use super::App;

/// Flutter's state in the app.
#[derive(Default)]
pub(super) struct Flutter {
    kept: kept::Kept,
    devices: devices::Devices,
    runs: runs::Runs,
    looks: places::Looks,
    gets: gets::Gets,
    visited: visited::Visited,
}

/// What Flutter's threads did.
#[derive(Debug)]
pub enum Done {
    Kept(kept::KeptEvent),
    Told(daemon::Told),
    Ran(runs::RunEvent),
    Looked(places::Looked),
    Got(gets::GetEvent),
    /// Whether a look found a package.
    Visited(bool),
}

impl App {
    /// Carries out what Flutter's threads found.
    pub(super) fn flutter_done(&mut self, done: Done) {
        match done {
            Done::Kept(event) => self.kept_event(event),
            Done::Told(told) => self.flutter_told(told),
            Done::Ran(event) => self.flutter_ran(event),
            Done::Looked(looked) => self.flutter_looked(looked),
            Done::Got(event) => self.flutter_got(event),
            Done::Visited(found) => self.flutter_visited(found),
        }
    }
}
