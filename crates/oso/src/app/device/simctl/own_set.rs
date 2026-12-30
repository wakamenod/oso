//! The calls of `simctl` in a device set of oso's own (ADR 0360, step 7): the only ones that make and
//! delete a simulator.
//!
//! Must not depend on: the person's devices, the editor or the UI thread.
//!
//! - **Every call names the set,** by `--set` and its folder: [`OwnSet`] is made with one and has no way
//!   to leave it out. So the person's devices are never made, started or deleted here. [`models_without_a_set`]
//!   alone names none: it reads what systems are installed, and no device.
//! - What is in the set was made by oso. So a device that a call made after its time was over is found
//!   again, by the set's list.

use std::cmp::Reverse;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::{Call, Device, Failed, Handle, MAX_LIST, MAX_NAME, MAX_WORDS, Power, Simctl, Udid};
use super::{judge, parse_all, printable, version};
use oso_platform::process::Sink;

/// How long the making and the deletion of a device have: each moves files.
const LONG: Duration = Duration::from_secs(60);
/// How long an app's installation has.
const INSTALL: Duration = Duration::from_secs(60);
/// What each iPhone's name begins with.
const IPHONE: &str = "iPhone ";
const IPAD: &str = "iPad ";
/// What the name of a second kind ends with that differs from the first in its memory alone.
const TWIN: &str = "(16GB)";
/// iOS's usual text size and its largest, as `simctl ui` calls them.
const USUAL_TEXT: &str = "large";
const LARGEST_TEXT: &str = "accessibility-extra-extra-extra-large";
const NO_LIST: &str = "simctl gave no list. Is Xcode installed? `xcrun simctl list` in a terminal \
                       says why";

/// `simctl` in a device set of oso's own.
#[derive(Clone)]
pub(in crate::app) struct OwnSet(Simctl);

/// A kind of iPhone, and the system it is made with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct Model {
    /// `iPhone 17` and `iOS 26.5`, cleaned.
    pub(in crate::app) name: String,
    pub(in crate::app) system: String,
    /// What `simctl` calls the two.
    kind: String,
    runtime: String,
}

impl Model {
    pub(in crate::app) fn is_ipad(&self) -> bool {
        self.name.starts_with(IPAD)
    }

    /// The number of a plain iPhone, as 17 of `iPhone 17`.
    fn plain(&self) -> Option<u32> {
        self.name.strip_prefix(IPHONE)?.parse().ok()
    }

    /// The number that its name begins with, as 17 of `iPhone 17 Pro` too; 0 for one with none.
    fn number(&self) -> u32 {
        let past = self.name.strip_prefix(IPHONE).unwrap_or_default();
        let end = past.bytes().take_while(u8::is_ascii_digit).count();
        past[..end].parse().unwrap_or(0)
    }
}

/// A device in the set.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::app) struct Made {
    pub(in crate::app) device: Device,
    /// Not if its system is gone.
    pub(in crate::app) usable: bool,
    /// What `simctl` calls its kind.
    kind: Option<String>,
}

impl Made {
    /// Whether it is one, on whatever iOS.
    pub(in crate::app) fn is_a(&self, model: &Model) -> bool {
        self.kind.as_ref() == Some(&model.kind)
    }
}

impl OwnSet {
    /// That in the folder `set`.
    pub(in crate::app) fn at(simctl: Simctl, set: PathBuf) -> Self {
        Self(Simctl {
            set: Some(set),
            ..simctl
        })
    }

    /// What the newest iOS that is installed knows: the iPhones by their number, the highest first, and then the
    /// iPads as `simctl` lists them, which have none.
    pub(in crate::app) fn models(&self, handle: &Handle) -> Result<Vec<Model>, Failed> {
        models_without_a_set(&self.0, handle)
    }

    /// The plain iPhone of that iOS, as `iPhone 17` is. `None` if there is none.
    pub(in crate::app) fn newest(&self, handle: &Handle) -> Result<Option<Model>, Failed> {
        Ok(self.models(handle)?.into_iter().max_by_key(Model::plain))
    }

