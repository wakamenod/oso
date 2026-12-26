//! The helper as oso starts it (ADR 0231): on Unix, a child with one end of a control stream's
//! pair at its descriptor 3. Without that channel, or without its sandbox, it stops before
//! reading any request; on macOS, and on Linux on x86_64 and aarch64 (ADR 0251), it answers
//! requests inside the sandbox until oso closes the channel. The PDF role's are in `pdf`
//! (step 5), macOS's, and Windows' in `windows`, where oso starts it in its sandbox (ADR 0251).
//!
//! Must not depend on: anything but the crates' public items.

#[cfg(unix)]
use std::os::fd::{AsFd, BorrowedFd};

#[cfg(unix)]
use oso_platform::process::{Child, Executable, PassedFd, Sink, Source, Spawn, spawn};

/// Exit codes `serve` gives.
#[cfg(unix)]
const NO_CHANNEL: i32 = 2;

// Under `helper/`, not beside this file, where Cargo would take it for a test of its own.
#[cfg(target_os = "macos")]
#[path = "helper/pdf.rs"]
mod pdf;
#[cfg(windows)]
#[path = "helper/windows.rs"]
mod windows;

/// Starts the helper, with `channel` as its descriptor 3 if given.
#[cfg(unix)]
fn start(channel: Option<BorrowedFd<'_>>) -> Child {
    start_as(&[], channel)
}

/// Starts the helper with `args`, with `channel` as its descriptor 3 if given.
#[cfg(unix)]
fn start_as(args: &[std::ffi::OsString], channel: Option<BorrowedFd<'_>>) -> Child {
    let helper = Executable::absolute(env!("CARGO_BIN_EXE_oso-view-helper")).unwrap();
    spawn(&Spawn {
        executable: &helper,
        args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: channel.map(PassedFd::new),
        args_logged: true,
    })
    .unwrap()
}

#[cfg(unix)]
#[test]
fn without_a_socket_at_descriptor_3_it_stops_at_once() {
    let mut child = start(None);
    assert_eq!(
        child.wait().unwrap().code(),
        Some(NO_CHANNEL),
        "nothing open there"
    );
    let (_reader, writer) = std::io::pipe().unwrap();
    let mut child = start(Some(writer.as_fd()));
    assert_eq!(child.wait().unwrap().code(), Some(NO_CHANNEL), "a pipe");
}

/// Where oso has no sandbox, the helper decodes nothing.
#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )
    ))
))]
#[test]
fn without_a_sandbox_it_stops_before_any_request() {
    use oso_platform::control::ControlStream;
    let (_ours, theirs) = ControlStream::pair().unwrap();
    let mut child = start(Some(theirs.as_fd()));
    drop(theirs);
    assert_eq!(child.wait().unwrap().code(), Some(3));
}

#[cfg(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
pub(crate) mod in_its_sandbox {
    use std::io::Cursor;
    use std::os::fd::{AsFd, OwnedFd};
    use std::time::Duration;

    use image::{ImageFormat, Rgba, RgbaImage};
    use oso_platform::control::ControlStream;
    use oso_platform::process::Child;
    use oso_platform::shared_map::SharedMap;
    use oso_view::channel::Channel;
    use oso_view::limits::MAP_LEN;
    use oso_view::message::{Format, PROTOCOL_VERSION, Reply, Request};

    use super::start;

    /// How long a helper may take. macOS checks a newly built one at its first run, one new file
    /// after another for the whole Mac, so while other suites run its start can take longer than
    /// the 5 s oso gives it (`REQUEST_TIME`), which is not what these tests are about.
    pub(super) const PATIENCE: Duration = Duration::from_secs(60);

    /// The helper started and greeted with a mapping, which it answered.
    pub(super) fn ready() -> (Child, Channel, SharedMap) {
        ready_as(&[])
    }

