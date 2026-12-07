//! A seccomp-bpf allowlist as classic BPF (ADR 0251): built from rules, checked here by a small
//! interpreter, and installed by Linux's sandbox. Pure data, so its tests run on any system.
//!
//! Must not depend on: the system; the numbers it is built from are the caller's.
//!
//! - The architecture is checked first: a call from another one ends the process.
//! - Each rule names one syscall by its exact number, so a number no rule names, x86_64's x32
//!   numbers among them, ends the process.
//! - A rule allows its call, allows it only for some values of one argument, or answers it
//!   with an error number. Every way out of a rule's block returns, so the next rule still has
//!   the syscall's number to compare.

/// One classic BPF instruction, laid out as the kernel's `struct sock_filter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub(super) struct Insn {
    pub(super) code: u16,
    pub(super) jt: u8,
    pub(super) jf: u8,
    pub(super) k: u32,
}

/// `BPF_LD | BPF_W | BPF_ABS`: load the 32-bit word at an offset of `seccomp_data`.
const LOAD_WORD: u16 = 0x20;
/// `BPF_JMP | BPF_JEQ | BPF_K`.
const JUMP_EQUAL: u16 = 0x05 | 0x10;
/// `BPF_JMP | BPF_JSET | BPF_K`: jump if any of `k`'s bits are set.
const JUMP_SET: u16 = 0x05 | 0x40;
/// `BPF_RET | BPF_K`.
const RETURN: u16 = 0x06;

/// `SECCOMP_RET_KILL_PROCESS`: the whole process ends, with `SIGSYS`.
pub(super) const KILL: u32 = 0x8000_0000;
/// `SECCOMP_RET_ALLOW`.
pub(super) const ALLOW: u32 = 0x7fff_0000;
/// `SECCOMP_RET_ERRNO`, with the error number in its low 16 bits.
pub(super) const ERRNO: u32 = 0x0005_0000;

/// Where `seccomp_data` keeps the syscall's number, its architecture, and the low word of each
/// argument (both supported systems are little-endian).
const NUMBER: u32 = 0;
const ARCH: u32 = 4;
const fn argument(index: u32) -> u32 {
    16 + 8 * index
}

/// What a rule does with its syscall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    /// Lets it through.
    Allow,
    /// Lets it through only if the low word of argument `index` is one of `values`; else ends
    /// the process.
    AllowIf { index: u32, values: &'static [u32] },
    /// Lets it through only if none of `bits` are set in argument `index`'s low word; else
    /// ends the process.
    AllowWithout { index: u32, bits: u32 },
    /// Answers it with this error number, without running it.
    Error(u16),
}

/// One syscall, by its number on the system built for, and what is done with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Rule {
    pub(super) number: u32,
    pub(super) action: Action,
}

/// The program for `rules` on architecture `arch` (an `AUDIT_ARCH_*`): ends the process for
/// another architecture or a syscall no rule names.
///
/// # Panics
///
/// If a rule's block or the jump past it is longer than a jump can reach (255): no rule here
/// comes near.
pub(super) fn program(arch: u32, rules: &[Rule]) -> Vec<Insn> {
    let mut out = vec![load(ARCH), jump_equal(arch, 1, 0), ret(KILL), load(NUMBER)];
    for rule in rules {
        let block = block(rule.action);
        let past = u8::try_from(block.len()).expect("a rule's block is short");
        out.push(jump_equal(rule.number, 0, past));
        out.extend(block);
    }
    out.push(ret(KILL));
    out
}

/// What runs once the syscall is the rule's: every path returns.
fn block(action: Action) -> Vec<Insn> {
    match action {
        Action::Allow => vec![ret(ALLOW)],
        Action::Error(errno) => vec![ret(ERRNO | u32::from(errno))],
        Action::AllowIf { index, values } => {
            let mut out = vec![load(argument(index))];
            let count = values.len();
            for (at, value) in values.iter().enumerate() {
                // Past the remaining comparisons and the kill, to the allow.
                let to_allow = u8::try_from(count - at).expect("few values");
                out.push(jump_equal(*value, to_allow, 0));
            }
            out.push(ret(KILL));
            out.push(ret(ALLOW));
            out
        }
        Action::AllowWithout { index, bits } => vec![
            load(argument(index)),
            Insn {
                code: JUMP_SET,
                jt: 0,
                jf: 1,
                k: bits,
            },
            ret(KILL),
            ret(ALLOW),
        ],
    }
}

const fn load(offset: u32) -> Insn {
    Insn {
        code: LOAD_WORD,
        jt: 0,
        jf: 0,
        k: offset,
    }
}

const fn jump_equal(k: u32, jt: u8, jf: u8) -> Insn {
    Insn {
        code: JUMP_EQUAL,
        jt,
        jf,
        k,
    }
}

const fn ret(k: u32) -> Insn {
    Insn {
        code: RETURN,
        jt: 0,
        jf: 0,
        k,
    }
}

#[cfg(test)]
mod tests;
