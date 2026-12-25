//! A device's buffer as a restart carries it (ADR 0357): its name, its device and whether oso
//! turned that on. No picture is carried.
//!
//! Must not depend on: `app`; this writes and reads the state's entry, and the app gives it the
//! device's values.

use serde_json::{Map, Value};

/// The longest text an entry may hold, in bytes.
const MOST: usize = 1024;

/// A device's buffer to put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceEntry {
    /// The buffer's name.
    pub title: String,
    pub udid: String,
    pub name: String,
    /// Its system, as `iOS 26.5`.
    pub system: String,
    /// oso turned it on, so it asks before it shuts it down.
    pub turned_on: bool,
}

/// Adds each of `devices`, by its buffer's id, to the exported `state`'s buffers: to the stand-in
/// a window that shows it already has, else as a buffer of its own, which no window shows.
#[cfg(any(test, target_os = "macos"))]
pub fn add(state: &mut Value, devices: &[(u64, DeviceEntry)]) {
    let Some(buffers) = state.get_mut("buffers").and_then(Value::as_array_mut) else {
        return;
    };
    for (id, device) in devices {
        let device = serde_json::json!({
            "title": device.title,
            "udid": device.udid,
            "name": device.name,
            "system": device.system,
            "turned_on": device.turned_on,
        });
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
        udid: text("udid")?,
        name: text("name")?,
        system: text("system")?,
        turned_on: (device.get("turned_on").and_then(Value::as_bool))
            .ok_or("a device does not say whether oso turned it on")?,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{DeviceEntry, add, parse};

    fn phone() -> DeviceEntry {
        DeviceEntry {
            title: "*device: iPhone 17*".into(),
            udid: "0A1B2C3D-0000-4000-8000-00000000000A".into(),
            name: "iPhone 17".into(),
            system: "iOS 26.5".into(),
            turned_on: true,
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