    /// The helper started with `args` and greeted with a mapping, which it answered.
    pub(super) fn ready_as(args: &[std::ffi::OsString]) -> (Child, Channel, SharedMap) {
        let (ours, theirs) = ControlStream::pair().unwrap();
        let child = super::start_as(args, Some(theirs.as_fd()));
        drop(theirs);
        ours.set_read_timeout(Some(PATIENCE)).unwrap();
        let channel = Channel::new(ours);
        let map = SharedMap::create(MAP_LEN).unwrap();
        let hello = Request::Hello {
            version: PROTOCOL_VERSION,
            map_len: u32::try_from(MAP_LEN).unwrap(),
        };
        channel.send_request(&hello, map.as_fd()).unwrap();
        assert_eq!(channel.receive_reply().unwrap(), Reply::Ready);
        (child, channel, map)
    }

    /// A read-only descriptor of an unlinked file holding `bytes`.
    pub(super) fn file(bytes: &[u8]) -> OwnedFd {
        let mut name = [0u8; 8];
        oso_platform::random::fill(&mut name).unwrap();
        let name: String = name.iter().map(|byte| format!("{byte:02x}")).collect();
        let path = std::env::temp_dir().join(format!("oso-view-helper-{name}"));
        std::fs::write(&path, bytes).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        file.into()
    }

    #[test]
    fn it_answers_requests_until_the_channel_closes() {
        let (mut child, channel, map) = ready();
        let image = RgbaImage::from_pixel(3, 2, Rgba([10, 20, 30, 255]));
        let mut png = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        let png = file(&png);
        channel
            .send_request(&Request::Probe { id: 1 }, png.as_fd())
            .unwrap();
        assert_eq!(
            channel.receive_reply().unwrap(),
            Reply::Info {
                id: 1,
                format: Format::Png,
                width: 3,
                height: 2,
                frames: 1,
                orientation: 1,
            }
        );
        let decode = Request::Decode {
            id: 2,
            max_width: 100,
            max_height: 100,
            frame: 0,
        };
        channel.send_request(&decode, png.as_fd()).unwrap();
        let reply = channel.receive_reply().unwrap();
        assert!(
            matches!(
                reply,
                Reply::Pixels {
                    id: 2,
                    width: 3,
                    height: 2,
                    ..
                }
            ),
            "{reply:?}"
        );
        let mut pixels = Vec::new();
        map.copy_out(0, 3 * 2 * 4, &mut pixels).unwrap();
        assert!(pixels.chunks(4).all(|pixel| pixel == [10, 20, 30, 255]));
        drop(channel);
        assert_eq!(child.wait().unwrap().code(), Some(0));
    }

    /// As oso drives it: through the client's thread, which starts the helper at the first
    /// request and copies the pixels out.
    #[test]
    fn the_client_gets_a_picture_s_size_and_pixels() {
        use oso_platform::process::Executable;
        use oso_view::client::{Answer, Ask, Bounds, Job, Viewer};

        let helper = Executable::absolute(env!("CARGO_BIN_EXE_oso-view-helper")).unwrap();
        let (sender, woken) = std::sync::mpsc::channel();
        let wake = Box::new(move || {
            let _ = sender.send(());
        });
        let bounds = Bounds {
            time: PATIENCE,
            ..Bounds::default()
        };
        let viewer = Viewer::start(helper, Vec::new(), bounds, wake).unwrap();
        let image = RgbaImage::from_pixel(3, 2, Rgba([10, 20, 30, 255]));
        let mut png = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        let next = || {
            woken.recv_timeout(2 * PATIENCE).unwrap();
            viewer.take().pop().unwrap()
        };
        viewer.ask(Job {
            slot: 7,
            file: file(&png).into(),
            ask: Ask::Probe,
        });
        let info = Answer::Info {
            format: Format::Png,
            width: 3,
            height: 2,
            frames: 1,
            orientation: 1,
        };
        assert_eq!(next(), (7, info));
        viewer.ask(Job {
            slot: 7,
            file: file(&png).into(),
            ask: Ask::Decode {
                max_width: 100,
                max_height: 100,
                frame: 0,
            },
        });
        let (slot, answer) = next();
        assert_eq!(slot, 7);
        let Answer::Pixels {
            width: 3,
            height: 2,
            frame: 0,
            rgba,
            ..
        } = answer
        else {
            panic!("{answer:?}");
        };
        assert!(rgba.chunks(4).all(|pixel| pixel == [10, 20, 30, 255]));
    }

