# 0251. The view helper's sandboxes on Linux and Windows

- Status: Accepted (the author, 2026-12-07); steps 9b and 9c-1 as built (2026-12-07); steps
  9c-2 and 9c-3 as built (2026-12-08)
- Date: 2026-12-07

## Context

- [ADR 0231](0231-images-and-pdfs.md) decodes pictures in a helper process, `oso-view-helper`.
  It holds every decoder, so a crafted file's bytes never reach a decoder in oso's process,
  which holds every buffer.
- On macOS the helper enters `pure-computation` before it reads a byte (step 3). Its picture
  and PDF roles each have a sandbox of their own (step 5).
- ADR 0231's step 9 brings Linux's and Windows' sandboxes. Until then those systems start no
  helper:
  - `sandbox::enter` fails there, and the helper exits 3;
  - oso says images are not yet shown there, and a transcript shows only its pictures' labels;
  - the rule holds that nothing is decoded outside a sandbox, on any system.
- **What the helper needs once it is in its sandbox.** It only works on what it already holds:
  - its channel, which it reads requests from and writes replies to;
  - the shared memory from its first message, which it maps;
  - each request's file, which it reads at offsets, seeks in and asks the size of;
  - memory;
  - and it closes what it is done with.

  It names no path, makes no socket, starts no process or thread, and maps no code. Its
  decoders are pure Rust on these systems: no HEIC, TIFF or PDF there (ADR 0231, ADR 0249).
- **Where the two systems stand:**
  - **Linux** has the rest already:
    - the client and its Unix socket, which passes descriptors (`SCM_RIGHTS`);
    - the shared memory, a `memfd` sealed against resizing;
    - the helper's footprint, read from `/proc`.
  - **Windows** has none of it:
    - no channel (`ControlStream` is unsupported there), no shared memory and no client;
    - processes start through the standard library's `Command`, which cannot start one in an
      AppContainer or with process attributes.
- The author approved the plan on 2026-12-07, its seven questions as recommended.

## Decision

Nothing is decoded outside a sandbox, on any system. Where a sandbox below cannot be had,
images stay off on that system, as now. Each part of a sandbox fails closed.

### Linux: a seccomp allowlist (Q1, Q2)

- **`sandbox::enter` installs a seccomp-bpf filter.** It first sets `PR_SET_NO_NEW_PRIVS` and
  `PR_SET_DUMPABLE` to 0, then installs the filter with `SECCOMP_FILTER_FLAG_TSYNC`. As on
  macOS, it is entered after the warm-up and before the first request.
  - Any of these refused, or a kernel older than `SECCOMP_RET_KILL_PROCESS` (4.14), makes
    `enter` fail, and the helper exits 3.
  - It cannot be undone.
- **The filter is written by hand over `libc`, with no new crate.** `libc` has the structures,
  the BPF and `SECCOMP_RET_*` constants, `AUDIT_ARCH_*`, and each architecture's syscall numbers.
  - It is a straight list of comparisons, built once, about 60 instructions.
  - **The architecture first:** a filter whose `seccomp_data.arch` is not the build's kills the
    process.
  - **Syscalls are matched by exact number,** so x86_64's x32 numbers (`| 0x4000_0000`) match
    nothing.
- **Allowed,** each with its reason in the code and in its PR:
  - **Its descriptors:**
    - `read`, `readv`, `pread64`, `lseek`, `fstat` and `close`;
    - `fcntl` with `F_GETFD`, `F_SETFD`, `F_GETFL` or `F_DUPFD_CLOEXEC` only;
    - `recvmsg` and `sendmsg` on descriptor 3 only, the channel;
    - `write` and `writev` on descriptors 2 and 3 only (standard error, for a panic's message,
      and the channel).
  - **Memory:**
    - `mmap` and `mprotect`, but never with `PROT_EXEC`;
    - `munmap`, `mremap`, `madvise` and `brk`.
  - **The runtime:** `futex`, `sched_yield`, `clock_gettime`, `nanosleep`,
    `clock_nanosleep`, `getpid`, `gettid`, `rt_sigprocmask`, `rt_sigreturn`, `sigaltstack`,
    `getrandom`, `restart_syscall`, `exit` and `exit_group`.
