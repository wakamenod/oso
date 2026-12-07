//! The view helper's AppContainer (ADR 0251): its profile, made once per user, and the one ACE
//! that lets it read and run the executable it starts.
//!
//! Must not depend on: anything but the system's calls.
//!
//! - [`profile`] makes the profile `oso.view-helper` the first time, or names the one made
//!   before, and gives its SID. It holds the mutex [`LOCK`] meanwhile: starts on two threads, or
//!   in two oso processes, that make it at once fail (`E_UNEXPECTED`, `ERROR_BAD_ENVIRONMENT`)
//!   or find it not yet whole, and the process then cannot start in it. It has no capability: no network, and nothing of the person's.
//!   Windows keeps the profile, a registry key and a folder under `%LOCALAPPDATA%\Packages`,
//!   until it is deleted.
//! - [`grant`] adds one allow ACE for that SID, read and execute, to the executable's own
//!   DACL, once: an AppContainer can open only what grants it, its own image too. It is never
//!   removed and changes nothing else: no other ACE, and no directory's.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;

use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HLOCAL, LocalFree, WAIT_ABANDONED, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW, NO_MULTIPLE_TRUSTEE, SE_FILE_OBJECT,
    SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_UNKNOWN, TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
    DACL_SECURITY_INFORMATION, EqualSid, FreeSid, GetAce, GetAclInformation, INHERIT_ONLY_ACE,
    NO_INHERITANCE, PSECURITY_DESCRIPTOR, PSID,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_GENERIC_EXECUTE, FILE_GENERIC_READ};
use windows_sys::Win32::System::SystemServices::ACCESS_ALLOWED_ACE_TYPE;
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

use super::wide;

/// The profile's name, which its SID is derived from.
pub(super) const NAME: &str = "oso.view-helper";

/// The mutex held while the profile is made, in the person's session. Another program of
/// theirs could hold it too; a start then fails after [`LOCK_WAIT_MS`], as it could anyway.
const LOCK: &str = r"Local\oso.view-helper.profile";

/// How long a start waits for another making the profile, in milliseconds.
const LOCK_WAIT_MS: u32 = 10_000;

/// What the ACE allows: reading and running the file, nothing more.
const READ_AND_RUN: u32 = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;

/// `HRESULT_FROM_WIN32(ERROR_ALREADY_EXISTS)`: the profile was made before.
const ALREADY_EXISTS: i32 = (0x8007_0000 | ERROR_ALREADY_EXISTS) as i32;

/// An AppContainer's SID, freed when dropped.
#[derive(Debug)]
pub(super) struct Sid(PSID);

impl Sid {
    pub(super) fn as_ptr(&self) -> PSID {
        self.0
    }
}

impl Drop for Sid {
    fn drop(&mut self) {
        // SAFETY: the SID came from `CreateAppContainerProfile` or
        // `DeriveAppContainerSidFromAppContainerName`, whose SIDs `FreeSid` frees, once, here.
        unsafe { FreeSid(self.0) };
    }
}

/// Memory the system allocated for a result, freed with `LocalFree` when dropped.
struct Local(HLOCAL);

impl Drop for Local {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the system allocated it for this caller with `LocalAlloc`, and it is
            // freed once, here, after every pointer into it is gone.
            unsafe { LocalFree(self.0) };
        }
    }
}

/// [`LOCK`], held until dropped, on the thread that took it.
struct Held(OwnedHandle);

impl Held {
    fn take() -> io::Result<Self> {
        let name = wide(LOCK.as_ref())?;
        // SAFETY: default security, so the handle is not inheritable; not owned at first; and a
        // NUL-terminated name that outlives the call, which returns a new handle or null.
        let raw = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `CreateMutexW` just made `raw` for this caller, owned by nothing else.
        let mutex = unsafe { OwnedHandle::from_raw_handle(raw) };
        // SAFETY: the handle is open.
        match unsafe { WaitForSingleObject(mutex.as_raw_handle(), LOCK_WAIT_MS) } {
            // A holder that ended without letting it go left it to this one.
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self(mutex)),
            WAIT_TIMEOUT => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("another process held the mutex {LOCK} for {LOCK_WAIT_MS} ms"),
            )),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: this thread holds the mutex, which it took in `take`.
        unsafe { ReleaseMutex(self.0.as_raw_handle()) };
    }
}

