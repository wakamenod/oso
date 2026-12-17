//! A stand-in for the system's malloc zones, registered before the first library loads (ADR
//! 0206, "Loading", amended "A stand-in zone"). Loading CEF's framework runs a Chromium
//! initializer that makes Chromium's allocator the default zone: it unregisters the system's
//! default and purgeable zones and registers them again. In between, no registered zone owns
//! what those two gave out, and a `free` of such a block on any other thread ends the process.
//! A stand-in, never the default, owns what its system zone owns all the while: it answers for a
//! block by asking that zone, and frees it there.
//!
//! Must not depend on: `clipboard`, `control`, `privacy`, `process` or `window`.

use std::ffi::{CStr, c_char, c_uint, c_void};
use std::ptr;

/// The version of `malloc_zone_t` this mirror reads and declares, from `<malloc/malloc.h>`:
/// its fields end with `free_definite_size`, present from version 6. A system zone of an older
/// version gets no stand-in.
const MIRRORED_VERSION: c_uint = 6;

/// The stand-ins' name, for the tools that list a process's zones.
const NAME: &CStr = c"oso-stand-in";

/// `malloc_zone_t` from `<malloc/malloc.h>` up to [`MIRRORED_VERSION`]'s fields. Its function
/// pointers are plain, as in every arm64 and x86_64 process; an arm64e build would need the
/// header's pointer authentication, and oso builds none.
#[repr(C)]
struct Zone {
    reserved1: *mut c_void,
    reserved2: *mut c_void,
    size: Option<unsafe extern "C" fn(*mut Zone, *const c_void) -> usize>,
    malloc: Option<unsafe extern "C" fn(*mut Zone, usize) -> *mut c_void>,
    calloc: Option<unsafe extern "C" fn(*mut Zone, usize, usize) -> *mut c_void>,
    valloc: Option<unsafe extern "C" fn(*mut Zone, usize) -> *mut c_void>,
    free: Option<unsafe extern "C" fn(*mut Zone, *mut c_void)>,
    realloc: Option<unsafe extern "C" fn(*mut Zone, *mut c_void, usize) -> *mut c_void>,
    destroy: Option<unsafe extern "C" fn(*mut Zone)>,
    zone_name: *const c_char,
    batch_malloc:
        Option<unsafe extern "C" fn(*mut Zone, usize, *mut *mut c_void, c_uint) -> c_uint>,
    batch_free: Option<unsafe extern "C" fn(*mut Zone, *mut *mut c_void, c_uint)>,
    introspect: *const Introspection,
    version: c_uint,
    /// Present from version 5; may be null.
    memalign: Option<unsafe extern "C" fn(*mut Zone, usize, usize) -> *mut c_void>,
    /// Present from version 6; may be null.
    free_definite_size: Option<unsafe extern "C" fn(*mut Zone, *mut c_void, usize)>,
}

/// `malloc_introspection_t` up to `zone_locked`, all a zone of version 6 is asked for. The
/// reader and recorder `enumerator` takes are function pointers it never calls.
#[repr(C)]
struct Introspection {
    enumerator: unsafe extern "C" fn(
        c_uint,
        *mut c_void,
        c_uint,
        libc::vm_address_t,
        *mut c_void,
        *mut c_void,
    ) -> libc::kern_return_t,
    good_size: unsafe extern "C" fn(*mut Zone, usize) -> usize,
    check: unsafe extern "C" fn(*mut Zone) -> libc::boolean_t,
    print: unsafe extern "C" fn(*mut Zone, libc::boolean_t),
    log: unsafe extern "C" fn(*mut Zone, *mut c_void),
    force_lock: unsafe extern "C" fn(*mut Zone),
    force_unlock: unsafe extern "C" fn(*mut Zone),
    statistics: unsafe extern "C" fn(*mut Zone, *mut libc::malloc_statistics_t),
    zone_locked: unsafe extern "C" fn(*mut Zone) -> libc::boolean_t,
}

/// A stand-in: the zone libmalloc is given, first, so that a pointer to it is a pointer to the
/// whole; the system zone it answers for; and the introspection its zone points to.
#[repr(C)]
struct StandIn {
    zone: Zone,
    system: *mut Zone,
    introspection: Introspection,
}