- **Refused with an error, as probes that fall back:**
  - `statx` and `newfstatat` give `ENOSYS`, so the standard library asks `fstat` instead. Both
    take a path, which a filter cannot read, so they are never allowed.
  - `open` and `openat` give `EPERM`, for library code that tries a file and goes on without it.
- **Everything else kills the process,** among them:
  - `socket`, `connect`, `execve`, `fork`, `clone`, `clone3`, `kill`, `ptrace`, `ioctl`,
    `pkey_mprotect`, `io_uring_*`, `bpf`, `userfaultfd` and `memfd_create`.

  The client already treats a helper's death as a failed request and starts another.
- **The allowlist is found by trial on CI's Linux.** An entry the helper turns out to need is
  added only with its reason, and only if it names no path, makes no socket, starts nothing and
  maps no code.
- **x86_64 and aarch64 (Q2).** Each has its own numbers from `libc` and its own `AUDIT_ARCH`.
  `SUPPORTED` is true for those two only. Elsewhere it stays false, and images stay off.
- **Left out (Q1):**
  - **Landlock.** It restricts paths and, from its fourth version, TCP ports. The allowlist has
    no call that takes a path or makes a socket, so landlock would restrict nothing the filter
    lets through.
  - **Namespaces.** Unprivileged user namespaces are refused by AppArmor on Ubuntu 24.04 and on
    hardened systems. There the helper would fail closed, and images would be off for no gain
    over the filter.

### Windows: an AppContainer, a job object and mitigations (Q3–Q6)

- **oso starts the helper inside its sandbox.** The helper does not enter one, as a Windows
  process cannot shut itself into an AppContainer. The only spawn that does this is a new
  `oso_platform::process::spawn_sandboxed`, Windows only. It calls `CreateProcessW` with an
  extended startup information's attribute list:
  - **An AppContainer** named `oso.view-helper`, with no capability: no network, and no access
    to the person's files or registry.
    - It is less privileged (LPAC, opted out of `ALL APPLICATION PACKAGES`) if CI shows the
      helper starts so; otherwise a plain AppContainer.
    - If it needs a registered profile, oso creates it once per user with
      `CreateAppContainerProfile` (Q6). The user docs say what persists: the profile's
      registry key and its folder under `%LOCALAPPDATA%\Packages`, and how to remove them.
  - **The handle list:** only the helper's two pipe ends are inherited, as its standard input
    and output. Its standard error is the null device.
  - **Mitigations:**
    - no win32k system calls (the helper loads no `user32` or `gdi32`);
    - no dynamic code;
    - no images from remote paths or with a low label;
    - strict handle checks;
    - extension points off.
  - **No child process** (`PROCESS_CREATION_CHILD_PROCESS_RESTRICTED`).
- **A job object, assigned before the helper runs:**
  - it is created suspended, put in the job, then resumed;
  - one active process, killed when oso's handle to the job closes;
  - death on an unhandled exception;
  - every UI restriction;
  - a process memory limit of 1.5 GiB, the client's bound. Here the limit is the system's, not
    only the client's 50 ms reading. The reading stays, through `K32GetProcessMemoryInfo`, for
    one behaviour on every system.
- **The helper checks all of it, and fails closed.** On Windows `sandbox::enter` changes nothing
  and only checks:
  - its token is an AppContainer's;
  - it is in a job with the limits above;
  - each mitigation is on.

  If any check fails, `enter` fails and the helper exits 3. So a helper started otherwise, by
  hand among others, decodes nothing.
