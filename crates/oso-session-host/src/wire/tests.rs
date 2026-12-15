//! The frames' bytes: what is written reads back, any bytes read as an error or a frame, never
//! a panic, and reading a stream stops plainly at its end or at a frame out of bounds.
//!
//! Must not depend on: a socket; the frames go through plain buffers.

use proptest::prelude::*;

use super::{
    Attach, Claude, End, FromHost, Hello, Kind, Line, Looked, Refusal, Rereading, Signal, Spec,
    StateDir, ToHost, VERSIONS, common_version, read_frame, start_versions, write_frame,
};
use crate::limits::{MAX_BLOB, MAX_FRAME};

fn small_bytes() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(any::<u8>(), 0..32)
}

fn state_dir() -> impl Strategy<Value = StateDir> {
    (any::<u64>(), any::<u64>()).prop_map(|(device, inode)| StateDir { device, inode })
}

fn end() -> impl Strategy<Value = End> {
    prop_oneof![
        any::<i32>().prop_map(End::Code),
        any::<i32>().prop_map(End::Signal),
        Just(End::Unknown),
    ]
}

fn to_host() -> impl Strategy<Value = ToHost> {
    let spec = (
        (any::<u32>(), any::<u32>()),
        small_bytes(),
        proptest::collection::vec(small_bytes(), 0..4),
        proptest::collection::vec(("[A-Z_]{1,8}", small_bytes()), 0..4),
        small_bytes(),
        "[a-z0-9-]{0,36}",
        small_bytes(),
        state_dir(),
        small_bytes(),
    )
        .prop_map(
            |(versions, program, args, env, cwd, session, oso, state_dir, blob)| {
                ToHost::Start(Spec {
                    versions,
                    program,
                    args,
                    env,
                    cwd,
                    session,
                    oso,
                    state_dir,
                    blob,
                })
            },
        );
    prop_oneof![
        spec,
        (any::<u32>(), any::<u32>(), state_dir()).prop_map(|(low, high, state_dir)| {
            ToHost::Hello(Attach {
                versions: (low, high),
                state_dir,
            })
        }),
        small_bytes().prop_map(ToHost::Input),
        any::<u64>().prop_map(ToHost::Ack),
        any::<u64>().prop_map(ToHost::Pin),
        any::<u64>().prop_map(ToHost::Unpin),
        any::<u64>().prop_map(ToHost::Floor),
        small_bytes().prop_map(ToHost::Blob),
        (
            prop_oneof![
                Just(Signal::Interrupt),
                Just(Signal::Terminate),
                Just(Signal::Kill)
            ],
            any::<bool>()
        )
            .prop_map(|(signal, group)| ToHost::Signal { signal, group }),
        Just(ToHost::CloseInput),
        Just(ToHost::Stop),
        Just(ToHost::Detach),
        any::<(u32, u32)>().prop_map(|versions| ToHost::Look { versions }),
        any::<u64>().prop_map(ToHost::Orphan),
    ]
}

fn claude() -> impl Strategy<Value = Claude> {
    prop_oneof![
        (any::<u32>(), any::<u64>())
            .prop_map(|(pid, started_ns)| Claude::Running { pid, started_ns }),
        end().prop_map(Claude::Ended),
    ]
}

fn from_host() -> impl Strategy<Value = FromHost> {
    let hello = (
        any::<(u32, u32)>(),
        "[a-z0-9-]{0,36}",
        claude(),
        small_bytes(),
        any::<u64>(),
        proptest::collection::vec(any::<u64>(), 0..8),
        any::<u64>(),
    )
        .prop_map(
            |(versions, session, claude, blob, floor, pins, orphaned_ms)| {
                FromHost::Hello(Hello {
                    versions,
                    session,
                    claude,
                    blob,
                    floor,
                    pins,
                    orphaned_ms,
                })
            },
        );
    let kind = prop_oneof![
        Just(Kind::Out),
        Just(Kind::In),
        Just(Kind::Err),
        end().prop_map(Kind::End),
        (any::<u64>(), any::<u64>()).prop_map(|(lines, bytes)| Kind::Gap { lines, bytes }),
        any::<u64>().prop_map(|bytes| Kind::Skipped { bytes }),
    ];
    let line = (any::<u64>(), kind, small_bytes())
        .prop_map(|(seq, kind, bytes)| FromHost::Line(Line { seq, kind, bytes }));
    let refused = prop_oneof![
        Just(Refusal::Busy),
        Just(Refusal::Version),
        Just(Refusal::StateDir),
        Just(Refusal::Unverified),
        Just(Refusal::Malformed),
    ]
    .prop_map(FromHost::Refused);
    let looked = (
        any::<(u32, u32)>(),
        "[a-z0-9-]{0,36}",
        state_dir(),
        small_bytes(),
        claude(),
        proptest::option::of(any::<u32>()),
        any::<u64>(),
    )
        .prop_map(
            |(versions, session, state_dir, oso, claude, owner, orphaned_ms)| {
                FromHost::Looked(Looked {
                    versions,
                    session,
                    state_dir,
                    oso,
                    claude,
                    owner,
                    orphaned_ms,
                })
            },
        );
    prop_oneof![hello, line, refused, looked]
}

