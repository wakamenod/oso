//! The messages between oso and the helper, with the file or mapping each request brings
//! (ADR 0231, ADR 0251).
//!
//! Must not depend on: the crate root's wiring; it moves whole messages and checks only their
//! shape, as the messages check what a reply may claim.
//!
//! - On Unix they go over a control stream's pair: oso holds one end, and the helper the end
//!   it inherited as its descriptor 3. A request goes with exactly one descriptor, and a reply
//!   with none. A message that comes with any other number is an error, and what came is
//!   closed.
//! - On Windows they go over two pipes, the helper's standard input and output. oso
//!   duplicates a request's file or section into the helper just before it sends, and the
//!   request's bytes are followed by the value of that handle there, eight bytes, little
//!   endian; a reply by nothing. The helper takes the handle as the request's kind says: a
//!   section for the first, a disk file, checked, for any other. The messages are the same,
//!   so the protocol's version is too.
//! - A read takes only the bytes of one message, so nothing of a later one is lost.

use std::io;
#[cfg(unix)]
use std::os::fd::{BorrowedFd, OwnedFd};
#[cfg(windows)]
use std::os::windows::io::OwnedHandle;

#[cfg(unix)]
use oso_platform::control::ControlStream;

use crate::message::{self, Reply, Request};

/// One end of the helper's connection.
#[cfg(unix)]
#[derive(Debug)]
pub struct Channel(ControlStream);

#[cfg(unix)]
impl Channel {
    /// The channel over `stream`: one end of [`ControlStream::pair`], or the end the helper
    /// took with [`ControlStream::inherited`].
    pub fn new(stream: ControlStream) -> Self {
        Self(stream)
    }

    /// The stream under it, for its timeouts and to shut it down.
    pub fn stream(&self) -> &ControlStream {
        &self.0
    }

    /// Sends `request` with its descriptor: the mapping or the file.
    pub fn send_request(&self, request: &Request, fd: BorrowedFd<'_>) -> io::Result<()> {
        self.0.send_with_fds(&request.encode(), &[fd])
    }

    /// Sends `reply`.
    pub fn send_reply(&self, reply: &Reply) -> io::Result<()> {
        self.0.send_with_fds(&reply.encode(), &[])
    }