    /// The devices in the set.
    pub(in crate::app) fn devices(&self, handle: &Handle) -> Result<Vec<Made>, Failed> {
        let list = list(&self.0, "devices", &[], handle)?;
        made(&list).ok_or_else(|| Failed::Said("simctl's list could not be read".into()))
    }

    /// Makes a device called `name`, which is off.
    pub(in crate::app) fn create(
        &self,
        name: &str,
        model: &Model,
        handle: &Handle,
    ) -> Result<Udid, Failed> {
        let args = ["create", name, &model.kind, &model.runtime].map(OsString::from);
        let bounds = (LONG, Some(MAX_WORDS));
        let (done, wrote) = self
            .0
            .run(Call::new(args.into()), bounds, (handle, &mut || {}))?;
        let said = String::from_utf8_lossy(&wrote);
        let made = said.lines().find_map(|line| Udid::parse(line.trim()));
        judge((done, wrote.clone()))?;
        made.ok_or_else(|| Failed::Said("simctl did not say which simulator it made".into()))
    }

    /// Begins to turn `udid` on, if it is not, which goes on after this returns.
    pub(in crate::app) fn start(&self, udid: &Udid, handle: &Handle) -> Result<(), Failed> {
        if let Err(failed) = self.0.boot(udid, handle) {
            // It would not: it may be on by now, or turning on.
            let is_on = |of: &Made| of.device.udid == *udid && of.device.power != Power::Off;
            if matches!(failed, Failed::Stopped) || !self.devices(handle)?.iter().any(is_on) {
                return Err(failed);
            }
        }
        Ok(())
    }

    /// Waits until `udid` is on.
    pub(in crate::app) fn wait(&self, udid: &Udid, handle: &Handle) -> Result<(), Failed> {
        self.0.wait_for_boot(udid, handle, &mut || {})
    }

    /// Gives the texts on `udid`, which is on, the largest size that iOS has, or its usual one. It is kept.
    pub(in crate::app) fn set_text_size(
        &self,
        udid: &Udid,
        large: bool,
        handle: &Handle,
    ) -> Result<(), Failed> {
        let size = if large { LARGEST_TEXT } else { USUAL_TEXT };
        let args = ["ui", udid.as_str(), "content_size", size];
        self.0.act(&args, self.0.limit, handle)
    }

    /// Puts the app at `app` on `udid`, in the place of an older one with its ID.
    pub(in crate::app) fn install(
        &self,
        udid: &Udid,
        app: &Path,
        handle: &Handle,
    ) -> Result<(), Failed> {
        let args = vec!["install".into(), udid.as_str().into(), app.into()];
        self.0.act_with(args, INSTALL, handle)
    }

    /// Starts the app with this `id` on `udid` with `args` and waits for its end. How it ended is not
    /// known: `simctl` says 0 for a crash too. What it writes is dropped.
    pub(in crate::app) fn launch(
        &self,
        (udid, id): (&Udid, &str),
        args: Vec<OsString>,
        limit: Duration,
        handle: &Handle,
    ) -> Result<(), Failed> {
        let own = ["launch", "--console", "--terminate-running-process"];
        let mut all: Vec<OsString> = own.map(OsString::from).into();
        all.extend([udid.as_str().into(), id.into()]);
        all.extend(args);
        let ran = (self.0).run(Call::new(all), (limit, None), (handle, &mut || {}))?;
        judge(ran)
    }

    /// Ends that app, which is no child of oso's.
    pub(in crate::app) fn terminate(
        &self,
        (udid, id): (&Udid, &str),
        handle: &Handle,
    ) -> Result<(), Failed> {
        self.0
            .act(&["terminate", udid.as_str(), id], self.0.limit, handle)
    }

    /// Starts `udid`'s shutdown and lets it go on by itself, as oso exits.
    pub(in crate::app) fn shut_down_alone(&self, udid: &Udid) -> Result<(), Failed> {
        self.0.shut_down_alone(udid)
    }

    pub(in crate::app) fn shut_down(&self, udid: &Udid, handle: &Handle) -> Result<(), Failed> {
        self.0.shut_down(udid, handle)
    }

    /// Deletes `udid` with all that is on it.
    pub(in crate::app) fn delete(&self, udid: &Udid, handle: &Handle) -> Result<(), Failed> {
        self.0.act(&["delete", udid.as_str()], LONG, handle)
    }
}

