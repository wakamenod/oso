//! The icons of the person's pages by host (ADR 0253, "Icons", Q15): in memory, the hosts
//! used last first, so that a page with no icon of its own shows its host's; and
//! `browser/icons` under the state directory, mode `0600`, for the hosts a saved page or a
//! bookmark names, one JSON object a line as `carry::icons` writes one.
//!
//! Must not depend on: the app, the pages or CEF; icons, hosts and files in and out.
//!
//! - A host's key is its host in lower case, with its port when the address gives one other
//!   than its scheme's. A page's icon is its host's, else its parent's, label by label down to
//!   two labels; an IP address, `localhost` and a one-label name have no parent.
//! - At most [`MOST_HOSTS`] in memory, each at most 64 pixels a side: about 4 MiB. Past them,
//!   the host used least recently goes.
//! - Each kept icon is measured once (`plate`), and its picture is baked again from it when
//!   the theme changes.
//! - The file keeps at most [`MOST_KEPT`] hosts and [`MOST_BYTES`], each icon brought down to
//!   32 pixels a side. Its thread holds the icons the file has, so a host that left memory
//!   but that a saved page still names stays on disk; a host none names leaves at the next
//!   write.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use oso_platform::privacy::PrivateDir;
use oso_render::PaneImage;
use serde_json::{Value, json};

use super::plate::{Backdrop, Measure, baked, plate_colour};
use crate::carry::base64::base64;
use crate::carry::icons::{IconEntry, MOST_SIDE, icon_of};

/// The most hosts whose icons are kept in memory.
pub(in crate::app::browser) const MOST_HOSTS: usize = 256;
/// The most hosts `browser/icons` keeps, and the most bytes read or written of it.
const MOST_KEPT: usize = 600;
const MOST_BYTES: u64 = 4 << 20;
/// The file's name in `browser/`, and where a write goes first.
const FILE: &str = "icons";
const PART: &str = "icons.part";
/// The pictures' ids of hosts' icons: apart from the pages' (`ICON_IDS` with a buffer's id).
const HOST_IDS: u64 = 1 << 62;

/// An icon as CEF gave it: RGBA, premultiplied, row by row from the top.
#[derive(Clone)]
pub(in crate::app::browser) struct Icon {
    pub(in crate::app::browser) width: u32,
    pub(in crate::app::browser) height: u32,
    pub(in crate::app::browser) pixels: Arc<[u8]>,
}

/// An icon with its measure, and the picture the lists draw of it.
pub(in crate::app::browser) struct Kept {
    icon: Icon,
    measure: Measure,
    /// The plate's colour it is drawn on, if it is.
    plate: Option<[u8; 3]>,
    drawn: PaneImage,
}

impl Kept {
    /// `icon`, measured, drawn as picture `id` at `version` on `backdrop`'s list, if one is
    /// known.
    pub(in crate::app::browser) fn new(
        icon: Icon,
        id: u64,
        version: u64,
        backdrop: Option<Backdrop>,
    ) -> Self {
        let measure = Measure::of(icon.width, icon.height, &icon.pixels);
        let drawn = PaneImage {
            id,
            version,
            keep: false,
            width: icon.width,
            height: icon.height,
            pixels: icon.pixels.clone(),
        };
        let mut kept = Self {
            icon,
            measure,
            plate: None,
            drawn,
        };
        if let Some(backdrop) = backdrop {
            kept.redraw(backdrop);
        }
        kept
    }

    pub(in crate::app::browser) fn drawn(&self) -> &PaneImage {
        &self.drawn
    }

    pub(in crate::app::browser) fn icon(&self) -> &Icon {
        &self.icon
    }

    /// Draws it again for `backdrop`'s list, on a plate if it needs one there: a new version
    /// of the picture only when that changed.
    pub(in crate::app::browser) fn redraw(&mut self, backdrop: Backdrop) {
        let plate = (self.measure)
            .needs_plate(backdrop.background)
            .then(|| plate_colour(backdrop.dark));
        if plate == self.plate {
            return;
        }
        self.plate = plate;
        let (width, height, pixels) = match plate {
            Some(colour) => {
                let icon = &self.icon;
                let (side, pixels) = baked(icon.width, icon.height, &icon.pixels, colour);
                (side, side, Arc::from(pixels))
            }
            None => (self.icon.width, self.icon.height, self.icon.pixels.clone()),
        };
        self.drawn = PaneImage {
            id: self.drawn.id,
            version: self.drawn.version + 1,
            keep: false,
            width,
            height,
            pixels,
        };
    }
}

/// A host's icon in memory.
struct Entry {
    kept: Kept,
    /// When it was put or found last, in the cache's ticks.
    used: Cell<u64>,
}

