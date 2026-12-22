//! Starting CEF (ADR 0206, "Loading"): a thread of its own finds `oso.app`, makes the state
//! directory's `browser/` places, and checks and loads the framework, which may take seconds the
//! first time the system sees it (E9), while another verifies and unpacks the extensions afresh
//! (B5); then, when the loop is next idle and the person's input has paused for 300 ms, or 2 s
//! after the load at most (B5c), the UI thread starts the pump and CEF, once: 40 to 70 ms with no
//! extension, about 330 ms with uBlock Origin Lite, which Chromium loads inside it. The page that
//! waited opens once CEF says its context is ready.
//!
//! Must not depend on: the pages beyond the one that waited; this only starts.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use oso_browser::extensions::{self, Prepared};
use oso_browser::update::{self, Identity, Trial};
use oso_browser::{Framework, Keychain, Settings};
use oso_platform::privacy::{PrivateDir, STATE_DIR_VARIABLE};
use oso_platform::signature::{self, Signer};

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
    /// The extensions ready for this start, and how long that took (B5).
    pub(super) extensions: Prepared,
    prepared_in: Duration,
    /// When the first page asked for the browser, and when the UI thread was told it loaded
    /// (B5c).
    asked: Instant,
    arrived: Option<Instant>,
}

/// How long input must have paused before CEF starts (B5c): its `CefInitialize` holds the UI
/// thread up to a third of a second, which a key typed then would wait out.
const QUIET: Duration = Duration::from_millis(300);
/// How long after it loaded CEF starts though input goes on, so that a page never waits for
/// the person to stop (B5c).
const AT_MOST: Duration = Duration::from_secs(2);

/// When CEF, loaded at `loaded`, may start, with the person's last input at `input`.
fn start_at(loaded: Instant, input: Option<Instant>) -> Instant {
    let quiet = input.map_or(loaded, |input| input + QUIET);
    quiet.max(loaded).min(loaded + AT_MOST)
}

/// How long one start of CEF took, from the first page's asking (B5c), logged once its
/// context is ready.
#[derive(Debug)]
pub(super) struct Spans {
    /// Checking and loading the framework, and getting the extensions ready, off the UI thread.
    loading: Duration,
    /// Waiting for input to pause.
    waited: Duration,
    /// `CefInitialize`, on the UI thread.
    initialize: Duration,
    /// When it returned.
    initialized: Instant,
}

impl Spans {
    /// The spans, with the time from `CefInitialize`'s return to now, when the context is
    /// ready.
    pub(super) fn ready(&self) -> String {
        format!(
            "loading {:?}, waiting for input to pause {:?}, CefInitialize {:?}, then {:?}",
            self.loading,
            self.waited,
            self.initialize,
            self.initialized.elapsed()
        )
    }
}

/// How the loading thread waits for the instance before to go, after this one has taken over:
/// its pages close in 1 s at most, then `CefShutdown`, among the rest of its exit, which has no
/// time limit. It waits with none either (ADR 0296); past `tell`, each page says so.
#[derive(Clone, Copy, Debug)]
struct BeforeWaits {
    /// How often it is looked for until `tell`.
    look: Duration,
    /// How often after.
    later: Duration,
    tell: Duration,
}

/// The waits a restart's new instance uses.
const BEFORE_WAITS: BeforeWaits = BeforeWaits {
    look: Duration::from_millis(20),
    later: Duration::from_millis(250),
    tell: Duration::from_secs(5),
};

/// The extensions to load with CEF.
pub(super) struct Extensions {
    /// The names of oso's pinned ones `[browser] extensions` lists (B5).
    pub(super) names: Vec<String>,
    /// The person's own ones they let in (ADR 0311).
    pub(super) own: Vec<extensions::Own>,
}