/// [`OwnSet::models`] where there is no set yet.
pub(in crate::app) fn models_without_a_set(
    simctl: &Simctl,
    handle: &Handle,
) -> Result<Vec<Model>, Failed> {
    Ok(models(&list(simctl, "runtimes", &["available"], handle)?))
}

fn list(simctl: &Simctl, of: &str, more: &[&str], handle: &Handle) -> Result<Vec<u8>, Failed> {
    let args = ["list", "-j", of].into_iter().chain(more.iter().copied());
    // Its errors apart, so that no warning lands in the middle of the list.
    let call = Call {
        stderr: Sink::Null,
        ..Call::new(args.map(OsString::from).collect())
    };
    let bounds = (simctl.limit, Some(MAX_LIST));
    match simctl.run(call, bounds, (handle, &mut || {}))? {
        (true, list) => Ok(list),
        (false, _) => Err(Failed::Said(NO_LIST.into())),
    }
}

/// What `simctl list -j devices` tells, with the kind of each.
fn made(list: &[u8]) -> Option<Vec<Made>> {
    let all = parse_all(list)?;
    let list: Value = serde_json::from_slice(list).ok()?;
    let of = list.get("devices")?.as_object()?.values();
    let kinds: Vec<_> = (of.flat_map(|of| of.as_array().into_iter().flatten()))
        .filter_map(|device| {
            let text = |key: &str| device.get(key).and_then(Value::as_str);
            Some((Udid::parse(text("udid")?)?, text("deviceTypeIdentifier")?))
        })
        .collect();
    let made = all.into_iter().map(|(device, usable)| {
        let kind = kinds.iter().find(|(udid, _)| *udid == device.udid);
        Made {
            usable,
            kind: kind.map(|(_, kind)| (*kind).to_owned()),
            device,
        }
    });
    Some(made.collect())
}

/// Whether previews are drawn on the kind called `name`.
fn is_offered(name: &str) -> bool {
    name.starts_with(IPHONE) || (name.starts_with(IPAD) && !name.ends_with(TWIN))
}

/// The iPhones and iPads of the newest iOS in `simctl list -j runtimes` that has a plain one, as `iPhone 17` is.
fn models(list: &[u8]) -> Vec<Model> {
    let read = || {
        let list: Value = serde_json::from_slice(list).ok()?;
        let text = |of: &Value, key: &str| of.get(key).and_then(Value::as_str).map(str::to_owned);
        let runtimes = list.get("runtimes")?.as_array()?.iter();
        let found = runtimes
            .filter(|runtime| text(runtime, "platform").as_deref() == Some("iOS"))
            .filter(|runtime| runtime.get("isAvailable").and_then(Value::as_bool) != Some(false))
            .filter_map(|system_of| {
                let system = printable(&text(system_of, "name")?, MAX_NAME);
                let runtime = text(system_of, "identifier").filter(|id| is_plain(id))?;
                let kinds = system_of.get("supportedDeviceTypes")?.as_array()?.iter();
                let mut models: Vec<_> = kinds
                    .filter_map(|kind| {
                        Some(Model {
                            name: text(kind, "name").filter(|name| is_offered(name))?,
                            kind: text(kind, "identifier").filter(|id| is_plain(id))?,
                            runtime: runtime.clone(),
                            system: system.clone(),
                        })
                    })
                    .map(|model| Model {
                        name: printable(&model.name, MAX_NAME),
                        ..model
                    })
                    .collect();
                models.sort_by_key(|model| (model.is_ipad(), Reverse(model.number())));
                (models.iter().any(|model| model.plain().is_some())).then_some((system, models))
            });
        found.max_by_key(|(system, _)| version(system))
    };
    read().map(|(_, models)| models).unwrap_or_default()
}

/// Whether `identifier` is one word that no program takes for an option.
fn is_plain(identifier: &str) -> bool {
    let good = |byte: u8| byte.is_ascii_alphanumeric() || b".-_".contains(&byte);
    !identifier.starts_with('-') && !identifier.is_empty() && identifier.bytes().all(good)
}

#[cfg(test)]
mod tests;