/// The hosts' icons in memory.
#[derive(Default)]
pub(in crate::app::browser) struct HostIcons {
    entries: HashMap<String, Entry>,
    tick: Cell<u64>,
    /// The last picture id given.
    serial: u64,
    /// How many icons were put.
    changes: u64,
    /// How many times the theme changed.
    redraws: u64,
    /// The theme drawn in, by its index, and its list's background.
    backdrop: Option<(usize, Backdrop)>,
    /// What the file's thread read, until it is taken.
    pub(in crate::app::browser) read: Option<Receiver<Vec<IconEntry>>>,
    /// What decided the last hand-over to the file's thread: the saved pages' and the
    /// bookmarks' change counts, and this cache's.
    pub(in crate::app::browser) handed: Option<(u64, u64, u64)>,
}

impl HostIcons {
    /// None yet, `read` to come from the file's thread.
    pub(in crate::app::browser) fn reading(read: Receiver<Vec<IconEntry>>) -> Self {
        Self {
            read: Some(read),
            ..Self::default()
        }
    }

    /// The theme drawn in, and its list's background, if known.
    pub(in crate::app::browser) fn backdrop(&self) -> Option<(usize, Backdrop)> {
        self.backdrop
    }

    /// The theme at `index` is drawn in now: each icon is drawn again for `backdrop`.
    pub(in crate::app::browser) fn set_backdrop(&mut self, index: usize, backdrop: Backdrop) {
        self.backdrop = Some((index, backdrop));
        self.redraws += 1;
        for entry in self.entries.values_mut() {
            entry.kept.redraw(backdrop);
        }
    }

    /// How many icons were put, which grows with each.
    pub(in crate::app::browser) fn changes(&self) -> u64 {
        self.changes
    }

    /// What the lists' pictures were drawn from, which changes with an icon put or a theme.
    pub(in crate::app::browser) fn stamp(&self) -> u64 {
        self.changes + self.redraws
    }

    /// Keeps `icon` as `host`'s, the most recently used.
    pub(in crate::app::browser) fn put(&mut self, host: String, icon: Icon) {
        self.changes += 1;
        self.insert(host, icon);
    }

    /// Keeps `icon`, which the file or a restart gave back, as `host`'s, unless one is kept
    /// for it already.
    pub(in crate::app::browser) fn put_back(&mut self, host: String, icon: Icon) {
        if !self.entries.contains_key(&host) {
            self.changes += 1;
            self.insert(host, icon);
        }
    }

    fn insert(&mut self, host: String, icon: Icon) {
        if !self.entries.contains_key(&host) && self.entries.len() >= MOST_HOSTS {
            let oldest = (self.entries.iter())
                .min_by_key(|(_, entry)| entry.used.get())
                .map(|(host, _)| host.clone());
            if let Some(oldest) = oldest {
                self.entries.remove(&oldest);
            }
        }
        self.serial += 1;
        let id = super::ICON_IDS | HOST_IDS | self.serial;
        let kept = Kept::new(icon, id, 1, self.backdrop.map(|(_, backdrop)| backdrop));
        let used = Cell::new(self.next_tick());
        self.entries.insert(host, Entry { kept, used });
    }

    /// The host whose icon a page of `key` shows: its own, else its nearest parent's.
    pub(in crate::app::browser) fn source(&self, key: &str) -> Option<String> {
        lookups(key).find(|host| self.entries.contains_key(host))
    }

    /// The picture a page of `key` shows, if any, which is used now.
    pub(in crate::app::browser) fn find(&self, key: &str) -> Option<&PaneImage> {
        let entry = self.entries.get(&self.source(key)?)?;
        entry.used.set(self.next_tick());
        Some(entry.kept.drawn())
    }

    /// The icon kept for `host` itself.
    pub(in crate::app::browser) fn icon(&self, host: &str) -> Option<&Icon> {
        self.entries.get(host).map(|entry| entry.kept.icon())
    }

    /// The hosts kept, the most recently used first.
    pub(in crate::app::browser) fn by_recency(&self) -> Vec<&str> {
        let mut hosts: Vec<(&String, u64)> = (self.entries.iter())
            .map(|(host, entry)| (host, entry.used.get()))
            .collect();
        hosts.sort_by_key(|(_, used)| std::cmp::Reverse(*used));
        hosts.into_iter().map(|(host, _)| host.as_str()).collect()
    }

    /// The icons kept of `hosts`, in their order.
    pub(in crate::app::browser) fn icons_of(&self, hosts: &[String]) -> Vec<(String, Icon)> {
        (hosts.iter())
            .filter_map(|host| Some((host.clone(), self.icon(host)?.clone())))
            .collect()
    }