    /// The next request and the one descriptor that came with it.
    pub fn receive_request(&self) -> io::Result<(Request, OwnedFd)> {
        let (body, mut fds) = self.receive()?;
        let request = Request::decode(&body).map_err(invalid)?;
        match (fds.pop(), fds.is_empty()) {
            (Some(fd), true) => Ok((request, fd)),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a request needs exactly one descriptor",
            )),
        }
    }

    /// The next reply, which brings no descriptor.
    pub fn receive_reply(&self) -> io::Result<Reply> {
        let (body, fds) = self.receive()?;
        if !fds.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a reply brings no descriptor",
            ));
        }
        Reply::decode(&body).map_err(invalid)
    }

    /// The body of the next message, and every descriptor that came with its bytes.
    fn receive(&self) -> io::Result<(Vec<u8>, Vec<OwnedFd>)> {
        let mut fds = Vec::new();
        let mut head = [0u8; 4];
        self.fill(&mut head, &mut fds)?;
        let len = message::body_len(head).map_err(invalid)?;
        let mut body = vec![0u8; len];
        self.fill(&mut body, &mut fds)?;
        Ok((body, fds))
    }

    /// Fills `buf` exactly, adding what descriptors come to `fds`.
    fn fill(&self, buf: &mut [u8], fds: &mut Vec<OwnedFd>) -> io::Result<()> {
        let mut filled = 0;
        while filled < buf.len() {
            match self.0.recv_with_fds(&mut buf[filled..], fds) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(read) => filled += read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

/// One end of the helper's connection: the pipe it reads from, and the one it writes to.
#[cfg(windows)]
#[derive(Debug)]
pub struct Channel {
    reader: io::PipeReader,
    writer: io::PipeWriter,
}

#[cfg(windows)]
impl Channel {
    /// The channel over `reader` and `writer`: oso's ends of the helper's pipes, or the
    /// helper's own, from `oso_platform::helper_pipe::from_std_streams`.
    pub fn new(reader: io::PipeReader, writer: io::PipeWriter) -> Self {
        Self { reader, writer }
    }

    /// Another channel over the same pipes, for a thread that reads while this one writes.
    ///
    /// # Errors
    ///
    /// If the system could not duplicate the pipes' handles.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            reader: self.reader.try_clone()?,
            writer: self.writer.try_clone()?,
        })
    }

    /// Sends `request`, followed by `handle`: the value in the helper of the file or section
    /// duplicated there for it, with `oso_platform::helper_pipe::send_file` or
    /// `SharedMap::send_to`, just before.
    ///
    /// # Errors
    ///
    /// If the pipe is broken, as when the helper has ended.
    pub fn send_request(&self, request: &Request, handle: u64) -> io::Result<()> {
        let mut bytes = request.encode();
        bytes.extend_from_slice(&handle.to_le_bytes());
        io::Write::write_all(&mut &self.writer, &bytes)
    }

    /// Sends `reply`.
    ///
    /// # Errors
    ///
    /// If the pipe is broken, as when oso has closed it.
    pub fn send_reply(&self, reply: &Reply) -> io::Result<()> {
        io::Write::write_all(&mut &self.writer, &reply.encode())
    }

    /// The next request and the handle that came with it: the section for the first message,
    /// a disk file for any other.
    ///
    /// # Errors
    ///
    /// If the pipe broke or closed, the bytes are no request, or the handle is not of the kind
    /// the request needs; a handle refused is left alone.
    pub fn receive_request(&self) -> io::Result<(Request, OwnedHandle)> {
        let body = self.receive()?;
        let request = Request::decode(&body).map_err(invalid)?;
        let mut value = [0u8; 8];
        self.fill(&mut value)?;
        let value = u64::from_le_bytes(value);
        let hello = matches!(request, Request::Hello { .. });
        // SAFETY: oso duplicated `value` into this process for this request alone, just before
        // it sent it, and each value is read once, here, so nothing else owns it.
        let handle = unsafe {
            if hello {
                oso_platform::helper_pipe::take_section(value)
            } else {
                oso_platform::helper_pipe::take_file(value).map(OwnedHandle::from)
            }
        }?;
        Ok((request, handle))
    }

    /// The next reply, which brings no handle.
    ///
    /// # Errors
    ///
    /// If the pipe broke or closed, or the bytes are no reply.
    pub fn receive_reply(&self) -> io::Result<Reply> {
        Reply::decode(&self.receive()?).map_err(invalid)
    }

    /// The body of the next message.
    fn receive(&self) -> io::Result<Vec<u8>> {
        let mut head = [0u8; 4];
        self.fill(&mut head)?;
        let len = message::body_len(head).map_err(invalid)?;
        let mut body = vec![0u8; len];
        self.fill(&mut body)?;
        Ok(body)
    }

    /// Fills `buf` exactly.
    fn fill(&self, buf: &mut [u8]) -> io::Result<()> {
        io::Read::read_exact(&mut &self.reader, buf)
    }
}

