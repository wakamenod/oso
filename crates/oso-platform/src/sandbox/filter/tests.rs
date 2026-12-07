//! The filter's programs run in a small interpreter that does what the kernel does with the
//! instructions they use, and checks what its checker checks: which calls pass, the error
//! answers, executable memory, x32 numbers and another architecture.
//!
//! Must not depend on: the system; the numbers here are made up.

use super::{ALLOW, Action, ERRNO, Insn, KILL, Rule, program};

const ARCH: u32 = 0xc000_003e;
const OTHER_ARCH: u32 = 0x4000_0003;

/// A syscall as the filter sees it: its number, architecture and arguments.
struct Call {
    number: u32,
    arch: u32,
    args: [u64; 6],
}

fn call(number: u32, args: &[u64]) -> Call {
    let mut all = [0; 6];
    all[..args.len()].copy_from_slice(args);
    Call {
        number,
        arch: ARCH,
        args: all,
    }
}

/// The word at `offset` of `seccomp_data`, little-endian.
fn word(call: &Call, offset: u32) -> u32 {
    match offset {
        0 => call.number,
        4 => call.arch,
        8..=15 => 0,
        16..=63 => {
            let arg = call.args[((offset - 16) / 8) as usize];
            match offset % 8 {
                0 => arg as u32,
                4 => (arg >> 32) as u32,
                _ => panic!("an unaligned load at {offset}"),
            }
        }
        _ => panic!("a load past seccomp_data at {offset}"),
    }
}

/// Runs `program` on `call` as the kernel would, checking what its checker checks: every
/// jump forward and inside, and only the instructions the filter uses.
fn run(program: &[Insn], call: &Call) -> u32 {
    let mut a = 0;
    let mut pc = 0;
    loop {
        let insn = program[pc];
        let next = |by: u8| {
            let to = pc + 1 + usize::from(by);
            assert!(to < program.len(), "a jump past the end at {pc}");
            to
        };
        match insn.code {
            0x20 => {
                a = word(call, insn.k);
                pc += 1;
            }
            0x15 => pc = next(if a == insn.k { insn.jt } else { insn.jf }),
            0x45 => pc = next(if a & insn.k != 0 { insn.jt } else { insn.jf }),
            0x06 => return insn.k,
            code => panic!("an instruction the filter does not use: {code:#x}"),
        }
    }
}

const READ: u32 = 0;
const WRITE: u32 = 1;
const OPEN: u32 = 2;
const MMAP: u32 = 9;
const FCNTL: u32 = 72;
const SOCKET: u32 = 41;

fn rules() -> Vec<Rule> {
    vec![
        Rule {
            number: READ,
            action: Action::Allow,
        },
        Rule {
            number: WRITE,
            action: Action::AllowIf {
                index: 0,
                values: &[2, 3],
            },
        },
        Rule {
            number: OPEN,
            action: Action::Error(1),
        },
        Rule {
            number: MMAP,
            action: Action::AllowWithout { index: 2, bits: 4 },
        },
        Rule {
            number: FCNTL,
            action: Action::AllowIf {
                index: 1,
                values: &[1, 2, 3, 1030],
            },
        },
    ]
}

#[test]
fn listed_calls_pass_as_their_rules_say_and_everything_else_ends_the_process() {
    let program = program(ARCH, &rules());
    assert_eq!(run(&program, &call(READ, &[7])), ALLOW);
    // Only descriptors 2 and 3 are written to.
    assert_eq!(run(&program, &call(WRITE, &[2])), ALLOW);
    assert_eq!(run(&program, &call(WRITE, &[3])), ALLOW);
    assert_eq!(run(&program, &call(WRITE, &[1])), KILL);
    assert_eq!(run(&program, &call(WRITE, &[(1 << 32) | 5])), KILL);
    // An error, without the call.
    assert_eq!(run(&program, &call(OPEN, &[])), ERRNO | 1);
    // Memory, but never executable.
    assert_eq!(run(&program, &call(MMAP, &[0, 4096, 3])), ALLOW);
    assert_eq!(run(&program, &call(MMAP, &[0, 4096, 7])), KILL);
    assert_eq!(run(&program, &call(MMAP, &[0, 4096, 4])), KILL);
    // Each of a list of values, and none other.
    for cmd in [1, 2, 3, 1030] {
        assert_eq!(run(&program, &call(FCNTL, &[3, cmd])), ALLOW, "{cmd}");
    }
    assert_eq!(run(&program, &call(FCNTL, &[3, 4])), KILL);
    // Not named.
    assert_eq!(run(&program, &call(SOCKET, &[2, 1, 0])), KILL);
    // x86_64's x32 numbers are other numbers.
    assert_eq!(run(&program, &call(READ | 0x4000_0000, &[7])), KILL);
}

#[test]
fn a_call_from_another_architecture_ends_the_process() {
    let program = program(ARCH, &rules());
    let mut other = call(READ, &[7]);
    other.arch = OTHER_ARCH;
    assert_eq!(run(&program, &other), KILL);
}

#[test]
fn the_program_ends_in_a_return_and_every_instruction_is_reached_only_forward() {
    let program = program(ARCH, &rules());
    assert_eq!(program.last().map(|insn| insn.code), Some(0x06));
    for (at, insn) in program.iter().enumerate() {
        if insn.code & 0x07 == 0x05 {
            let far = at + 1 + usize::from(insn.jt.max(insn.jf));
            assert!(far < program.len(), "{at} jumps past the end");
        }
    }
    // An empty list still checks the architecture and ends every call.
    let none = super::program(ARCH, &[]);
    assert_eq!(run(&none, &call(READ, &[])), KILL);
}