    fn next_tick(&self) -> u64 {
        self.tick.set(self.tick.get() + 1);
        self.tick.get()
    }
}

/// The key of `address`'s host: its host in lower case, with its port if it gives one other
/// than its scheme's; none but for an `http:` or `https:` address.
pub(in crate::app::browser) fn host_key(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once(':')?;
    let default: u16 = match scheme.to_ascii_lowercase().as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let host = super::super::names::host_of(address)?;
    let authority = (rest.strip_prefix("//")?.split(['/', '?', '#', '\\']).next())?;
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, at)| at);
    let port = match host_port.rfind(']') {
        Some(end) => host_port[end + 1..].strip_prefix(':'),
        None => host_port.split_once(':').map(|(_, port)| port),
    };
    let port = port
        .filter(|port| port.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|port| port.parse::<u16>().ok());
    match port {
        Some(port) if port != default => Some(format!("{host}:{port}")),
        _ => Some(host),
    }
}

/// `key`, then its parents label by label down to two labels, each with `key`'s port: none
/// for an IP address, `localhost` or a name of one label.
pub(in crate::app::browser) fn lookups(key: &str) -> impl Iterator<Item = String> + '_ {
    let (name, port) = match key.rsplit_once(':') {
        Some((name, port)) if !key.ends_with(']') => (name, Some(port)),
        _ => (key, None),
    };
    let numeric = name.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    let labels: Vec<&str> = if name.starts_with('[') || numeric {
        vec![name]
    } else {
        name.split('.').collect()
    };
    let parents = labels.len().saturating_sub(2);
    (0..=parents).map(move |at| {
        let name = labels[at..].join(".");
        port.map_or_else(|| name.clone(), |port| format!("{name}:{port}"))
    })
}

/// `icon` brought down to at most [`MOST_SIDE`] pixels a side, each pixel the mean of those
/// it covers, as `carry::icons` keeps one under `host`.
pub(in crate::app::browser) fn smaller(host: &str, icon: &Icon) -> IconEntry {
    let longer = icon.width.max(icon.height).max(1);
    let fit = |side: u32| (side * MOST_SIDE).div_ceil(longer).clamp(1, MOST_SIDE);
    let (width, height) = if longer <= MOST_SIDE {
        (icon.width, icon.height)
    } else {
        (fit(icon.width), fit(icon.height))
    };
    let across = spans(icon.width, width);
    let down = spans(icon.height, height);
    let row = usize::try_from(icon.width).unwrap_or(0) * 4;
    let mut rgba = Vec::with_capacity(across.len() * down.len() * 4);
    for ys in &down {
        for xs in &across {
            let mut sum = [0f32; 4];
            let mut weight = 0.0;
            for &(y, wy) in ys {
                for &(x, wx) in xs {
                    let at = y * row + x * 4;
                    let Some(pixel) = icon.pixels.get(at..at + 4) else {
                        continue;
                    };
                    for (c, total) in sum.iter_mut().enumerate() {
                        *total += f32::from(pixel[c]) * wx * wy;
                    }
                    weight += wx * wy;
                }
            }
            // A mean of bytes is a byte.
            rgba.extend(sum.map(|total| (total / f32::max(weight, f32::EPSILON)).round() as u8));
        }
    }
    IconEntry {
        host: host.to_owned(),
        width,
        height,
        rgba,
    }
}

/// For each of `to` pixels made of `from`, the pixels of `from` it covers and how much of each.
fn spans(from: u32, to: u32) -> Vec<Vec<(usize, f32)>> {
    let scale = from as f32 / to.max(1) as f32;
    (0..to)
        .map(|out| {
            let (start, end) = (out as f32 * scale, (out + 1) as f32 * scale);
            // Whole pixels of `from`: the floor and the ceiling of `start` and `end`.
            let (first, last) = (
                start.floor() as usize,
                (end.ceil() as usize).min(from as usize),
            );
            (first..last)
                .map(|at| {
                    let cover = end.min(at as f32 + 1.0) - start.max(at as f32);
                    (at, cover.max(0.0))
                })
                .collect()
        })
        .collect()
}

/// What the UI thread hands the file's thread: the hosts the file keeps, most needed first,
/// and the icons memory holds of them.
pub(in crate::app::browser) struct Handed {
    pub(in crate::app::browser) needed: Vec<String>,
    pub(in crate::app::browser) icons: Vec<(String, Icon)>,
}

/// The icons the file has or is to have, by host, each with the pixels it was brought down
/// from, if handed.
type FileIcons = HashMap<String, (Option<Arc<[u8]>>, IconEntry)>;