- **The channel (Q5).**
  - Two anonymous pipes carry the same messages as on Unix, one each way.
  - The client's reader thread blocks on its pipe, and the waits are in 50 ms slices, as now.
  - Ending the helper breaks the pipe, and the reader returns.
- **Handles go to the helper by duplication.**
  - oso opens each file as it does now, then `DuplicateHandle`s it into the helper with read
    access only. The message carries the handle's value, where Unix sends a descriptor beside
    it.
  - The helper checks that the handle is a disk file's, and closes it after the request.
  - oso duplicates at the moment it sends, so a request replaced in the queue sends nothing.
  - The helper names nothing and opens nothing.
- **The shared memory is a section backed by the page file,** made with its size and never
  resized: a section cannot shrink, so the `SIGBUS` concern of ADR 0231's 3a has no counterpart
  here.
  - `SharedMap` maps it read-only in oso.
  - The helper gets it in its first message, duplicated with `FILE_MAP_READ | FILE_MAP_WRITE`
    and nothing more.
- **Bindings (Q4).** `windows-sys` 0.61.2, a `cfg(windows)` dependency of `oso-platform` with
  only the features these calls need:
  - `Win32_Foundation`, `Win32_Security`, `Win32_Security_Isolation`;
  - `Win32_System_Threading`, `Win32_System_JobObjects`, `Win32_System_Memory`,
    `Win32_System_Pipes`, `Win32_System_ProcessStatus`;
  - `Win32_Storage_FileSystem`.

  The same version is already in `Cargo.lock`, so no crate is added. It is researched and asked
  for as any dependency is. Security code takes its structures' layouts from the bindings, not
  from hand-written declarations.

### Modules and layers

- **`oso-platform`:**
  - `sandbox` gains Linux's filter and Windows' checks.
  - `process` gains `spawn_sandboxed` (Windows).
  - `shared_map` gains Windows' section, and a way to duplicate it into a child.
  - A new public module, `helper_pipe` (Windows), holds the pipe pair and the duplication of a
    handle into the process at its other end.
  - No new crate, and no new crate edge. Only `oso-platform` touches the system (ADR 0039).
- **`oso-view`:** `channel` and `client` build on Windows too, over `helper_pipe` there and
  `ControlStream` on Unix. The messages do not change; the protocol version stays.
- **`oso-view-helper`:**
  - on Windows it takes its pipes from its standard input and output;
  - it stops if they are not pipes (exit 2) or if `enter` fails (exit 3), as on Unix.

### Proof

The author can run only macOS, so each system's sandbox is proven where CI runs it.

- **Linux:** `just ci` on `ubuntu-latest` runs these, and a job on `ubuntu-24.04-arm` runs the
  sandbox tests for aarch64 (Q2):
  - `oso-platform/tests/sandbox.rs`, where a child of the test enters the sandbox and checks:
    - opening, making and asking the size of a path fail;
    - an internet socket, a connection to the loopback address and a Unix socket fail;
    - starting a process fails;
    - mapping memory executable fails;
    - a descriptor opened before still reads;
    - a syscall off the list ends it with `SIGSYS`.
  - The helper's tests of its life: crafted files, a hang that is killed, and the protocol.
- **Windows:** `just ci` on `windows-latest` runs a stand-in child started with
  `spawn_sandboxed`, which checks:
  - reading a file in `%TEMP%` or the person's profile fails;
  - connecting to the loopback address fails;
  - starting a process fails;
  - it holds no handle but its pipes and what it was given;
  - the job ends it past its memory.

  The helper's tests of its life run there too.
- **Locally,** these are the Linux clippy with stub C tools and `just clippy-windows`. Windows is
  iterated through CI on the PR's branch.

### Steps

Each is one PR. Images turn on for a system only in that system's last PR.

1. **9a, this ADR.**
2. **9b-1, Linux's sandbox.**
   - The filter.
   - `tests/sandbox.rs` on Linux.
   - The helper's tests on Linux.
   - The `ubuntu-24.04-arm` job, asked first.