/// The body of a frame's bytes, its length checked and taken off.
fn body(frame: &[u8]) -> &[u8] {
    let length = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]);
    assert_eq!(
        length as usize,
        frame.len() - 4,
        "the length counts the rest"
    );
    &frame[4..]
}

proptest! {
    #[test]
    fn what_oso_sends_reads_back_as_it_was_written(frame in to_host()) {
        prop_assert_eq!(ToHost::from_body(body(&frame.to_bytes())).unwrap(), frame);
    }

    #[test]
    fn what_a_host_sends_reads_back_as_it_was_written(frame in from_host()) {
        prop_assert_eq!(FromHost::from_body(body(&frame.to_bytes())).unwrap(), frame);
    }

    #[test]
    fn any_bytes_read_as_an_error_or_a_frame(bytes in proptest::collection::vec(any::<u8>(), 0..256)) {
        let _ = ToHost::from_body(&bytes);
        let _ = FromHost::from_body(&bytes);
        let _ = read_frame(&mut bytes.as_slice());
    }

    #[test]
    fn a_frame_with_a_byte_changed_reads_as_an_error_or_a_frame(
        frame in prop_oneof![
            to_host().prop_map(|frame| frame.to_bytes()),
            from_host().prop_map(|frame| frame.to_bytes()),
        ],
        flips in proptest::collection::vec((any::<usize>(), any::<u8>()), 1..4),
    ) {
        let mut bytes = frame;
        for (at, value) in flips {
            let at = at % bytes.len();
            bytes[at] = value;
        }
        if let Ok(Some(body)) = read_frame(&mut bytes.as_slice()) {
            let _ = ToHost::from_body(&body);
            let _ = FromHost::from_body(&body);
        }
    }
}

#[test]
fn a_stream_of_frames_reads_back_and_ends_plainly() {
    let mut stream = Vec::new();
    for frame in [ToHost::Ack(7), ToHost::Input(b"{}".to_vec()), ToHost::Stop] {
        write_frame(&mut stream, &frame.to_bytes()).unwrap();
    }
    let mut reading = stream.as_slice();
    let mut read = Vec::new();
    while let Some(body) = read_frame(&mut reading).unwrap() {
        read.push(ToHost::from_body(&body).unwrap());
    }
    assert_eq!(
        read,
        [ToHost::Ack(7), ToHost::Input(b"{}".to_vec()), ToHost::Stop]
    );
}

#[test]
fn a_frame_cut_short_or_out_of_bounds_is_an_error() {
    let frame = ToHost::Input(b"hello".to_vec()).to_bytes();
    let cut = &frame[..frame.len() - 1];
    assert_eq!(
        read_frame(&mut &cut[..]).unwrap_err().kind(),
        std::io::ErrorKind::UnexpectedEof
    );
    assert_eq!(
        read_frame(&mut &frame[..2]).unwrap_err().kind(),
        std::io::ErrorKind::UnexpectedEof
    );
    for length in [0_u32, u32::try_from(MAX_FRAME).unwrap() + 1, u32::MAX] {
        let bytes = length.to_le_bytes();
        assert_eq!(
            read_frame(&mut &bytes[..]).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData,
            "{length}"
        );
    }
}

#[test]
fn a_blob_over_its_limit_and_bytes_left_over_are_refused() {
    let big = ToHost::Blob(vec![0; MAX_BLOB + 1]).to_bytes();
    assert!(ToHost::from_body(body(&big)).is_err());
    let mut longer = ToHost::Ack(1).to_bytes();
    longer.push(0);
    assert!(ToHost::from_body(&longer[4..]).is_err());
}

#[test]
fn a_hello_and_a_stop_keep_their_bytes() {
    // Frozen in every version (ADR 0312, section 9): a host of any build reads these.
    let hello = ToHost::Hello(Attach {
        versions: (1, 3),
        state_dir: StateDir {
            device: 2,
            inode: 5,
        },
    });
    assert_eq!(
        hello.to_bytes(),
        [
            [25, 0, 0, 0, 2].as_slice(),
            &1_u32.to_le_bytes(),
            &3_u32.to_le_bytes(),
            &2_u64.to_le_bytes(),
            &5_u64.to_le_bytes()
        ]
        .concat()
    );
    assert_eq!(ToHost::Stop.to_bytes(), [1, 0, 0, 0, 11]);
}