// In libSystem, which every macOS process links; `libc` binds none of the three functions, and
// binds this process's task port only as deprecated.
unsafe extern "C" {
    fn malloc_zone_register(zone: *mut Zone);
    fn malloc_default_purgeable_zone() -> *mut Zone;
    fn malloc_get_all_zones(
        task: libc::mach_port_t,
        reader: *mut c_void,
        addresses: *mut *mut libc::vm_address_t,
        count: *mut c_uint,
    ) -> libc::kern_return_t;
    static mach_task_self_: libc::mach_port_t;
}

/// What a stand-in's introspection answers: it holds nothing of its own, and its system zone,
/// registered too, answers for itself.
const INTROSPECTION: Introspection = Introspection {
    enumerator: enumerate_nothing,
    good_size,
    check: fine,
    print: ignore_flag,
    log: ignore_address,
    force_lock: ignore,
    force_unlock: ignore,
    statistics: no_statistics,
    zone_locked: unlocked,
};

/// Registers a stand-in for the system's default zone and one for its purgeable zone, before
/// the first library loads: once a process, as none is registered if a zone of the stand-ins'
/// name is. Two first loads at once could each register a pair, which answer alike; oso loads
/// CEF's framework from one thread. A zone whose version is older than [`MIRRORED_VERSION`],
/// or which lacks `size` or `free`, gets none.
pub(super) fn register() {
    let zones = registered();
    if !needs_stand_ins(&zones) {
        return;
    }
    let Some(&default) = zones.first() else {
        return;
    };
    for system in [default, purgeable_zone()] {
        match stand_in_for(system) {
            Some(stand_in) => {
                let stand_in = Box::leak(stand_in);
                stand_in.zone.introspect = &raw const stand_in.introspection;
                // SAFETY: the stand-in is leaked, so it outlives the process's use of it; its
                // fields follow `malloc_zone_t` up to the version it declares, and its functions
                // only forward to a system zone that has the fields they read.
                unsafe { malloc_zone_register(&raw mut stand_in.zone) };
            }
            None if !system.is_null() => {
                log::warn!("a system malloc zone gets no stand-in: its version is unknown");
            }
            None => {}
        }
    }
}

/// The registered zones, the default first, as `malloc` allocates from it. Copied, as the
/// list moves when a zone is registered. Not `malloc_default_zone` nor `malloc_zone_from_ptr`
/// for the default: they give a wrapper that forwards to whichever zone is the default at the
/// time of the call, Chromium's own once it has swapped.
fn registered() -> Vec<*mut Zone> {
    let mut addresses: *mut libc::vm_address_t = ptr::null_mut();
    let mut count: c_uint = 0;
    // SAFETY: this process's own zones, read with no reader, so in place: `addresses` is set to
    // the registered zones' list, which `count` gives the length of; both outlive the call.
    let listed = unsafe {
        malloc_get_all_zones(
            mach_task_self_,
            ptr::null_mut(),
            &raw mut addresses,
            &raw mut count,
        )
    };
    if listed != libc::KERN_SUCCESS || addresses.is_null() {
        return Vec::new();
    }
    // SAFETY: the list holds `count` addresses, each a registered zone, and is read at once.
    let addresses = unsafe { std::slice::from_raw_parts(addresses, count as usize) };
    addresses
        .iter()
        .map(|&address| address as *mut Zone)
        .collect()
}

/// Whether the registered `zones` have no stand-in yet.
fn needs_stand_ins(zones: &[*mut Zone]) -> bool {
    !zones.iter().any(|&zone| is_stand_in(zone))
}

/// Whether the registered `zone` is a stand-in, by its name.
fn is_stand_in(zone: *mut Zone) -> bool {
    // SAFETY: `zone_name` is in every `malloc_zone_t`, before `version`, at the offset the
    // mirror gives it; a zone's name, when it has one, is a NUL-terminated string it keeps.
    unsafe {
        let name = (*zone).zone_name;
        !name.is_null() && CStr::from_ptr(name) == NAME
    }
}

/// The system's purgeable zone, made if there was none: Chromium's initializer makes it too.
fn purgeable_zone() -> *mut Zone {
    // SAFETY: no arguments; it returns the zone, registered, for the life of the process.
    unsafe { malloc_default_purgeable_zone() }
}