3. **9b-2, images on Linux.**
   - oso starts the helper there.
   - `just install` puts it beside oso.
   - `release-safety` and the `no_decoders` guard cover it.
   - The docs.
   - An image-mode flow on the Wayland e2e job.
4. **9c-1, Windows' platform parts.**
   - `windows-sys`, asked first.
   - `spawn_sandboxed`, the job, the section and `helper_pipe`.
   - Tests over a stand-in.
5. **9c-2, Windows' client and helper.**
   - `oso-view`'s channel and client on Windows.
   - The helper's serving and checks.
6. **9c-3, images on Windows.**
   - oso starts the helper there.
   - Packaging.
   - The profile in the docs.

## Changes to accepted ADRs

- **[ADR 0231](0231-images-and-pdfs.md), "Platforms":**
  - "The helper is not sandboxed at first" and "sandboxes are later steps" are replaced by this
    ADR: off macOS, too, the helper decodes only in its sandbox.
  - Linux's sandbox is a seccomp allowlist, without landlock.
  - Windows' sandbox is an AppContainer and a job object, with mitigations.
- **ADR 0231, step 3c-1, "Off macOS nothing is shipped or started":** this holds for each system
  until that system's last step here.

## Consequences

- Pictures and SVG show on Linux and Windows as on macOS, with the same decoders, limits and
  checks. HEIC, TIFF and PDF still do not (ADR 0231, ADR 0249).
- A compromised decoder on Linux can still read the descriptors it holds: the one file it was
  sent, and the shared memory. That is so on macOS too.
- On Windows an AppContainer can read what is open to every app package, such as `System32` and
  some of the registry: nothing of the person's, and read-only. LPAC narrows it further.
- A kernel with no seccomp, or one older than 4.14, shows no images. The same goes for a
  container whose own filter refuses `seccomp()`, and for a Linux architecture other than
  x86_64 and aarch64.
- Windows may keep an AppContainer profile per user, which the docs list.
- **CI:**
  - an aarch64 Linux job;
  - Windows' sandbox is proven only on `windows-latest`, and a regression there shows only in
    CI.
- New `unsafe` in `oso-platform` for the filter and the Windows calls, each with its
  `// SAFETY:` comment.
- PDF on Linux and Windows stays an open question.

## Alternatives considered

- **Landlock beside seccomp.** It would restrict nothing the allowlist lets through, and it would
  add code and a kernel version to reason about.
- **Namespaces (user, network, PID, mount).** Many systems refuse them unprivileged, so the
  helper would fail closed there, with no gain over the filter.
- **The `seccompiler` crate.** It is well kept, but it is a new dependency for a filter of about
  60 straight comparisons, which `libc` already supports.
- **A denylist filter.** A syscall added to a later kernel would pass it.
- **On Windows, a restricted token at untrusted integrity with an alternate desktop, in
  Chromium's way.** It needs a token that is lowered after start, and more edge cases than an
  AppContainer, for no gain this helper needs.
- **AF_UNIX sockets on Windows.** They cannot pass a handle, so the duplication would still be
  needed, and their support varies with the Windows version.
- **Linux and Windows together (Q7).** Linux needs only the filter, so it ships first, and
  Windows' larger change does not hold it back.
- **Decoding unsandboxed on Linux and Windows, with only the memory and time limits.** This was
  ADR 0231's first wording. Step 3 rejected it (oso-2, 2026-12-06): no decoding outside a
  sandbox on any system.

## Step 9b, as built