/// Starts the thread that loads the framework; it tells the UI thread what came of it. `own`
/// is this process's executable as read at start, before any swap (step B7b); `before`, the
/// instance before's process id, if a restart started this one; `extensions`, those to load.
/// `asked` is when the first page asked for the browser.
pub(super) fn load(
    waker: &Waker,
    asked: Instant,
    own: Option<Identity>,
    before: Option<u32>,
    extensions: Extensions,
) {
    let waker = waker.clone();
    let started = std::thread::Builder::new()
        .name("oso-browser-load".into())
        .spawn(move || {
            wait_for(before, parent_id, BEFORE_WAITS, |pid| {
                waker.send(UserEvent::Browser(Told::WaitsForBefore(pid)));
            });
            let loaded = find_and_load(own, &extensions, asked);
            waker.send(UserEvent::Browser(Told::Loaded(Box::new(loaded))));
        });
    if let Err(e) = started {
        log::warn!("the browser's loading thread did not start: {e}");
    }
}

/// Waits until the instance `before` this one has gone, as `parent_now` tells: it ends its CEF
/// as it exits, after this one took over, and the profile is one process's (ADR 0206, B2). Its
/// going makes this process launchd's child. There is no time limit (ADR 0296): past
/// `waits.tell`, `told` hears it is still waited for, once.
fn wait_for(
    before: Option<u32>,
    parent_now: impl Fn() -> u32,
    waits: BeforeWaits,
    told: impl FnOnce(u32),
) {
    let Some(before) = before else {
        return;
    };
    let started = Instant::now();
    let mut told = Some(told);
    while parent_now() == before {
        let long = started.elapsed() >= waits.tell;
        if long && let Some(told) = told.take() {
            told(before);
        }
        std::thread::sleep(if long { waits.later } else { waits.look });
    }
    let waited = started.elapsed();
    if waited >= waits.look {
        log::info!("the browser waited {waited:?} for the oso before to go");
    }
}

/// This process's parent now.
fn parent_id() -> u32 {
    std::os::unix::process::parent_id()
}

/// Finds `oso.app` and the state directory, and checks and loads the framework, after judging a
/// build an install left on trial, while the extensions `wanted` are got ready.
fn find_and_load(
    own: Option<Identity>,
    wanted: &Extensions,
    asked: Instant,
) -> Result<Loaded, String> {
    let names = &wanted.names[..];
    let probe = super::probe::wanted(names);
    let app = this_app()?;
    let browser = oso_platform::privacy::state_dir()
        .ok_or("there is no state directory for the browser's profile")?
        .join("browser");
    let keychain = keychain_for(
        cfg!(feature = "dev"),
        std::env::var_os(STATE_DIR_VARIABLE).is_some(),
        signature::own_signer().ok(),
    );
    // Cookies kept with one key cannot be read with the other, and Chromium may drop them, so
    // each key has a profile of its own: a dev build never opens the person's.
    let profile = browser.join(match keychain {
        Keychain::Own => "profile",
        Keychain::Mock => "profile-mock",
    });
    log::info!("the browser keeps its profile with the {keychain:?} keychain");
    let log = browser.join("log");
    // As the updater opens `browser/`: refused if another user could reach it (ADR 0206).
    for dir in [&browser, &profile, &log] {
        PrivateDir::open(dir.as_path()).map_err(|e| e.to_string())?;
    }
    // Before CEF reads the profile (B4d), and Chromium's own records of the pages last shown
    // gone (ADR 0206, "Chromium's own records").
    super::profile::no_experiments(&profile)?;
    super::profile::preferences_set(&profile)?;
    super::profile::forget_records(&profile)?;
    // The one native messaging host CEF may start, 1Password's, only while it is listed (B5b).
    let hosts_said = extensions::native_hosts(&profile, names);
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
    let (framework, (mut extensions, prepared_in)) =
        load_beside_extensions(&framework, &browser, wanted, probe);
    extensions.said.extend(hosts_said);
    let first = extensions.loaded.iter().find_map(|loaded| loaded.first);
    if let Some(Err(why)) = first.map(|script| super::profile::forget_workers(&profile, script)) {
        extensions.said.push(why);
    }
    let framework = match framework {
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
            keychain,
            extensions: (extensions.loaded.iter())
                .map(|loaded| (loaded.id.clone(), loaded.dir.clone()))
                .collect(),
        },
        took: started.elapsed(),
        trial,
        extensions,
        prepared_in,
        asked,
        arrived: None,
    })
}