/// The SID of the profile [`NAME`], made now if it was not made before, one start at a time.
pub(super) fn profile() -> io::Result<Sid> {
    let _held = Held::take()?;
    let name = wide(NAME.as_ref())?;
    let display = wide("oso view helper".as_ref())?;
    let description = wide("Decodes pictures for oso, in a sandbox".as_ref())?;
    let mut sid: PSID = std::ptr::null_mut();
    // SAFETY: the strings are NUL-terminated and outlive the call, no capability is given, and
    // `sid` is a local the call sets to a SID it allocated.
    let made = unsafe {
        CreateAppContainerProfile(
            name.as_ptr(),
            display.as_ptr(),
            description.as_ptr(),
            std::ptr::null(),
            0,
            &raw mut sid,
        )
    };
    if made >= 0 {
        return Ok(Sid(sid));
    }
    if made != ALREADY_EXISTS {
        return Err(io::Error::from_raw_os_error(made));
    }
    // SAFETY: as above.
    let derived = unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &raw mut sid) };
    if derived < 0 {
        return Err(io::Error::from_raw_os_error(derived));
    }
    Ok(Sid(sid))
}

/// Lets `sid` read and run the file at `path`, unless its DACL already does.
pub(super) fn grant(path: &Path, sid: &Sid) -> io::Result<()> {
    let path = wide(path.as_os_str())?;
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `path` is NUL-terminated and outlives the call; `dacl` and `descriptor` are
    // locals the call sets, the first pointing into the second, which `Local` frees.
    let error = unsafe {
        GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut dacl,
            std::ptr::null_mut(),
            &raw mut descriptor,
        )
    };
    if error != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    let _descriptor = Local(descriptor);
    // A file with no DACL lets everyone in already.
    if dacl.is_null() || grants(dacl, sid)? {
        return Ok(());
    }
    let access = EXPLICIT_ACCESS_W {
        grfAccessPermissions: READ_AND_RUN,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: NO_INHERITANCE,
        Trustee: TRUSTEE_W {
            pMultipleTrustee: std::ptr::null_mut(),
            MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_UNKNOWN,
            ptstrName: sid.as_ptr().cast(),
        },
    };
    let mut new: *mut ACL = std::ptr::null_mut();
    // SAFETY: `access` names `sid`, which outlives the call, `dacl` is the file's current DACL,
    // and `new` is a local the call sets to an ACL it allocated, which `Local` frees.
    let error = unsafe { SetEntriesInAclW(1, &raw const access, dacl, &raw mut new) };
    if error != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    let _new = Local(new.cast());
    // SAFETY: `path` is NUL-terminated, and `new` a valid ACL; only the DACL is set.
    let error = unsafe {
        SetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            new,
            std::ptr::null(),
        )
    };
    if error != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    log::info!("let the view helper's AppContainer read and run its executable");
    Ok(())
}

/// Whether `dacl` has an allow ACE of its own for `sid` with at least [`READ_AND_RUN`].
fn grants(dacl: *const ACL, sid: &Sid) -> io::Result<bool> {
    // SAFETY: a structure of plain integers, for which zero is a valid value.
    let mut info: ACL_SIZE_INFORMATION = unsafe { std::mem::zeroed() };
    let size = u32::try_from(size_of::<ACL_SIZE_INFORMATION>())
        .map_err(|_| io::ErrorKind::InvalidInput)?;
    // SAFETY: `dacl` is a valid ACL for as long as its descriptor lives, and the call writes
    // `size` bytes into `info`.
    if unsafe { GetAclInformation(dacl, (&raw mut info).cast(), size, AclSizeInformation) } == 0 {
        return Err(io::Error::last_os_error());
    }
    for index in 0..info.AceCount {
        let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
        // SAFETY: `index` is below the ACL's count, and `ace` a local the call points into it.
        if unsafe { GetAce(dacl, index, &raw mut ace) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: every ACE starts with its header, inside the ACL.
        let header = unsafe { ace.cast::<ACE_HEADER>().read_unaligned() };
        if u32::from(header.AceType) != ACCESS_ALLOWED_ACE_TYPE
            || u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0
        {
            continue;
        }
        let allowed = ace.cast::<ACCESS_ALLOWED_ACE>();
        // SAFETY: an allow ACE is an `ACCESS_ALLOWED_ACE`, whose SID starts at `SidStart`.
        let (mask, theirs) = unsafe {
            (
                (&raw const (*allowed).Mask).read_unaligned(),
                (&raw const (*allowed).SidStart).cast_mut().cast(),
            )
        };
        // SAFETY: both are valid SIDs for the length of the call.
        if mask & READ_AND_RUN == READ_AND_RUN && unsafe { EqualSid(theirs, sid.as_ptr()) } != 0 {
            return Ok(true);
        }
    }
    Ok(false)
}