fn invalid(error: message::Error) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("not a view message: {error:?}"),
    )
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::{Read, Write};
    use std::os::fd::AsFd;

    use oso_platform::control::ControlStream;

    use super::Channel;
    use crate::message::{Reply, Request};

    fn pair() -> (Channel, Channel) {
        let (a, b) = ControlStream::pair().unwrap();
        (Channel::new(a), Channel::new(b))
    }

    #[test]
    fn a_request_brings_its_file_and_a_reply_comes_back() {
        let (oso, helper) = pair();
        let (mut reader, mut writer) = std::io::pipe().unwrap();
        let request = Request::Probe { id: 7 };
        oso.send_request(&request, writer.as_fd()).unwrap();
        let (got, fd) = helper.receive_request().unwrap();
        assert_eq!(got, request);
        // The descriptor that came reaches the same pipe.
        std::fs::File::from(fd).write_all(b"x").unwrap();
        writer.write_all(b"y").unwrap();
        drop(writer);
        let mut text = String::new();
        reader.read_to_string(&mut text).unwrap();
        assert_eq!(text, "xy");
        helper.send_reply(&Reply::Failed { id: 7 }).unwrap();
        assert_eq!(oso.receive_reply().unwrap(), Reply::Failed { id: 7 });
    }

    #[test]
    fn a_request_without_a_descriptor_and_a_reply_with_one_are_refused() {
        let (oso, helper) = pair();
        oso.stream()
            .send_with_fds(&Request::Probe { id: 1 }.encode(), &[])
            .unwrap();
        assert!(helper.receive_request().is_err());
        let (_reader, writer) = std::io::pipe().unwrap();
        helper
            .stream()
            .send_with_fds(&Reply::Ready.encode(), &[writer.as_fd()])
            .unwrap();
        assert!(oso.receive_reply().is_err());
    }

    #[test]
    fn a_closed_end_or_a_bad_length_is_an_error_not_a_wait() {
        let (oso, helper) = pair();
        let mut raw = oso.stream().try_clone().unwrap();
        raw.write_all(&u32::MAX.to_le_bytes()).unwrap();
        assert!(helper.receive_reply().is_err());
        drop((oso, raw));
        assert!(helper.receive_reply().is_err());
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::io::{Read, Write};
    use std::os::windows::io::{AsHandle, BorrowedHandle};

    use oso_platform::helper_pipe::send_file;
    use oso_platform::shared_map::{SharedMap, SharedMapWriter};

    use super::Channel;
    use crate::message::{PROTOCOL_VERSION, Reply, Request};

    /// oso's end and the helper's, over two pipes.
    fn pair() -> (Channel, Channel) {
        let (helper_reads, oso_writes) = std::io::pipe().unwrap();
        let (oso_reads, helper_writes) = std::io::pipe().unwrap();
        (
            Channel::new(oso_reads, oso_writes),
            Channel::new(helper_reads, helper_writes),
        )
    }

    /// This process, which stands in for the helper.
    fn this() -> BorrowedHandle<'static> {
        // SAFETY: -1 is the current process's pseudo handle, as `GetCurrentProcess` gives it,
        // always valid and never closed.
        unsafe { BorrowedHandle::borrow_raw(-1_isize as _) }
    }

    #[test]
    fn a_request_brings_its_file_the_hello_its_section_and_a_reply_comes_back() {
        let (oso, helper) = pair();
        let map = SharedMap::create(4096).unwrap();
        let hello = Request::Hello {
            version: PROTOCOL_VERSION,
            map_len: 4096,
        };
        oso.send_request(&hello, map.send_to(this()).unwrap())
            .unwrap();
        let (got, section) = helper.receive_request().unwrap();
        assert_eq!(got, hello);
        let mut writer = SharedMapWriter::open(section, 4096).unwrap();
        writer.bytes_mut()[0] = 7;
        let mut copied = Vec::new();
        map.copy_out(0, 1, &mut copied).unwrap();
        assert_eq!(copied, [7]);
        let path = std::env::temp_dir().join(format!("oso-view-channel-{}", std::process::id()));
        std::fs::write(&path, b"picture").unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let request = Request::Probe { id: 7 };
        oso.send_request(&request, send_file(this(), &file).unwrap())
            .unwrap();
        let (got, handle) = helper.receive_request().unwrap();
        assert_eq!(got, request);
        let mut text = String::new();
        std::fs::File::from(handle)
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "picture");
        let _ = std::fs::remove_file(&path);
        helper.send_reply(&Reply::Failed { id: 7 }).unwrap();
        assert_eq!(oso.receive_reply().unwrap(), Reply::Failed { id: 7 });
    }

    #[test]
    fn a_pipe_for_a_file_and_a_closed_end_are_errors_not_waits() {
        let (oso, helper) = pair();
        let (reader, _writer) = std::io::pipe().unwrap();
        let pipe = reader.as_handle().try_clone_to_owned().unwrap();
        let value = std::os::windows::io::IntoRawHandle::into_raw_handle(pipe) as usize as u64;
        oso.send_request(&Request::Probe { id: 1 }, value).unwrap();
        assert!(helper.receive_request().is_err());
        // SAFETY: `value` is the clone above, which the refusal left to its owner, this test.
        drop(unsafe {
            <std::os::windows::io::OwnedHandle as std::os::windows::io::FromRawHandle>::from_raw_handle(
                value as usize as _,
            )
        });
        let extra = oso.writer.try_clone().unwrap();
        (&extra).write_all(&u32::MAX.to_le_bytes()).unwrap();
        assert!(helper.receive_reply().is_err());
        drop((oso, extra));
        assert!(helper.receive_reply().is_err());
    }
}
