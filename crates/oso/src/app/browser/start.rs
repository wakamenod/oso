//! Starting CEF (ADR 0206, "Loading"): a thread of its own finds `oso.app`, makes the state
//! directory's `browser/` places, and checks and loads the framework, which may take seconds the
//! first time the system sees it (E9); then, when the loop is next idle, the UI thread starts the
//! pump and CEF, 40 to 70 ms once, and opens the page that waited.
//!
//! Must not depend on: the pages beyond the one that waited; this only starts.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use oso_browser::update::{self, Identity, Trial};
use oso_browser::{Framework, Settings};
use oso_platform::privacy::PrivateDir;

use super::super::browser_update::InstallEvent;
use super::super::shell::Loop;
use super::super::{App, UserEvent, Waker};
use super::{Phase, Told};

/// The framework's bundle in `oso.app/Contents/Frameworks` (B1b).
const FRAMEWORK: &str = "Chromium Embedded Framework.framework";

/// A framework checked and loaded, and where CEF is to keep things.
#[derive(Debug)]
pub struct Loaded {
    framework: Framework,
    settings: Settings,
    /// How long the check and loading took.
    took: Duration,
    /// The first start of a build an install swapped in, settled once `CefInitialize`
    /// returns (step B7b).
    trial: Option<Trial>,
}

/// Starts the thread that loads the framework; it tells the UI thread what came of it. `own`
/// is this process's executable as read at start, before any swap (step B7b).
pub(super) fn load(waker: &Waker, own: Option<Identity>) {
    let waker = waker.clone();
    let started = std::thread::Builder::new()
        .name("oso-browser-load".into())
        .spawn(move || {
            let loaded = find_and_load(own);
            waker.send(UserEvent::Browser(Told::Loaded(Box::new(loaded))));
        });
    if let Err(e) = started {
        log::warn!("the browser's loading thread did not start: {e}");
    }
}

/// Finds `oso.app` and the state directory, and checks and loads the framework, after judging a
/// build an install left on trial.
fn find_and_load(own: Option<Identity>) -> Result<Loaded, String> {
    let app = this_app()?;
    let browser = oso_platform::privacy::state_dir()
        .ok_or("there is no state directory for the browser's profile")?
        .join("browser");
    let profile = browser.join("profile");
    let log = browser.join("log");
    // As the updater opens `browser/`: refused if another user could reach it (ADR 0206).
    for dir in [&browser, &profile, &log] {
        PrivateDir::open(dir.as_path()).map_err(|e| e.to_string())?;
    }
    // ADR 0206, B7b: a bundle an install left on trial is judged here, before anything loads:
    // a build whose first start never returned is rolled back, and this process, if it came
    // from one, keeps the browser off. One swapped in and not yet tried is marked `trying`.
    // The updater read `own` at start; failing that, it is read now.
    let own = own.or_else(update::own_identity);
    if let Some(off) = update::startup(&browser, &app, own).browser_off {
        return Err(off);
    }
    let trial = Trial::begin(&browser, &app);
    let framework = app.join("Contents/Frameworks").join(FRAMEWORK);
    if !framework.is_dir() {
        return Err(
            "oso.app holds no CEF framework: one is fetched by browser-update-check and put in by an install"
                .into(),
        );
    }
    let started = Instant::now();
    let framework = match Framework::load(&framework) {
        Ok(framework) => framework,
        Err(e) => {
            let why = e.to_string();
            return Err(match trial {
                Some(trial) => trial.failed(&why).join("; "),
                None => why,
            });
        }
    };
    Ok(Loaded {
        framework,
        settings: Settings {
            app,
            profile,
            log_file: log.join("cef.log"),
        },
        took: started.elapsed(),
        trial,
    })
}

/// Settles `trial` off the UI thread, as it writes the install's note: kept, or, with `failed`,
/// rolled back, which the UI thread is then told.
fn settle(waker: &Waker, trial: Trial, failed: Option<String>) {
    let waker = waker.clone();
    let started = std::thread::Builder::new()
        .name("oso-browser-trial".into())
        .spawn(move || match failed {
            None => trial.done(),
            Some(why) => {
                let said = trial.failed(&why);
                let found = InstallEvent::Found {
                    said,
                    waiting: None,
                    own: None,
                };
                waker.send(UserEvent::Browser(Told::Install(found)));
            }
        });
    if let Err(e) = started {
        log::warn!("the browser's trial could not be settled: {e}");
    }
}