/// `browser/icons`, as its thread holds it.
#[derive(Default)]
pub(in crate::app::browser) struct IconFile {
    /// The icons the file has or is to have, by host, each with the pixels it was brought
    /// down from, if handed, so that the same icon handed again is not brought down again.
    kept: FileIcons,
    /// The hosts it keeps, most needed first, once handed.
    needed: Option<Vec<String>>,
    /// Handed something not written yet.
    dirty: bool,
}

impl IconFile {
    /// Reads the file in `directory`: the file as its thread holds it, and the icons to give
    /// the UI thread, as the file orders them.
    pub(in crate::app::browser) fn read(directory: &Path) -> (Self, Vec<IconEntry>) {
        let icons = match crate::sessions::record::read_file(directory, FILE, MOST_BYTES) {
            Ok(bytes) => bytes.map_or_else(Vec::new, |bytes| parse(&bytes)),
            Err(e) => {
                log::warn!("not reading the browser's icons: {e}");
                Vec::new()
            }
        };
        let kept = (icons.iter())
            .map(|icon| (icon.host.clone(), (None, icon.clone())))
            .collect();
        let file = Self {
            kept,
            ..Self::default()
        };
        (file, icons)
    }

    /// Takes what the UI thread handed: the hosts the file keeps from now on, and the icons
    /// memory holds of them.
    pub(in crate::app::browser) fn hand(&mut self, mut handed: Handed) {
        let mut seen = HashSet::new();
        handed.needed.retain(|host| seen.insert(host.clone()));
        handed.needed.truncate(MOST_KEPT);
        let needed: HashSet<&String> = handed.needed.iter().collect();
        self.kept.retain(|host, _| needed.contains(host));
        for (host, icon) in handed.icons {
            let same = (self.kept.get(&host))
                .and_then(|(from, _)| from.as_ref())
                .is_some_and(|from| Arc::ptr_eq(from, &icon.pixels));
            if needed.contains(&host) && !same {
                let small = smaller(&host, &icon);
                self.kept.insert(host, (Some(icon.pixels), small));
            }
        }
        self.needed = Some(handed.needed);
        self.dirty = true;
    }

    /// Whether something handed is not written yet.
    pub(in crate::app::browser) fn dirty(&self) -> bool {
        self.dirty
    }

    /// Writes the file in `directory` whole, if something handed is not written yet.
    pub(in crate::app::browser) fn write(&mut self, directory: &Path) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let Some(needed) = &self.needed else {
            return;
        };
        let text = capped(needed, &self.kept);
        let written = PrivateDir::open(directory)
            .and_then(|private| crate::sessions::record::replace_file(&private, FILE, PART, &text));
        if let Err(e) = written {
            log::warn!("could not keep the browser's icons: {e}");
        }
    }
}

/// `icon` as a restart carries it and the file keeps it, as `carry::icons` reads one.
pub(in crate::app::browser) fn icon_value(icon: &IconEntry) -> Value {
    json!({
        "host": icon.host,
        "width": icon.width,
        "height": icon.height,
        "rgba": base64(&icon.rgba),
    })
}

/// The file's text: the icons of `needed` that `kept` holds, in its order, at most
/// [`MOST_KEPT`] lines and [`MOST_BYTES`].
fn capped(needed: &[String], kept: &FileIcons) -> String {
    let most = usize::try_from(MOST_BYTES).unwrap_or(usize::MAX);
    let mut text = String::new();
    let icons = needed.iter().filter_map(|host| kept.get(host));
    for (_, icon) in icons.take(MOST_KEPT) {
        let line = icon_value(icon).to_string();
        if text.len() + line.len() + 1 > most {
            break;
        }
        text.push_str(&line);
        text.push('\n');
    }
    text
}

/// The icons a file's bytes hold, each host once, at most [`MOST_KEPT`].
fn parse(bytes: &[u8]) -> Vec<IconEntry> {
    let mut icons = Vec::new();
    let mut seen = HashSet::new();
    let mut bad = 0;
    for line in bytes.split(|&b| b == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let icon = (serde_json::from_slice::<Value>(line).ok()).and_then(|value| icon_of(&value));
        match icon {
            Some(icon) if seen.insert(icon.host.clone()) => icons.push(icon),
            Some(_) => {}
            None => bad += 1,
        }
    }
    if bad > 0 {
        log::warn!("left out {bad} lines of the browser's icons that hold no whole icon");
    }
    icons.truncate(MOST_KEPT);
    icons
}

#[cfg(test)]
#[path = "hosts_tests.rs"]
mod tests;
