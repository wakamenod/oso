//! A device's buffer as a restart carries it (ADR 0357, ADR 0380): its name, its device and whether oso
//! turned that on. No picture is carried.
//!
//! Must not depend on: `app`; this writes and reads the state's entry, and the app gives it the
//! device's values.
//!
//! - An emulator's ID stands where a simulator's UDID does, and `kind` says which it is. An oso that does not
//!   know emulators finds no UDID there, and drops the buffer.

use std::time::{Duration, SystemTime};

use serde_json::{Map, Value};

/// The longest text an entry may hold, in bytes.
const MOST: usize = 1024;

/// A device's buffer to put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceEntry {
    /// The buffer's name.
    pub title: String,
    /// The simulator's UDID, or the ID of the emulator's device.
    pub id: String,
    pub emulator: bool,
    pub name: String,
    /// Its system, as `iOS 26.5`.
    pub system: String,
    /// oso turned it on, so it asks before it shuts it down.
    pub turned_on: bool,
    /// The process of an emulator that oso started, and when it began: a number may be used again.
    pub process: Option<(u32, SystemTime)>,
}

/// What `kind` says of an emulator. A simulator's entry has none, as before there were others.
const EMULATOR: &str = "emulator";

/// `process` as the entry has it: its number, and when it began in microseconds.
#[cfg(any(test, target_os = "macos"))]
fn written((id, began): (u32, SystemTime)) -> Option<[u64; 2]> {
    let since = began.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some([u64::from(id), u64::try_from(since.as_micros()).ok()?])
}

fn read(process: &Value) -> Option<(u32, SystemTime)> {
    let [id, began] = process.as_array()?.as_slice() else {
        return None;
    };
    let began = Duration::from_micros(began.as_u64()?);
    Some((
        u32::try_from(id.as_u64()?).ok()?,
        SystemTime::UNIX_EPOCH.checked_add(began)?,
    ))
}

/// Adds each of `devices`, by its buffer's id, to the exported `state`'s buffers: to the stand-in
/// a window that shows it already has, else as a buffer of its own, which no window shows.
#[cfg(any(test, target_os = "macos"))]
pub fn add(state: &mut Value, devices: &[(u64, DeviceEntry)]) {
    let Some(buffers) = state.get_mut("buffers").and_then(Value::as_array_mut) else {
        return;
    };
    for (id, device) in devices {
        let (emulator, process) = (device.emulator, device.process.and_then(written));
        let mut device = serde_json::json!({
            "title": device.title,
            "udid": device.id,
            "name": device.name,
            "system": device.system,
            "turned_on": device.turned_on,
        });
        if emulator {
            device["kind"] = EMULATOR.into();
            device["process"] = serde_json::json!(process);
        }
        let stand_in = (buffers.iter_mut())
            .find(|entry| entry["id"].as_u64() == Some(*id) && entry["path"].is_null());
        match stand_in {
            Some(entry) => entry["device"] = device,
            None => buffers.push(serde_json::json!({ "id": id, "path": null, "device": device })),
        }
    }
}

/// The device `entry`, a buffer's, holds, if any.
pub(super) fn parse(entry: &Map<String, Value>) -> Result<Option<DeviceEntry>, String> {
    let device = match entry.get("device") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(device)) => device,
        Some(_) => return Err("a buffer's device is not an object".into()),
    };
    let text = |name: &str| match device.get(name) {
        Some(Value::String(text)) if text.len() <= MOST => Ok(text.clone()),
        _ => Err(format!(
            "a device's {name} is not a string of at most {MOST} bytes"
        )),
    };
    Ok(Some(DeviceEntry {
        title: text("title")?,
        id: text("udid")?,
        emulator: device.get("kind").and_then(Value::as_str) == Some(EMULATOR),
        name: text("name")?,
        system: text("system")?,
        turned_on: (device.get("turned_on").and_then(Value::as_bool))
            .ok_or("a device does not say whether oso turned it on")?,
        process: device.get("process").and_then(read),
    }))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use serde_json::json;

    use super::{DeviceEntry, add, parse};

    fn phone() -> DeviceEntry {
        DeviceEntry {
            title: "*device: iPhone 17*".into(),
            id: "0A1B2C3D-0000-4000-8000-00000000000A".into(),
            emulator: false,
            name: "iPhone 17".into(),
            system: "iOS 26.5".into(),
            turned_on: true,
            process: None,
        }
    }

    #[test]
    fn an_emulator_is_carried_with_its_kind_and_its_process_and_a_simulator_as_before() {
        let began = SystemTime::UNIX_EPOCH + Duration::from_micros(1_700_000_000_123_456);
        let pixel = DeviceEntry {
            id: "Pixel_9".into(),
            emulator: true,
            process: Some((4321, began)),
            ..phone()
        };
        let mut state = json!({ "buffers": [] });
        add(&mut state, &[(4, pixel.clone()), (5, phone())]);
        let entry = |at: usize| state["buffers"][at].as_object().unwrap();
        assert_eq!(parse(entry(0)), Ok(Some(pixel.clone())));
        assert_eq!(
            entry(0)["device"]["udid"],
            "Pixel_9",
            "no UDID, to an older oso"
        );
        for key in ["kind", "process"] {
            assert!(entry(1)["device"].get(key).is_none(), "{key}");
        }
        // What cannot be read of its process is no process.
        for process in [json!([4321]), json!([-1, 2]), json!("4321"), json!(null)] {
            let mut other = entry(0).clone();
            other["device"]["process"] = process;
            let unknown = DeviceEntry {
                process: None,
                ..pixel.clone()
            };
            assert_eq!(parse(&other), Ok(Some(unknown)));
        }
    }

    #[test]
    fn a_device_comes_back_from_its_windows_stand_in_or_a_buffer_of_its_own() {
        let mut state = json!({ "buffers": [{ "id": 4, "path": null }] });
        add(&mut state, &[(4, phone()), (9, phone())]);
        let buffers = state["buffers"].as_array().unwrap();
        assert_eq!(buffers.len(), 2);
        for buffer in buffers {
            assert_eq!(parse(buffer.as_object().unwrap()), Ok(Some(phone())));
        }
    }

    #[test]
    fn an_entry_that_does_not_say_who_turned_its_device_on_is_refused() {
        let mut state = json!({ "buffers": [] });
        add(&mut state, &[(4, phone())]);
        let mut entry = state["buffers"][0].as_object().unwrap().clone();
        entry["device"].as_object_mut().unwrap().remove("turned_on");
        assert!(parse(&entry).is_err());
        entry["device"] = json!("iPhone 17");
        assert!(parse(&entry).is_err());
    }
}
