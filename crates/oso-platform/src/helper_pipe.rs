//! The view helper's channel on Windows (ADR 0251): two anonymous pipes, one each way, which
//! carry the same messages as the socket pair on Unix, and handles duplicated into the helper,
//! where Unix sends a descriptor beside a message.
//!
//! Must not depend on: any other module; it only asks the system.
//!
//! - [`pair`] makes the pipes. oso keeps [`Parent`]; the helper's ends go to
//!   `process::spawn_sandboxed`, which makes them its standard input and output.
//! - [`send_file`] duplicates a file oso opened into the helper, with read access alone, and
//!   gives the handle's value there, for the message to carry. oso duplicates at the moment it
//!   sends, so a request replaced in the queue sends nothing.
//! - The helper takes its pipes with [`from_std_streams`], which refuses anything but pipes,
//!   a file with [`take_file`], which refuses anything but a disk file, and the mapping's
//!   section with [`take_section`]. It names nothing and opens nothing.

use std::fs::File;
use std::io::{self, PipeReader, PipeWriter};
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::{
    DuplicateHandle, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_GENERIC_READ, FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// oso's ends: it writes requests to the helper and reads its replies.
#[derive(Debug)]
pub struct Parent {
    pub to_child: PipeWriter,
    pub from_child: PipeReader,
}

/// The helper's ends, which become its standard input and output.
#[derive(Debug)]
pub(crate) struct ChildEnds {
    pub(crate) stdin: PipeReader,
    pub(crate) stdout: PipeWriter,
}

/// Two pipes, one each way. No end is inheritable: the spawn marks the helper's so only for
/// as long as it starts the helper.
pub(crate) fn pair() -> io::Result<(Parent, ChildEnds)> {
    let (stdin, to_child) = io::pipe()?;
    let (from_child, stdout) = io::pipe()?;
    Ok((
        Parent {
            to_child,
            from_child,
        },
        ChildEnds { stdin, stdout },
    ))
}

/// Makes `handle` inheritable, or not: only the handles a spawn lists reach the child.
pub(crate) fn set_inheritable(handle: BorrowedHandle<'_>, inheritable: bool) -> io::Result<()> {
    let flags = if inheritable { HANDLE_FLAG_INHERIT } else { 0 };
    // SAFETY: `handle` is open for as long as it is borrowed; the call changes one flag of it.
    if unsafe { SetHandleInformation(handle.as_raw_handle(), HANDLE_FLAG_INHERIT, flags) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Duplicates `handle` into `process` with `access` and nothing more, and gives the value of
/// the new handle there. It means nothing in this process; the other one owns it.
pub(crate) fn duplicate(
    process: BorrowedHandle<'_>,
    handle: BorrowedHandle<'_>,
    access: u32,
) -> io::Result<u64> {
    let mut theirs: HANDLE = std::ptr::null_mut();
    // SAFETY: both handles are open for as long as they are borrowed, the current process's
    // pseudo handle is always valid, and `theirs` is a local the call writes. No option is
    // given, so the access is exactly `access`, and the new handle is not inheritable.
    let done = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle.as_raw_handle(),
            process.as_raw_handle(),
            &raw mut theirs,
            access,
            0,
            0,
        )
    };
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(theirs as usize as u64)
}

/// Duplicates `file` into the helper `process` with read access alone, and gives the value of
/// the handle there, for the request's message.
///
/// # Errors
///
/// If the system refused, as when the helper has ended.
pub fn send_file(process: BorrowedHandle<'_>, file: &File) -> io::Result<u64> {
    duplicate(process, file.as_handle(), FILE_GENERIC_READ)
}

/// The helper's pipes: its standard input and output, each checked to be a pipe.
///
/// # Errors
///
/// If either is not a pipe, as when the helper was started by hand.
pub fn from_std_streams() -> io::Result<(PipeReader, PipeWriter)> {
    let stdin = io::stdin().as_handle().try_clone_to_owned()?;
    let stdout = io::stdout().as_handle().try_clone_to_owned()?;
    for stream in [&stdin, &stdout] {
        if file_type(stream.as_handle()) != FILE_TYPE_PIPE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the helper's standard streams must be pipes",
            ));
        }
    }
    Ok((PipeReader::from(stdin), PipeWriter::from(stdout)))
}

