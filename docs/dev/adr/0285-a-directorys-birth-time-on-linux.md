# 0285. A directory's birth time on Linux

- Status: Accepted (the author, 2026-12-12)
- Date: 2026-12-12

## Context

oso keeps some directories in its records by their path and identity, so that one deleted and
made again at its path is not taken for the one it knew
([ADR 0204](0204-a-directorys-identity-that-a-restart-keeps.md)): trusted roots
([ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md)), a space's own
directory and its repositories ([ADR 0136](0136-issue-spaces.md)), and the directories a session
also reads ([ADR 0121](0121-agent-sessions-and-spaces.md)).

On Linux the identity was the device and inode. ext4 gives a removed directory's inode to the
next one made, often at once, so a directory deleted and made again at its path took the old
one's identity. CI showed it: a space's directory made again would have been moved into
`.deleted` as the one oso made
([ADR 0275](0275-finishing-a-space-landed-work-leftovers-and-one-question.md)). The same held
for a trusted root and a space's member. ADR 0204 left this as a follow-up.

Linux's `statx` gives a file's birth time on ext4 (256-byte inodes, the default), btrfs, XFS
(v5) and recent tmpfs. `std`'s `Metadata::created()` reads it with `statx`, so it needs no new
dependency and no `unsafe`. The kernel stamps a new inode from its coarse clock, which moves
one tick at a time (1 to 10 ms), so two directories made within one tick share a birth time.

## Decision

- **On Linux a record keeps a directory's device, inode and birth time**, read from one
  `symlink_metadata`: `DirIdentity::Born { device, inode, born }`, `born` in nanoseconds since
  the Unix epoch. A file system that gives no birth time, or one before the epoch, keeps the
  device and inode, as before. macOS keeps its volume's identity, and Windows the path alone.
- **A kept identity is compared in its own kind** (ADR 0204): a birth time's by the device,
  inode and birth time `std` gives now, of a directory. One whose birth time cannot be read now
  is not the directory kept.
- **`trusted-projects` writes it as `<path>\tdev=<n> ino=<n> born=<n>`**, digits alone.
- **The `spaces` and `sessions` files write the birth time under keys of their own**, `born`
  (a member's, a read directory's) and `directory_born` (a space's directory), as a number,
  beside the device and inode under the old keys, `identity` and `directory_identity`, which a
  build before this one reads. Together they make one `Born`. A birth time beside a volume's
  identity, which no build writes, makes the line unreadable.
- **A record of a device and inode is migrated once on Linux**, as ADR 0204 migrates one on
  macOS, by the same threads (`oso-trust-rekey`, `oso-sessions-rekey`): it takes its
  directory's birth time when the directory at its path is a directory, no link, of the same
  device and inode, with a birth time. One that does not qualify keeps what it had. A path of
  another machine's share or the automounter's is not looked at.

## Changes to accepted ADRs

- [ADR 0204](0204-a-directorys-identity-that-a-restart-keeps.md): "Linux keeps the device and
  inode": Linux keeps the device, inode and birth time where the file system gives one, and the
  birth-time follow-up is done. Its one migration also runs on Linux, as above.
- [ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md), Q5: a Linux root's
  line also holds its birth time.
- [ADR 0136](0136-issue-spaces.md): a member's kept identity is replaced only by the migrations
  of ADR 0204 and this ADR, with the same directory's identity in its new form.
- [ADR 0121](0121-agent-sessions-and-spaces.md): the directories a session's record also reads
  keep the same identity, and are migrated with the spaces.

## Consequences

- A directory deleted and made again at its path on Linux more than one clock tick later is
  another directory, so a trusted root, a space's directory or member and a session's read
  directory made again are refused, as on macOS.
- One removed and made again within one tick (1 to 10 ms), as a script's `rmdir` then `mkdir`
  may, can take both the inode and the birth time, and is still taken for the one kept.
- The migration takes the directory at a record's path as it is at the first start of this
  build. One replaced before then is taken, as every build before this one took it, and is
  known by its birth time from then on.
- A build before this one reads a `born=` line as one it cannot read, which trusts nothing, and
  drops it when it next writes the file; a root it dropped is trusted again with
  `trust-project`. It writes spaces and sessions without the birth keys, and this build migrates
  them again.
- A file system without birth times (older tmpfs, some network file systems) keeps the weak
  identity.
- Each look reads the birth time from the `statx` that `symlink_metadata` already makes.
- Follow-ups, not approved:
  - The inode's generation number (`ioctl` `FS_IOC_GETVERSION`), which ext4, XFS and btrfs
    change each time they give an inode again, would close the one-tick gap. It needs an
    `unsafe` call in `oso-platform`, an opening of each directory, and a third field in the
    records.
  - Linux's `st_dev` can still change at boot (btrfs subvolumes, device-mapper, NVMe order);
    keeping `statfs`'s `f_fsid` stays a follow-up of ADR 0204.

## Alternatives considered

- **Add an optional birth time to `DirIdentity::Device`.** One variant fewer, but a record
  without one would compare as before everywhere, and each match on `Device` would change
  without the compiler pointing at it.
- **No migration: keep old records as they are, and make new ones with a birth time.** No
  writes, but every Linux trusted root and space would read as another directory once its
  fresh identity had a birth time, unless the old kind kept comparing by device and inode,
  which keeps the hole for every record made before this build.
- **Fall back to the device and inode when a kept birth time cannot be read now.** Nothing is
  refused after a kernel or file system change, but the check would be the weak one again.
- **ctime with a marker file in the directory.** ctime changes with every entry added or
  removed, and oso writes nothing into a person's repository.