/// Loads the framework at `framework` while a thread of its own verifies and unpacks the
/// extensions `wanted` in `browser`: each takes a few hundred milliseconds at most, so the first page
/// waits for the longer. Without that thread, the extensions are got ready after.
fn load_beside_extensions(
    framework: &Path,
    browser: &Path,
    wanted: &Extensions,
    probe: Option<&'static extensions::Probe>,
) -> (
    Result<Framework, oso_browser::LoadError>,
    (Prepared, Duration),
) {
    let prepare = || {
        let started = Instant::now();
        (
            extensions::prepare(browser, &wanted.names, &wanted.own, probe),
            started.elapsed(),
        )
    };
    std::thread::scope(|scope| {
        let preparing = std::thread::Builder::new()
            .name("oso-browser-extensions".into())
            .spawn_scoped(scope, prepare);
        let framework = Framework::load(framework);
        let prepared = match preparing {
            Ok(thread) => thread.join().unwrap_or_else(|_| {
                log::warn!("the browser's extensions were not got ready: their thread panicked");
                (Prepared::default(), Duration::ZERO)
            }),
            Err(e) => {
                log::warn!("the browser's extensions' thread did not start: {e}");
                prepare()
            }
        };
        (framework, prepared)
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
                    app: None,
                    installed: Some(None),
                    whole_app: None,
                    own: None,
                    bundle: None,
                };
                waker.send(UserEvent::Browser(Told::Install(found)));
            }
        });
    if let Err(e) = started {
        log::warn!("the browser's trial could not be settled: {e}");
    }
}