- **9b-1, the filter (#960):**
  - `oso_platform::sandbox`'s private `filter` builds the program: classic BPF, plain data. Its
    tests run each program in a small interpreter, on every system.
  - `linux` holds the rules from `libc`'s numbers, in four groups (descriptors, memory, the
    runtime, refused), each with its reason. `libc` has no `AUDIT_ARCH_*`, so the two are made
    from `<linux/audit.h>`'s parts.
  - **The standard library's `statx` (a finding).** Once `statx` has worked in a process, the
    standard library's `metadata()` reports a later refusal as an error rather than asking
    `fstat`. So the decision's fallback cannot be counted on in a process that asked before.
    `oso_platform::file_meta::stat_open` asks `fstat` by the descriptor alone. The helper's
    file reads and `SharedMapWriter::open` use it.
  - `tests/sandbox_linux.rs` starts one child per thing the sandbox must stop. The helper's
    tests in its sandbox run on Linux too, with every format, an SVG naming a file, and a zlib
    bomb.
  - The `sandbox-arm` job runs them on `ubuntu-24.04-arm`, and `ci-ok` needs it. As no pull
    request runs CI (ADR 0188), each step's branch is proven by a run the coordinator dispatches
    on its head before its PR opens.
- **9b-2, images on Linux:**
  - oso starts the helper where `sandbox::SUPPORTED` holds, macOS and Linux on x86_64 and
    aarch64. Elsewhere a view says "Images are not yet shown on this system." PDFs stay macOS's:
    off it, a PDF's view says so and `C-c C-o` opens the system's viewer (ADR 0249).
  - On Linux on those two, `just install` builds the helper in a cargo invocation of its own.
    It puts it beside `oso`, where oso looks for it, before `oso`, as on macOS.
  - `release-safety` and the `no_decoders` guard already run on Linux in CI and check the
    helper's build there: no change.
  - The picture flows (`images`, and the transcript's thumbnails) now check pixels on Linux
    too. CI's Linux e2e job and the Wayland one run them.

## Step 9c-1, as built

- **Bindings.** `windows-sys` 0.61.2 has more features than the decision lists. The
  coordinator and the author approved each of these:
  - `Win32_System_SystemServices`: the `PROCESS_MITIGATION_*_POLICY` structures the helper
    checks (9c-2);
  - `Win32_System_WindowsProgramming`: `PROCESS_CREATION_CHILD_PROCESS_RESTRICTED` and the
    opt-out of `ALL APPLICATION PACKAGES`;
  - `Win32_Security_Authorization`: the executable's ACE, below.
- **The mitigation flags are written by hand.** `windows-sys` has none of the 64-bit
  `PROCESS_CREATION_MITIGATION_POLICY_*_ALWAYS_ON` values, only three old 32-bit ones. The six
  oso uses are written in `process/sandboxed.rs` from `winbase.h`. They are values, not
  layouts. A wrong one fails closed: the helper checks each mitigation through the system's own
  structures and stops if one is off.
- **The executable's ACE (the author, 2026-12-07).** An AppContainer can open only what grants
  its SID, or every (restricted) app package, and that includes its own image. So
  `spawn_sandboxed` adds one allow ACE for the container's SID, read and execute, to the one
  executable it starts (`process/sandboxed/container.rs`):
  - it is added once and never removed;
  - it changes no other ACE and no directory's ACL;
  - the docs list it beside the profile as something that persists (9c-3).

  The stand-in proves the ACE is that narrow: the child reads its own executable, but cannot
  write to it, and cannot read a file beside it.
- **`LOCALAPPDATA` is passed (CI, 2026-12-07).** Windows refuses to start an AppContainer
  process whose environment lacks `LOCALAPPDATA` (`ERROR_ENVVAR_NOT_FOUND`): it points that
  variable and `TEMP` into the container's own folder. So `spawn_sandboxed` inherits it by name
  on top of `spawn`'s allowlist. That leaks nothing, as the child gets the container's folder,
  which the stand-in checks. Each step's error names its step.
- **The profile is made under a lock (CI, 2026-12-08).** CI started children at once on a
  machine that had never made the profile:
  - `CreateAppContainerProfile` failed with `E_UNEXPECTED` or `ERROR_BAD_ENVIRONMENT`;
  - starts that found the profile made were refused (`ERROR_FILE_NOT_FOUND`) for longer than
    750 ms of tries.

  oso meets the same race: each viewer's thread starts its own helper (image and PDF), and two
  oso processes may start theirs on a machine's first run. So `container::profile` holds a
  named mutex, `Local\oso.view-helper.profile`, while it makes or names the profile. That
  serialises starts across threads and processes alike, with no `static`. A start waits at most
  10 s, and a holder that died hands it on. Another program of the person's could hold the
  name, and starts would then fail, with an error that names the mutex; such a program could
  stop the helper anyway. A first try,
  retrying each step after it failed, did not outlast the race and was dropped. The stand-in
  starts two children at once before its other checks.
- **The helper has no console (CI, 2026-12-08).** Started with `CREATE_NO_WINDOW`, every child
  died as it loaded, with `STATUS_DLL_INIT_FAILED`, before its `main`. A console program gets a
  `conhost.exe`, even one with no window, which Windows starts as its child while it loads, and
  the sandbox lets it start none: its child processes are restricted, and its job holds one
  process. So it starts with `DETACHED_PROCESS` and no console. Its standard input and output
  are the pipes, and its standard error is the null device.
- **LPAC from the start.** The helper opts out of `ALL APPLICATION PACKAGES`, and the ACE names
  its own SID, so it works for LPAC and a plain AppContainer alike. CI decides whether LPAC
  stays.
- **The modules:**
  - `process::spawn_sandboxed` returns the [`Child`] and oso's pipe ends. On Windows a `Child`
    is now either the standard library's or one started by hand, with its job; dropping the
    latter ends the process.
  - `Child::footprint` works on Windows for both kinds: private bytes, through
    `K32GetProcessMemoryInfo`.
  - `Child` gives its process handle (`AsHandle`), which `helper_pipe::send_file` and
    `SharedMap::send_to` duplicate into.
  - `helper_pipe` sits beside `file_meta` in `layers.txt`, below `shared_map` and `process`,
    which use it.
  - `process.rs`'s Windows module moved to `process/other.rs`, and `shared_map`'s Unix parts to
    `shared_map/unix.rs`.
- **The handles are inheritable for a short window, a residual.**
  - The helper's two pipe ends and the null device are inheritable from just before
    `CreateProcessW` until their copies close just after. The handle list keeps everything else
    from the helper.
  - A child the standard library starts on another thread in that window inherits every
    inheritable handle, as `Command` lists none. oso has no lock to take: no `static` is
    allowed, and `spawn` is a free function.
  - Such a child could get the helper's end of a pipe or the null device. It never gets a file
    or the section, which are duplicated into the helper alone, nor oso's ends, which are never
    inheritable. With the end of standard input, it could read requests meant for the helper.
    With the end of standard output, it could write into the replies oso reads, and oso's reader
    would see no end of them until that child ends too. The helper still ends with its job. The
    coordinator accepted this residual (2026-12-07), as the standard library's own spawn has the
    same race on Windows.
- **The stand-in** (`oso-platform/tests/sandbox_windows.rs`). The test starts itself with
  `spawn_sandboxed`, reads what to try from its standard input and reports by its exit code. It
  shows that the child:
  - cannot read a file in `%TEMP%`, list the profile, read a file beside its executable, write
    to its executable, or start `whoami.exe`;
  - can read its own executable;
  - is ended by the job past its memory;
  - reads a file sent to it, but not an inheritable handle of the parent's;
  - cannot connect to a listener on the loopback address. Only this test names
    `TcpListener` and `TcpStream`, each with an `expect` that gives this reason. In the
    sandbox Winsock itself does not start (`WSAStartup` fails with `WSASYSCALLFAILURE`), and the
    standard library panics on that, which the child counts as refused.
  - A handle value the child was not given ends it: strict handle checks raise
    `STATUS_INVALID_HANDLE`, which the stand-in counts as refused. A wrong value from oso ends
    the helper the same way, so it fails closed.


## Step 9c-2, as built

- **Images stay off on Windows.** oso's images host is still Unix-only, and
  `sandbox::SUPPORTED` stays false there until 9c-3, when oso starts the helper (the
  coordinator, 2026-12-08). Everything else the helper and the client need is built, and CI
  runs the real helper in the real sandbox.
- **`sandbox::enter` on Windows** shuts nothing in and checks, failing closed
  (`sandbox/windows.rs`):
  - the token is an AppContainer's, less privileged (LPAC), with no capability. LPAC and the
    capabilities go beyond the decision's list (the coordinator, 2026-12-08), as CI showed the
    helper runs so;
  - LPAC is read from the token's security attribute `WIN://NOALLAPPPKG`
    (`TokenSecurityAttributes`), which is what Windows marks it with, compared without case.
    On CI's Windows, `TokenIsLessPrivilegedAppContainer` failed with `ERROR_INVALID_PARAMETER`
    (87) and wrote nothing, so `enter` refused an LPAC helper (CI, 2026-12-08). The
    attributes' buffer holds pointers into itself; each pointer and length is checked to lie
    inside it, aligned, before it is read, and a missing attribute or a buffer that does not
    read so fails;
  - the buffer is the kernel's `TOKEN_SECURITY_ATTRIBUTES_INFORMATION` with
    `TOKEN_SECURITY_ATTRIBUTE_V1`s (`ntseapi.h`), declared in `sandbox/windows.rs` with the
    bindings' `UNICODE_STRING`, as the bindings leave them out, and their sizes and offsets are
    pinned for 64 and 32 bits. Each name is counted in bytes, not ended by a NUL, and read by
    its length: even, at most its maximum and 512 bytes. It was first read as
    `CLAIM_SECURITY_ATTRIBUTES_INFORMATION`, whose header is alike but whose attribute names
    its name with a bare pointer, 32 bytes to the kernel's 40 on x64: the first name's
    "pointer" was its length and lay outside the buffer, so the check failed closed (CI,
    2026-12-08);
  - the process is in a job, whose own limits have one active process, kill on close, death on
    an unhandled exception, a process memory limit and every UI restriction;
  - each mitigation is on, read back with `GetProcessMitigationPolicy`.

  The policies' structures come from the bindings. Their flags are bit fields, which the
  bindings leave out, so each bit is written from `winnt.h`, as the creation flags are from
  `winbase.h`. Two things show a wrong one:
  - unit tests: each creation flag is "always on" in a field of its own, and outside the
    sandbox each mitigation reads as off, so no check passes by reading nothing;
  - the stand-in: a child, started as the helper is, reads each check back and reports one row
    for each, so a wrong bit is a failing row in CI.

  The stand-in also proves LPAC by what it does: a file readable through ALL APPLICATION
  PACKAGES (`S-1-15-2-1`) is refused to it, and one readable through ALL RESTRICTED
  APPLICATION PACKAGES (`S-1-15-2-2`), the control, reads. An AppContainer's access is what
  both its user and its package SIDs are granted, so each file has two ACEs, read for the
  user's SID (from `TokenUser`, no name resolved) and read for its package SID, set with
  `SetEntriesInAclW` and `SetNamedSecurityInfoW`, protected from its directory's. With the
  package SID's ACE alone, both were refused (CI, 2026-12-08), which proved nothing.

  `sandbox::checks` gives each check by name, for the stand-in, and on Windows
  `sandbox::token_attributes` the token's security attributes' names, or which step of reading
  them stopped, for diagnosis and for the LPAC check, through the same bounds.
  `Profile::Fonts` fails on Windows: no PDFs there.
- **The channel's frame.** The messages are unchanged, and so is the protocol's version. On
  Windows a request's bytes are followed by the value of its handle in the helper, eight bytes,
  little endian; a reply by nothing. oso duplicates the section or the file just before it
  sends: `SharedMap::send_to`, or `helper_pipe::send_file` with read access alone.
- **Taking a handle.** The helper takes each value as the request's kind says: the section for
  the first message (`helper_pipe::take_section`, which refuses a null or pseudo handle), a
  disk file, checked, for any other (`take_file`). That is `oso-view`'s one `unsafe` block, in
  the Windows channel (the coordinator, 2026-12-08). `oso-view-helper` has
  `#![deny(unsafe_code)]`.
- **`Job::file` is a `std::fs::File`** on every system, not an `OwnedFd` (the coordinator,
  2026-12-08).
- **The file's identity.** `file_meta::stat_open` on Windows asks the handle alone
  (`GetFileInformationByHandle`): the volume's serial number for the device, the file's index
  for the inode, its size and when it was last written. The helper reads at an offset with
  `seek_read`, which moves the handle's offset; reading a whole file seeks to its start first.
- **The client.** The helper's start and its sends are in `client/helper.rs`, one version per
  system. On Windows it starts the helper with `spawn_sandboxed`, its job's memory limit at
  `Bounds::memory`; the rest of the client is the same on every system.
- **Tests on Windows** (`oso-view-helper/tests/helper/windows.rs`, from `helper.rs`, so no
  test target is added):
  - without pipes the helper stops with exit 2, and with pipes but no sandbox with exit 3;
  - through the client, it gives a picture's size and pixels;
  - in its sandbox it answers requests until the channel closes, refuses another protocol
    version with exit 5 and a second mapping with exit 4, and answers every format and the
    crafted files.

  The helper's in-process tests run there too. The client's own tests use shell stand-ins,
  so they stay Unix-only.
- **Random bytes on Windows.** `random::fill` was a stub there that refused, and the helper's
  tests name their files with it, so they could not run (CI, 2026-12-08). It now asks
  `BCryptGenRandom` for the system's preferred generator, in chunks of at most `u32::MAX`
  bytes, and a status other than success is an error that names it (the coordinator,
  2026-12-08). The workspace turns on windows-sys's `Win32_Security_Cryptography` for it; no
  crate is added. So `C-c C-d`'s draft-request id and a hosted session's id now work on
  Windows too: ADR 0127 has an erratum for it.

## Step 9c-3, as built

- **Images on Windows.** `sandbox::SUPPORTED` holds on Windows on x86_64 and aarch64, as on
  Linux (the coordinator, 2026-12-08); CI proves x86_64 only. oso's images host, the PDF
  commands it calls and the thumbnails' ids build on Unix and Windows; `images/none.rs` is left
  for a system with neither. PDFs stay macOS's: off it, a PDF's view says so before any helper
  is asked (ADR 0249).
- **Finding the helper.** oso looks for `oso-view-helper` with the system's suffix, `.exe` on
  Windows, beside its own canonical path. Windows' canonical paths are verbatim: a drive's,
  `\\?\C:\`, loses the prefix, which starting a process does not reliably take, and a share's,
  `\\?\UNC\`, or any other verbatim one, is refused, so no helper starts from a share rather
  than a guess at its plain spelling (the coordinator, 2026-12-08).
- **No Windows install (the coordinator, 2026-12-08).** Windows has none yet, and the person's
  docs still say it is not supported. Packaging is the rule only: the helper, built in a cargo
  invocation of its own with `oso-view-helper/helper`, sits beside `oso.exe`. `docs/dev/security.md`
  says so, with what persists, the profile and the executable's ACE, and a PowerShell snippet
  that removes the profile through `DeleteAppContainerProfile`, marked as not run.
- **Proof.** CI's `windows-latest` builds the host and runs its unit tests, among them the
  helper's path; the helper's own Windows tests start it through the client in its sandbox and
  get pixels back. What no CI job shows is oso itself opening a picture on Windows end to end:
  Windows has no e2e and no control socket.