/// The file whose handle's value a request carries, which oso duplicated here.
///
/// # Errors
///
/// If `value` is not a disk file's handle in this process. It is then left alone.
///
/// # Safety
///
/// If `value` is a disk file's handle, it must be one oso duplicated into this process for the
/// caller and nothing else owns: the returned file closes it.
pub unsafe fn take_file(value: u64) -> io::Result<File> {
    let raw = usize::try_from(value).map_err(|_| io::ErrorKind::InvalidInput)? as HANDLE;
    // SAFETY: `GetFileType` only reads which kind of object a handle value names, and fails
    // for a value that names none.
    let kind = unsafe { GetFileType(raw) };
    if kind != FILE_TYPE_DISK {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a request's handle must be a disk file's",
        ));
    }
    // SAFETY: `raw` names a disk file, which by the caller's promise oso duplicated here and
    // nothing else owns.
    Ok(File::from(unsafe { OwnedHandle::from_raw_handle(raw) }))
}

/// The section whose handle's value the first message carries, which oso duplicated here with
/// [`crate::shared_map::SharedMap::send_to`]. Nothing tells a section's handle from another's
/// but mapping it, which `SharedMapWriter::open` does.
///
/// # Errors
///
/// If `value` is no handle's, or a pseudo handle's, such as this process's own. It is then
/// left alone.
///
/// # Safety
///
/// If `value` is a handle's, it must be one oso duplicated into this process for the caller
/// and nothing else owns: the returned handle closes it.
pub unsafe fn take_section(value: u64) -> io::Result<OwnedHandle> {
    let raw = usize::try_from(value).map_err(|_| io::ErrorKind::InvalidInput)?;
    // A pseudo handle is negative, and the null one names nothing.
    if raw == 0 || raw.cast_signed() < 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a section's handle must be a real one",
        ));
    }
    // SAFETY: by the caller's promise, oso duplicated `raw` here and nothing else owns it.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw as HANDLE) })
}

/// Which kind of object `handle` is.
fn file_type(handle: BorrowedHandle<'_>) -> u32 {
    // SAFETY: `handle` is open for as long as it is borrowed; the call only reads its kind.
    unsafe { GetFileType(handle.as_raw_handle()) }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::os::windows::io::AsHandle;

    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    use super::{pair, send_file, take_file};

    #[test]
    fn the_pipes_carry_bytes_each_way() {
        let (mut parent, mut child) = pair().unwrap();
        parent.to_child.write_all(b"ask").unwrap();
        let mut asked = [0; 3];
        child.stdin.read_exact(&mut asked).unwrap();
        child.stdout.write_all(b"answer").unwrap();
        drop(child);
        let mut answer = String::new();
        parent.from_child.read_to_string(&mut answer).unwrap();
        assert_eq!((&asked, answer.as_str()), (b"ask", "answer"));
    }

    #[test]
    fn a_file_sent_reads_and_a_pipe_is_not_taken_for_one() {
        let path = std::env::temp_dir().join(format!("oso-helper-pipe-{}", std::process::id()));
        std::fs::write(&path, b"sent").unwrap();
        let file = std::fs::File::open(&path).unwrap();
        // SAFETY: the current process's pseudo handle is always valid and is not closed.
        let this = unsafe { std::os::windows::io::BorrowedHandle::borrow_raw(GetCurrentProcess()) };
        let value = send_file(this, &file).unwrap();
        // SAFETY: `value` was just duplicated into this process for this test alone.
        let mut taken = unsafe { take_file(value) }.unwrap();
        let mut read = String::new();
        taken.read_to_string(&mut read).unwrap();
        assert_eq!(read, "sent");
        let (parent, _child) = pair().unwrap();
        let pipe = parent.from_child.as_handle();
        let value = pipe.try_clone_to_owned().unwrap();
        let raw = std::os::windows::io::IntoRawHandle::into_raw_handle(value) as usize as u64;
        // SAFETY: a pipe's handle is refused before anything owns it.
        assert!(unsafe { take_file(raw) }.is_err());
        // SAFETY: `raw` is the clone above, owned by nothing since `take_file` refused it.
        drop(unsafe {
            <std::os::windows::io::OwnedHandle as std::os::windows::io::FromRawHandle>::from_raw_handle(raw as usize as _)
        });
        let _ = std::fs::remove_file(&path);
    }
}