/// A stand-in for `system`, if it is a zone this mirror can read.
fn stand_in_for(system: *mut Zone) -> Option<Box<StandIn>> {
    if system.is_null() {
        return None;
    }
    // SAFETY: `version` is in every `malloc_zone_t`, at the offset the mirror gives it; the
    // fields after it are read only once it says they are there.
    let readable = unsafe {
        (*system).version >= MIRRORED_VERSION
            && (*system).size.is_some()
            && (*system).free.is_some()
    };
    readable.then(|| {
        Box::new(StandIn {
            zone: Zone {
                reserved1: ptr::null_mut(),
                reserved2: ptr::null_mut(),
                size: Some(size),
                malloc: Some(malloc),
                calloc: Some(calloc),
                valloc: Some(valloc),
                free: Some(free),
                realloc: Some(realloc),
                destroy: Some(ignore),
                zone_name: NAME.as_ptr(),
                batch_malloc: None,
                batch_free: None,
                // Set once the stand-in is where it stays.
                introspect: ptr::null(),
                version: MIRRORED_VERSION,
                memalign: Some(memalign),
                free_definite_size: Some(free_definite_size),
            },
            system,
            introspection: INTROSPECTION,
        })
    })
}

/// The system zone the stand-in `zone` answers for.
///
/// # Safety
///
/// `zone` is the `zone` field of a [`StandIn`] that [`stand_in_for`] made.
unsafe fn system_of(zone: *mut Zone) -> *mut Zone {
    // SAFETY: `zone` is the first field of a `#[repr(C)]` `StandIn`, so it points to the whole.
    unsafe { (*zone.cast::<StandIn>()).system }
}

/// The size of `block` if the system zone owns it, or 0.
unsafe extern "C" fn size(zone: *mut Zone, block: *const c_void) -> usize {
    // SAFETY: libmalloc calls this with the stand-in it was given; `size` is checked present.
    unsafe {
        let system = system_of(zone);
        (*system).size.map_or(0, |size| size(system, block))
    }
}

/// Frees `block` in the system zone.
unsafe extern "C" fn free(zone: *mut Zone, block: *mut c_void) {
    // SAFETY: as for `size`; `free` is checked present, and libmalloc asks a zone to free only
    // a block its `size` claimed.
    unsafe {
        let system = system_of(zone);
        if let Some(free) = (*system).free {
            free(system, block);
        }
    }
}

/// Frees `block`, of `bytes` bytes, in the system zone.
unsafe extern "C" fn free_definite_size(zone: *mut Zone, block: *mut c_void, bytes: usize) {
    // SAFETY: as for `free`; the system zone's version is at least 6, so the field is there.
    unsafe {
        let system = system_of(zone);
        match (*system).free_definite_size {
            Some(free_definite_size) => free_definite_size(system, block, bytes),
            None => free(zone, block),
        }
    }
}

/// Reallocates `block` in the system zone.
unsafe extern "C" fn realloc(zone: *mut Zone, block: *mut c_void, bytes: usize) -> *mut c_void {
    // SAFETY: as for `size`.
    unsafe {
        let system = system_of(zone);
        (*system)
            .realloc
            .map_or(ptr::null_mut(), |realloc| realloc(system, block, bytes))
    }
}

/// Allocates in the system zone, for a caller that names the stand-in.
unsafe extern "C" fn malloc(zone: *mut Zone, bytes: usize) -> *mut c_void {
    // SAFETY: as for `size`.
    unsafe {
        let system = system_of(zone);
        (*system)
            .malloc
            .map_or(ptr::null_mut(), |malloc| malloc(system, bytes))
    }
}

/// Allocates zeroed in the system zone.
unsafe extern "C" fn calloc(zone: *mut Zone, count: usize, bytes: usize) -> *mut c_void {
    // SAFETY: as for `size`.
    unsafe {
        let system = system_of(zone);
        (*system)
            .calloc
            .map_or(ptr::null_mut(), |calloc| calloc(system, count, bytes))
    }
}

/// Allocates page-aligned in the system zone.
unsafe extern "C" fn valloc(zone: *mut Zone, bytes: usize) -> *mut c_void {
    // SAFETY: as for `size`.
    unsafe {
        let system = system_of(zone);
        (*system)
            .valloc
            .map_or(ptr::null_mut(), |valloc| valloc(system, bytes))
    }
}

/// Allocates aligned in the system zone.
unsafe extern "C" fn memalign(zone: *mut Zone, alignment: usize, bytes: usize) -> *mut c_void {
    // SAFETY: as for `size`; the system zone's version is at least 6, so the field is there.
    unsafe {
        let system = system_of(zone);
        (*system).memalign.map_or(ptr::null_mut(), |memalign| {
            memalign(system, alignment, bytes)
        })
    }
}