    /// An oso of another build, as after an install beside a running oso, gets no answer.
    #[test]
    fn another_version_of_the_protocol_stops_it_before_it_is_ready() {
        let (ours, theirs) = ControlStream::pair().unwrap();
        let mut child = start(Some(theirs.as_fd()));
        drop(theirs);
        let channel = Channel::new(ours);
        let map = SharedMap::create(MAP_LEN).unwrap();
        let hello = Request::Hello {
            version: PROTOCOL_VERSION + 1,
            map_len: u32::try_from(MAP_LEN).unwrap(),
        };
        channel.send_request(&hello, map.as_fd()).unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(5));
    }

    /// `picture` as a PNG with a colour profile: reading that must need nothing the sandbox refuses.
    fn with_a_profile(picture: &image::DynamicImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::png::PngEncoder::new(&mut bytes);
        let p3 = moxcms::ColorProfile::new_display_p3().encode().unwrap();
        image::ImageEncoder::set_icc_profile(&mut encoder, p3).unwrap();
        picture.write_with_encoder(encoder).unwrap();
        bytes
    }

    /// Every format it reads, and crafted files, answered inside the sandbox: what each decoder
    /// does there is allowed, or the helper would have ended (ADR 0251).
    #[test]
    fn every_format_and_crafted_files_are_answered_inside_the_sandbox() {
        use image::DynamicImage;
        let (mut child, channel, _map) = ready();
        let rgba = RgbaImage::from_pixel(5, 4, Rgba([200, 40, 40, 255]));
        let encoded = |picture: DynamicImage, format| {
            let mut bytes = Vec::new();
            picture
                .write_to(&mut Cursor::new(&mut bytes), format)
                .unwrap();
            bytes
        };
        let rgb = DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(rgba.clone()).to_rgb8());
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="5" height="4">
  <rect width="5" height="4" fill="#c82828"/>
  <image href="/etc/hosts" width="5" height="4"/>
</svg>"##;
        let files = [
            with_a_profile(&rgb),
            encoded(DynamicImage::ImageRgba8(rgba.clone()), ImageFormat::Png),
            encoded(rgb.clone(), ImageFormat::Jpeg),
            encoded(DynamicImage::ImageRgba8(rgba.clone()), ImageFormat::Gif),
            encoded(DynamicImage::ImageRgba8(rgba), ImageFormat::WebP),
            encoded(rgb, ImageFormat::Bmp),
            svg.to_vec(),
        ];
        let mut id = 0;
        for bytes in &files {
            id += 1;
            let probe = Request::Probe { id };
            channel.send_request(&probe, file(bytes).as_fd()).unwrap();
            let reply = channel.receive_reply().unwrap();
            assert!(
                matches!(
                    reply,
                    Reply::Info {
                        width: 5,
                        height: 4,
                        ..
                    }
                ),
                "{reply:?}"
            );
            id += 1;
            let decode = Request::Decode {
                id,
                max_width: 100,
                max_height: 100,
                frame: 0,
            };
            channel.send_request(&decode, file(bytes).as_fd()).unwrap();
            let reply = channel.receive_reply().unwrap();
            assert!(
                matches!(
                    reply,
                    Reply::Pixels {
                        width: 5,
                        height: 4,
                        ..
                    }
                ),
                "{reply:?}"
            );
        }
        // A zlib bomb is refused or cut short, and the helper goes on.
        let bomb = include_bytes!("fixtures/zlib-bomb.png");
        let decode = Request::Decode {
            id: 100,
            max_width: 100,
            max_height: 100,
            frame: 0,
        };
        channel.send_request(&decode, file(bomb).as_fd()).unwrap();
        let reply = channel.receive_reply().unwrap();
        assert!(
            matches!(reply, Reply::Pixels { .. } | Reply::Failed { .. }),
            "{reply:?}"
        );
        drop(channel);
        assert_eq!(child.wait().unwrap().code(), Some(0), "it lived to the end");
    }

    #[test]
    fn a_second_mapping_stops_it() {
        let (mut child, channel, map) = ready();
        let hello = Request::Hello {
            version: PROTOCOL_VERSION,
            map_len: u32::try_from(MAP_LEN).unwrap(),
        };
        channel.send_request(&hello, map.as_fd()).unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(4));
    }
}