/// The `oso.app` this process runs from, its links resolved: CEF's helpers and sandbox read
/// only inside it (E2), so a bare binary has no browser.
fn this_app() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|e| format!("cannot find oso's own program: {e}"))?;
    app_of(&exe).ok_or_else(|| {
        "the browser needs oso to run from its app, oso.app; a dev build gets one from `just dev-bundle`"
            .into()
    })
}

/// The app bundle whose `Contents/MacOS` holds `exe`.
fn app_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let fits = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension()? == "app";
    fits.then(|| app.to_owned())
}

impl App {
    /// The loading thread is done.
    pub(super) fn browser_loaded(&mut self, loaded: Result<Loaded, String>) {
        let mut engine = self.browser.engine.borrow_mut();
        if !matches!(engine.phase, Phase::Loading) {
            return;
        }
        match loaded {
            Ok(loaded) => {
                log::info!(
                    "the browser's framework was checked and loaded in {:?}",
                    loaded.took
                );
                engine.phase = Phase::Loaded(Box::new(loaded));
            }
            Err(why) => {
                engine.wanted = None;
                engine.phase = Phase::Failed(why.clone());
                drop(engine);
                self.editor
                    .message(format!("The browser did not load: {why}"));
                self.request_redraw();
            }
        }
    }

    /// Before the loop waits, so with no event waiting: starts CEF if it is loaded, and opens
    /// the page that waited (E9: the one long call is here, not in a key's frame).
    pub(in crate::app) fn start_browser_when_idle(&mut self, event_loop: &Loop<'_>) {
        // The pump of a CEF that has ended for a restart that stayed stops here, as nothing
        // else holds the loop then.
        {
            let mut engine = self.browser.engine.borrow_mut();
            if engine.cef.is_none() && engine.pump.take().is_some() {
                event_loop.stop_pump();
            }
        }
        // An instance going, or still taking over, starts no CEF: the profile and the bundle
        // are the other instance's then (ADR 0206). It starts once the restart has stayed. Nor
        // does one that is leaving.
        if self.restart_holds() || self.is_leaving(event_loop) {
            return;
        }
        let loaded = {
            let mut engine = self.browser.engine.borrow_mut();
            if !matches!(engine.phase, Phase::Loaded(_)) {
                return;
            }
            match std::mem::replace(&mut engine.phase, Phase::Running) {
                Phase::Loaded(loaded) => loaded,
                _ => return,
            }
        };
        let work = Rc::clone(&self.browser.engine);
        // No fallback of the pump's own: the engine keeps one while a page is open.
        let pump = event_loop.start_pump(Duration::MAX, move || {
            // The app never holds the engine while the loop runs the pump; this only guards.
            if let Ok(mut engine) = work.try_borrow_mut() {
                engine.work();
            }
        });
        let (schedule, waker) = (pump.clone(), self.waker.clone());
        let asks = self.browser.engine.borrow().times.asks.clone();
        let Loaded {
            framework,
            settings,
            took: _,
            trial,
        } = *loaded;
        let started = Instant::now();
        // SAFETY: on the main thread, in the window layer's loop, whose `NSApp` is oso's; once,
        // as the phase never goes back to `Loaded` from `Running`.
        let cef = unsafe {
            framework.initialize(
                &settings,
                move |delay| {
                    asks.asked(delay);
                    schedule.schedule(delay);
                },
                move |event| {
                    waker.send(UserEvent::Browser(Told::Cef(event)));
                },
            )
        };
        log::info!("CEF's initialize took {:?}", started.elapsed());
        let mut engine = self.browser.engine.borrow_mut();
        if let Some(trial) = trial {
            let failed = cef.as_ref().err().map(ToString::to_string);
            settle(&self.waker, trial, failed);
        }
        match cef {
            Ok(cef) => {
                engine.cef = Some(cef);
                engine.pump = Some(pump);
                let wanted = engine.wanted.take();
                drop(engine);
                if let Some(address) = wanted {
                    self.show_page(&address);
                }
            }
            Err(why) => {
                event_loop.stop_pump();
                engine.wanted = None;
                engine.phase = Phase::Failed(why.to_string());
                drop(engine);
                self.editor
                    .message(format!("The browser did not start: {why}"));
            }
        }
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::app_of;

    #[test]
    fn the_app_is_three_parents_up() {
        assert_eq!(
            app_of(Path::new("/a/target/dev-bundle/oso.app/Contents/MacOS/oso")),
            Some(PathBuf::from("/a/target/dev-bundle/oso.app"))
        );
        for bare in [
            "/a/target/debug/oso",
            "/a/oso.app/Contents/Resources/oso",
            "/a/oso/Contents/MacOS/oso",
        ] {
            assert_eq!(app_of(Path::new(bare)), None, "{bare}");
        }
    }
}