/// Holds no block of its own to enumerate.
unsafe extern "C" fn enumerate_nothing(
    _task: c_uint,
    _context: *mut c_void,
    _mask: c_uint,
    _zone: libc::vm_address_t,
    _reader: *mut c_void,
    _recorder: *mut c_void,
) -> libc::kern_return_t {
    libc::KERN_SUCCESS
}

/// Rounds nothing up: allocations go to the system zone, which rounds for itself.
unsafe extern "C" fn good_size(_zone: *mut Zone, bytes: usize) -> usize {
    bytes
}

/// Has nothing to be inconsistent.
unsafe extern "C" fn fine(_zone: *mut Zone) -> libc::boolean_t {
    1
}

/// Holds no lock.
unsafe extern "C" fn unlocked(_zone: *mut Zone) -> libc::boolean_t {
    0
}

/// Has nothing to print.
unsafe extern "C" fn ignore_flag(_zone: *mut Zone, _verbose: libc::boolean_t) {}

/// Logs nothing.
unsafe extern "C" fn ignore_address(_zone: *mut Zone, _address: *mut c_void) {}

/// Has no lock to take or give back, and nothing to destroy.
unsafe extern "C" fn ignore(_zone: *mut Zone) {}

/// Holds no block: all zeros.
unsafe extern "C" fn no_statistics(_zone: *mut Zone, statistics: *mut libc::malloc_statistics_t) {
    // SAFETY: libmalloc passes a statistics record to fill, valid for writes.
    unsafe {
        statistics.write(libc::malloc_statistics_t {
            blocks_in_use: 0,
            size_in_use: 0,
            max_size_in_use: 0,
            size_allocated: 0,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::CStr;

    use super::{
        MIRRORED_VERSION, StandIn, Zone, is_stand_in, needs_stand_ins, purgeable_zone, register,
        registered, stand_in_for,
    };

    /// The system's default zone, the first registered.
    fn default_zone() -> *mut Zone {
        registered()[0]
    }

    #[test]
    fn the_mirror_reads_the_system_zones() {
        for system in [default_zone(), purgeable_zone()] {
            assert!(!system.is_null());
            assert!(!is_stand_in(system));
            // SAFETY: a registered system zone, read through the mirror the module checks.
            let (version, name) = unsafe { ((*system).version, (*system).zone_name) };
            assert!((MIRRORED_VERSION..100).contains(&version), "{version}");
            assert!(!name.is_null());
            // SAFETY: a zone's name is a NUL-terminated string it keeps.
            let name = unsafe { CStr::from_ptr(name) };
            assert!(!name.is_empty());
        }
    }

    #[test]
    fn a_stand_in_answers_for_and_frees_the_system_zones_blocks() {
        let system = default_zone();
        let mut stand_in: Box<StandIn> = stand_in_for(system).expect("a stand-in");
        let zone = &raw mut stand_in.zone;
        for bytes in [16, 600, 20_000, 200_000] {
            // SAFETY: a block of the system zone, measured and freed through the stand-in, once.
            unsafe {
                let block = libc::malloc(bytes);
                let size = (*zone).size.unwrap()(zone, block);
                assert_eq!(size, libc::malloc_size(block));
                assert!(size >= bytes);
                (*zone).free_definite_size.unwrap()(zone, block, size);
            }
        }
        // SAFETY: a block of the system zone, reallocated and freed through the stand-in.
        unsafe {
            let block = libc::malloc(32);
            let grown = (*zone).realloc.unwrap()(zone, block, 4096);
            assert!(libc::malloc_size(grown) >= 4096);
            (*zone).free.unwrap()(zone, grown);
            let local = 0_u8;
            assert_eq!((*zone).size.unwrap()(zone, (&raw const local).cast()), 0);
        }
    }

    #[test]
    fn stand_ins_are_registered_once_a_process() {
        let system = default_zone();
        assert!(needs_stand_ins(&[system]));
        register();
        // Other tests load libraries at the same time, so only what one `register` decides is
        // checked: none is needed once any is there.
        let zones = registered();
        assert!(zones.iter().filter(|&&zone| is_stand_in(zone)).count() >= 2);
        assert!(!needs_stand_ins(&zones));
        assert_eq!(default_zone(), system);
        let kept: Vec<Box<[u8]>> = (0..1000).map(|n| vec![0; n % 300].into()).collect();
        drop(kept);
    }
}
