//! The helper as oso starts it on Windows (ADR 0251): in its AppContainer, with mitigations, in a
//! job, with its pipes as its standard input and output. Started otherwise, without pipes or
//! without the sandbox, it stops before it reads any request. In it, it answers requests until
//! oso closes the channel.
//!
//! Must not depend on: anything but the crates' public items.

use std::ffi::OsString;
use std::io::Cursor;
use std::os::windows::io::AsHandle;
use std::time::Duration;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use oso_platform::helper_pipe::send_file;
use oso_platform::process::{
    Child, Executable, Sandboxed, SandboxedSpawn, Sink, Source, Spawn, spawn, spawn_sandboxed,
};
use oso_platform::shared_map::SharedMap;
use oso_view::channel::Channel;
use oso_view::client::{Answer, Ask, Bounds, Job, Viewer};
use oso_view::limits::{KILL_MEMORY, MAP_LEN};
use oso_view::message::{Format, PROTOCOL_VERSION, Reply, Request};

/// Exit codes `serve` gives.
const NO_CHANNEL: i32 = 2;
const NO_SANDBOX: i32 = 3;
const NO_MAPPING: i32 = 4;
const WRONG_VERSION: i32 = 5;

fn helper() -> Executable {
    Executable::absolute(env!("CARGO_BIN_EXE_oso-view-helper")).unwrap()
}

/// Starts the helper outside the sandbox, with its standard streams as `stdin` and `stdout`
/// say.
fn start_unsandboxed(stdin: Source, stdout: Sink) -> Child {
    spawn(&Spawn {
        executable: &helper(),
        args: &[],
        cwd: None,
        project: None,
        inherit: &[],
        stdin,
        stdout,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap()
}

#[test]
fn without_pipes_it_stops_at_once() {
    let mut child = start_unsandboxed(Source::Closed, Sink::Null);
    assert_eq!(child.wait().unwrap().code(), Some(NO_CHANNEL));
}

/// Started by hand, with pipes but no sandbox, it decodes nothing: the client takes its exit
/// code for no sandbox, as on Unix.
#[test]
fn without_its_sandbox_it_stops_before_any_request() {
    let mut child = start_unsandboxed(Source::Piped, Sink::Piped);
    assert_eq!(child.wait().unwrap().code(), Some(NO_SANDBOX));
}

/// The helper in its sandbox, as oso starts it, and oso's end of its channel.
fn started(args: &[OsString]) -> (Child, Channel) {
    let Sandboxed { child, pipe } = spawn_sandboxed(&SandboxedSpawn {
        executable: &helper(),
        args,
        memory_limit: usize::try_from(KILL_MEMORY).unwrap(),
    })
    .unwrap();
    (child, Channel::new(pipe.from_child, pipe.to_child))
}

/// The helper in its sandbox, greeted with a mapping, which it answered.
fn ready() -> (Child, Channel, SharedMap) {
    let (mut child, channel) = started(&[]);
    let map = SharedMap::create(MAP_LEN).unwrap();
    let hello = Request::Hello {
        version: PROTOCOL_VERSION,
        map_len: u32::try_from(MAP_LEN).unwrap(),
    };
    let section = map.send_to(child.as_handle()).unwrap();
    channel.send_request(&hello, section).unwrap();
    match channel.receive_reply() {
        Ok(Reply::Ready) => (child, channel, map),
        other => panic!(
            "not ready: {other:?}, exit code {:?}",
            child.wait().map(|status| status.code())
        ),
    }
}

/// A file holding `bytes`, opened to read, its name already removed.
fn file(bytes: &[u8]) -> std::fs::File {
    let mut name = [0u8; 8];
    oso_platform::random::fill(&mut name).unwrap();
    let name: String = name.iter().map(|byte| format!("{byte:02x}")).collect();
    let path = std::env::temp_dir().join(format!("oso-view-helper-{name}"));
    std::fs::write(&path, bytes).unwrap();
    let file = std::fs::File::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    file
}

/// Sends `request` with a file holding `bytes`, duplicated into the helper, and gives the reply.
fn ask(child: &Child, channel: &Channel, request: &Request, bytes: &[u8]) -> Reply {
    let handle = send_file(child.as_handle(), &file(bytes)).unwrap();
    channel.send_request(request, handle).unwrap();
    channel.receive_reply().unwrap()
}

fn png() -> Vec<u8> {
    let image = RgbaImage::from_pixel(3, 2, Rgba([10, 20, 30, 255]));
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .unwrap();
    png
}

/// As oso drives it: through the client's thread, which starts the helper in its sandbox at the
/// first request and copies the pixels out.
#[test]
fn the_client_gets_a_picture_s_size_and_pixels() {
    let (sender, woken) = std::sync::mpsc::channel();
    let wake = Box::new(move || {
        let _ = sender.send(());
    });
    let viewer = Viewer::start(helper(), Vec::new(), Bounds::default(), wake).unwrap();
    let next = || {
        woken.recv_timeout(Duration::from_secs(20)).unwrap();
        viewer.take().pop().unwrap()
    };
    let png = png();
    viewer.ask(Job {
        slot: 7,
        file: file(&png),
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
        file: file(&png),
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

#[test]
fn it_answers_requests_until_the_channel_closes() {
    let (mut child, channel, map) = ready();
    let png = png();
    assert_eq!(
        ask(&child, &channel, &Request::Probe { id: 1 }, &png),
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
    let reply = ask(&child, &channel, &decode, &png);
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

/// An oso of another build, as after an install beside a running oso, gets no answer.
#[test]
fn another_version_of_the_protocol_stops_it_before_it_is_ready() {
    let (mut child, channel) = started(&[]);
    let map = SharedMap::create(MAP_LEN).unwrap();
    let hello = Request::Hello {
        version: PROTOCOL_VERSION + 1,
        map_len: u32::try_from(MAP_LEN).unwrap(),
    };
    let section = map.send_to(child.as_handle()).unwrap();
    channel.send_request(&hello, section).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(WRONG_VERSION));
}

/// Every format it reads, and crafted files, answered inside the sandbox: what each decoder
/// does there is allowed, or the helper would have ended.
#[test]
fn every_format_and_crafted_files_are_answered_inside_the_sandbox() {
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
  <image href="C:\Windows\win.ini" width="5" height="4"/>
</svg>"##;
    let files = [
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
        let reply = ask(&child, &channel, &Request::Probe { id }, bytes);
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
        let reply = ask(&child, &channel, &decode, bytes);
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
    let decode = Request::Decode {
        id: 100,
        max_width: 100,
        max_height: 100,
        frame: 0,
    };
    let reply = ask(
        &child,
        &channel,
        &decode,
        include_bytes!("../fixtures/zlib-bomb.png"),
    );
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
    let section = map.send_to(child.as_handle()).unwrap();
    channel.send_request(&hello, section).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(NO_MAPPING));
}