#[test]
fn a_look_and_the_hello_before_it_keep_their_bytes() {
    // The hello a host of version 1 answered is unchanged, and a look leads with its versions,
    // as a hello does.
    let hello = FromHost::Hello(Hello {
        versions: (1, 2),
        session: "s".to_owned(),
        claude: Claude::Running {
            pid: 9,
            started_ns: 3,
        },
        blob: Vec::new(),
        floor: 0,
        pins: Vec::new(),
        orphaned_ms: 0,
    });
    assert_eq!(
        hello.to_bytes(),
        [
            [51, 0, 0, 0, 64].as_slice(),
            &1_u32.to_le_bytes(),
            &2_u32.to_le_bytes(),
            &1_u32.to_le_bytes(),
            b"s",
            &[0],
            &9_u32.to_le_bytes(),
            &3_u64.to_le_bytes(),
            &0_u32.to_le_bytes(),
            &0_u64.to_le_bytes(),
            &0_u32.to_le_bytes(),
            &0_u64.to_le_bytes(),
        ]
        .concat()
    );
    assert_eq!(
        ToHost::Look { versions: (2, 3) }.to_bytes(),
        [
            [9, 0, 0, 0, 13].as_slice(),
            &2_u32.to_le_bytes(),
            &3_u32.to_le_bytes()
        ]
        .concat()
    );
}

#[test]
fn a_start_leads_with_its_versions() {
    // Frozen in every version (ADR 0312, step 3): a host of any build reads them first.
    let start = ToHost::Start(Spec {
        versions: (1, 3),
        program: b"/c".to_vec(),
        args: Vec::new(),
        env: Vec::new(),
        cwd: b"/".to_vec(),
        session: "s".to_owned(),
        oso: b"/o".to_vec(),
        state_dir: StateDir {
            device: 2,
            inode: 5,
        },
        blob: Vec::new(),
    })
    .to_bytes();
    assert_eq!(
        start[4..13],
        [[1].as_slice(), &1_u32.to_le_bytes(), &3_u32.to_le_bytes()].concat()
    );
    assert_eq!(start_versions(&start[4..]), Some((1, 3)));
    // Whatever follows them, and even when nothing does.
    assert_eq!(start_versions(&start[4..13]), Some((1, 3)));
    assert_eq!(start_versions(&start[4..12]), None);
    assert_eq!(start_versions(&ToHost::Stop.to_bytes()[4..]), None);
}

#[test]
fn versions_are_shared_where_the_ranges_meet() {
    assert_eq!(common_version(VERSIONS), Some(VERSIONS.1));
    assert_eq!(common_version((1, 9)), Some(VERSIONS.1));
    assert_eq!(common_version((VERSIONS.1 + 1, VERSIONS.1 + 3)), None);
    assert_eq!(common_version((3, 2)), None);
}

/// A reader that gives, read by read, what its script says: bytes, as many as the read takes
/// and the rest at the next; a timeout; or an error of another kind; then its end.
struct Scripted(std::collections::VecDeque<Result<Vec<u8>, std::io::ErrorKind>>);

impl std::io::Read for Scripted {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.0.pop_front() {
            None => Ok(0),
            Some(Err(kind)) => Err(kind.into()),
            Some(Ok(mut bytes)) => {
                let taken = bytes.len().min(buf.len());
                buf[..taken].copy_from_slice(&bytes[..taken]);
                if taken < bytes.len() {
                    self.0.push_front(Ok(bytes.split_off(taken)));
                }
                Ok(taken)
            }
        }
    }
}

/// Timeouts, before a frame, within it and after it, reach no caller: the frame reads whole,
/// then the end; another error is said as it came.
#[test]
fn a_reader_that_reads_again_passes_timeouts_over() {
    use std::io::ErrorKind::{BrokenPipe, TimedOut, WouldBlock};
    let frame = ToHost::Ack(7).to_bytes();
    let (head, rest) = frame.split_at(3);
    let script = [
        Err(WouldBlock),
        Ok(head.to_vec()),
        Err(TimedOut),
        Ok(rest.to_vec()),
        Err(WouldBlock),
    ];
    let mut reading = Rereading(Scripted(script.into_iter().collect()));
    let body = read_frame(&mut reading).unwrap().unwrap();
    assert_eq!(ToHost::from_body(&body).unwrap(), ToHost::Ack(7));
    assert_eq!(read_frame(&mut reading).unwrap(), None);

    let mut broken = Rereading(Scripted(
        [Err(TimedOut), Err(BrokenPipe)].into_iter().collect(),
    ));
    let failed = read_frame(&mut broken).unwrap_err();
    assert_eq!(failed.kind(), BrokenPipe);
}
