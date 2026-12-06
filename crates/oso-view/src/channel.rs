//! The messages over a control stream's pair, with their descriptors (ADR 0231): oso holds one
//! end, and the helper the end it inherited as its descriptor 3.
//!
//! Must not depend on: the crate root's wiring; it moves whole messages and checks only their
//! shape, as the messages check what a reply may claim.
//!
//! - A request goes with exactly one descriptor, and a reply with none. A message that comes
//!   with any other number is an error, and what came is closed.
//! - A read takes only the bytes of one message, so nothing of a later one is lost.

use std::io;
use std::os::fd::{BorrowedFd, OwnedFd};

use oso_platform::control::ControlStream;

use crate::message::{self, Reply, Request};

/// One end of the helper's connection.
#[derive(Debug)]
pub struct Channel(ControlStream);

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

fn invalid(error: message::Error) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("not a view message: {error:?}"),
    )
}

#[cfg(test)]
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