/// The key a profile's cookies are kept with (ADR 0206, Q2): the person's keychain only for an
/// oso that is no dev build, runs on the person's own state directory, and is signed with a
/// certificate, as `just install` makes it; the mock otherwise. An ad-hoc signature changes
/// with each build, so the keychain would ask again after each; a check or a session never
/// makes a keychain item.
fn keychain_for(dev: bool, scratch_state: bool, signer: Option<Signer>) -> Keychain {
    let signed = matches!(signer, Some(Signer::Certificate { .. }));
    if dev || scratch_state || !signed {
        Keychain::Mock
    } else {
        Keychain::Own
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
        engine.before_waited = None;
        match loaded {
            Ok(mut loaded) => {
                drop(engine);
                let silent = self.browser_start_silent();
                let mut engine = self.browser.engine.borrow_mut();
                loaded.arrived = Some(Instant::now());
                log::info!(
                    "the browser's framework was checked and loaded in {:?}, its extensions got ready in {:?}",
                    loaded.took,
                    loaded.prepared_in
                );
                for ready in &loaded.extensions.loaded {
                    log::info!("the browser loads {} {}", ready.title, ready.version);
                }
                let said = loaded.extensions.said.clone();
                let version = (loaded.framework.version())
                    .map(|(cef, chromium)| (cef.to_owned(), chromium.to_owned()));
                let own = self.own_extensions_said(&loaded.extensions.loaded, silent);
                engine.phase = Phase::Loaded(Box::new(loaded));
                drop(engine);
                self.note_loaded_version(version);
                for why in said.iter().filter(|why| own.refused(why)) {
                    self.own_refused(why.clone());
                }
                for why in said {
                    if silent {
                        log::warn!("the browser, started ahead: {why}");
                    } else if own.refused(&why) {
                        // The person's own extension, which they said `y` to (ADR 0311).
                        self.editor.error(format!("Browser: {why}"));
                    } else {
                        self.editor.message(format!("Browser: {why}"));
                    }
                }
                own.say(&mut self.editor, silent);
            }
            Err(why) => {
                engine.phase = Phase::Failed(why.clone());
                drop(engine);
                if self.browser_start_silent() {
                    log::warn!("the browser, started ahead, did not load: {why}");
                } else {
                    self.editor
                        .error(format!("The browser did not load: {why}"));
                }
                self.sync_pages();
                self.request_redraw();
            }
        }
    }

    /// The person's key, input method event, wheel turn or mouse button came: CEF, if it is to
    /// start, waits for input to pause (B5c); if it runs, its pump's fallback is short again.
    pub(in crate::app) fn note_browser_input(&mut self) {
        self.browser.input_at = Some(Instant::now());
        self.touch_selected_page();
        // A key may go to a page's own view, which gives CEF work it may not ask for (B2).
        if let Ok(mut engine) = self.browser.engine.try_borrow_mut() {
            engine.nudge();
        }
    }

    /// When the loaded CEF may start: as B5c says while a page `wanted` it now, else once input
    /// has paused for longer ("Starting ahead").
    fn browser_may_start(&self, loaded: &Loaded, wanted: bool) -> Instant {
        let arrived = loaded.arrived.unwrap_or(loaded.asked);
        if wanted {
            start_at(arrived, self.browser.input_at)
        } else {
            arrived.max(self.browser_quiet_at())
        }
    }

    /// The loaded CEF, if input has paused, its phase now `Running`; `browser_start_deadline`
    /// wakes the loop for it otherwise.
    fn take_browser_if_due(&self) -> Option<Box<Loaded>> {
        let wanted = self.browser_wanted_now();
        let mut engine = self.browser.engine.borrow_mut();
        let Phase::Loaded(loaded) = &engine.phase else {
            return None;
        };
        if Instant::now() < self.browser_may_start(loaded, wanted) {
            return None;
        }
        match std::mem::replace(&mut engine.phase, Phase::Running) {
            Phase::Loaded(loaded) => Some(loaded),
            _ => None,
        }
    }

    /// When the loop must wake to start CEF, loaded and waiting for input to pause; none while
    /// nothing would start it then, so that a deadline passed does not wake it again and again.
    pub(in crate::app) fn browser_start_deadline(&self) -> Option<Instant> {
        if self.restart_holds() {
            return None;
        }
        let wanted = self.browser_wanted_now();
        let engine = self.browser.engine.borrow();
        let Phase::Loaded(loaded) = &engine.phase else {
            drop(engine);
            return self.browser_ahead_deadline();
        };
        let at = self.browser_may_start(loaded, wanted);
        (at > Instant::now()).then_some(at)
    }

    /// Stops the pump of a CEF that has ended for a restart that stayed, as nothing else holds
    /// the loop then.
    fn stop_ended_pump(&self, event_loop: &Loop<'_>) {
        let mut engine = self.browser.engine.borrow_mut();
        if engine.cef.is_none() && engine.pump.take().is_some() {
            event_loop.stop_pump();
        }
    }

    /// Before the loop waits, so with no event waiting: starts CEF if it is loaded and input
    /// has paused (B5c), and opens the page that waited (E9: the one long call is here, not in
    /// a key's frame).
    pub(in crate::app) fn start_browser_when_idle(&mut self, event_loop: &Loop<'_>) {
        self.stop_ended_pump(event_loop);
        // An instance going, or still taking over, starts no CEF: the profile and the bundle
        // are the other instance's then (ADR 0206). It starts once the restart has stayed. Nor
        // does one that is leaving.
        if self.restart_holds() || self.is_leaving(event_loop) {
            return;
        }
        self.start_browser_ahead();
        let Some(loaded) = self.take_browser_if_due() else {
            return;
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
        let (asks, asked_now) = {
            let engine = self.browser.engine.borrow();
            (engine.times.asks.clone(), engine.fallback.work_now())
        };
        let Loaded {
            framework,
            settings,
            took: _,
            trial,
            extensions,
            prepared_in: _,
            asked,
            arrived,
        } = *loaded;
        // Held while CEF runs, so that no other start removes what it loads.
        self.browser.engine.borrow_mut().extensions = extensions;
        let started = Instant::now();
        // SAFETY: on the main thread, in the window layer's loop, whose `NSApp` is oso's; once,
        // as the phase never goes back to `Loaded` from `Running`.
        let cef = unsafe {
            framework.initialize(
                &settings,
                move |delay| {
                    asks.asked(delay);
                    asked_now.asked(delay);
                    schedule.schedule(delay);
                },
                move |event| {
                    waker.send(UserEvent::Browser(Told::Cef(event)));
                },
            )
        };
        let initialized = Instant::now();
        let initialize = initialized - started;
        log::info!("CEF's initialize took {initialize:?}");
        let mut engine = self.browser.engine.borrow_mut();
        let arrived = arrived.unwrap_or(started);
        engine.starting = Some(Spans {
            loading: arrived.saturating_duration_since(asked),
            waited: started.saturating_duration_since(arrived),
            initialize,
            initialized,
        });
        if let Some(trial) = trial {
            let failed = cef.as_ref().err().map(ToString::to_string);
            settle(&self.waker, trial, failed);
        }
        match cef {
            Ok(cef) => {
                engine.cef = Some(cef);
                engine.pump = Some(pump);
                engine.profile = Some(settings.profile);
                drop(engine);
            }
            Err(why) => {
                event_loop.stop_pump();
                engine.phase = Phase::Failed(why.to_string());
                drop(engine);
                if self.browser_start_silent() {
                    log::warn!("the browser, started ahead, did not start: {why}");
                } else {
                    self.editor
                        .error(format!("The browser did not start: {why}"));
                }
            }
        }
        // The pages that waited open now, in the windows that show them.
        self.sync_pages();
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {

    use std::path::{Path, PathBuf};

    use oso_browser::Keychain;
    use oso_platform::signature::Signer;

    use std::time::{Duration, Instant};

    use super::{AT_MOST, BeforeWaits, QUIET, app_of, keychain_for, start_at, wait_for};

    /// Waits short enough for a test: pages told after 20 ms.
    const QUICK: BeforeWaits = BeforeWaits {
        look: Duration::from_millis(1),
        later: Duration::from_millis(2),
        tell: Duration::from_millis(20),
    };

    /// The loading thread waits for the instance before with no time limit, and tells the
    /// pages once, past `tell` (ADR 0296).
    #[test]
    fn the_browser_waits_for_the_oso_before_however_long_and_says_so_once() {
        let started = Instant::now();
        let parent_now = || {
            if started.elapsed() < Duration::from_millis(80) {
                7
            } else {
                1
            }
        };
        let mut told = Vec::new();
        wait_for(Some(7), parent_now, QUICK, |pid| told.push(pid));
        assert!(started.elapsed() >= Duration::from_millis(80));
        assert_eq!(told, [7]);
    }

    #[test]
    fn the_browser_does_not_wait_with_no_oso_before_or_once_it_has_gone() {
        let mut told = Vec::new();
        wait_for(None, || 7, QUICK, |pid| told.push(pid));
        wait_for(Some(7), || 1, QUICK, |pid| told.push(pid));
        assert!(told.is_empty());
    }

    #[test]
    fn cef_starts_once_input_has_paused_or_at_most_two_seconds_after_its_load() {
        let loaded = Instant::now();
        let ms = Duration::from_millis;
        // No input, or input long before: at once.
        assert_eq!(start_at(loaded, None), loaded);
        assert_eq!(start_at(loaded + ms(400), Some(loaded)), loaded + ms(400));
        // Input just before or after the load: 300 ms after it.
        assert_eq!(start_at(loaded + ms(100), Some(loaded)), loaded + QUIET);
        assert_eq!(
            start_at(loaded, Some(loaded + ms(50))),
            loaded + ms(50) + QUIET
        );
        // Input that goes on: 2 s after the load.
        assert_eq!(start_at(loaded, Some(loaded + ms(1900))), loaded + AT_MOST);
    }

    #[test]
    fn only_a_signed_installed_oso_on_its_own_state_uses_the_keychain() {
        let certificate = |developer_id| Signer::Certificate {
            sha1: [7; 20],
            developer_id,
        };
        for developer_id in [true, false] {
            let signer = Some(certificate(developer_id));
            assert_eq!(keychain_for(false, false, signer), Keychain::Own);
            assert_eq!(keychain_for(true, false, signer), Keychain::Mock);
            assert_eq!(keychain_for(false, true, signer), Keychain::Mock);
        }
        assert_eq!(
            keychain_for(false, false, Some(Signer::AdHoc)),
            Keychain::Mock
        );
        // A signature that cannot be read is no certificate.
        assert_eq!(keychain_for(false, false, None), Keychain::Mock);
    }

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
