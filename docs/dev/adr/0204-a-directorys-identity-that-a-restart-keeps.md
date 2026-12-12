# 0204. A directory's identity that a restart keeps

- Status: Accepted (the author, 2026-11-30), amended by 0285
- Date: 2026-11-30

## Context

oso keeps some directories in its records by their path and their device and inode, so that
one deleted and made again at the same path, or put in another's place, is not taken for the
one it knew:

- `trusted-projects` keeps each trusted root so
  ([ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md), Q5).
- The `spaces` file keeps each space's own directory and each of its repositories so
  ([ADR 0136](0136-issue-spaces.md)); a member's kept identity is never replaced.
- The `sessions` file keeps the directories a session also reads so
  ([ADR 0121](0121-agent-sessions-and-spaces.md), as ADR 0136 step 4b has it).

macOS numbers its volumes as it mounts them, so a restart of the machine can give the same disk
another device number (`st_dev`); the inode stays. After one such restart every space's
orchestrator was refused ("space directory replaced: … is not the directory oso made"), and the
trusted projects read as restricted. The only remedy was to edit the records by hand.

`statfs`'s `f_fsid` does not help: on macOS its first word is `st_dev`. The volume's UUID
(`getattrlist`'s `ATTR_VOL_UUID`) is kept across restarts, and can be read from an open
directory (`fgetattrlist`) on any directory of the volume. APFS never gives an inode number
twice, so a volume's UUID and an inode name one directory.

## Decision

- **On macOS a record keeps a directory's volume UUID and inode**, both read from one opening
  of the directory, which must be a directory and no link
  (`oso_platform::file_meta::volume_identity`), on APFS only: a FAT or exFAT volume makes a
  directory's inode of where it lies, so one made again there could take it. Another volume,
  one with no UUID, and a directory the look cannot open (one that can be gone through but not
  read) keep the device and inode, as before, and never no identity, which counts as a system
  that has none. Linux keeps the device and inode, and Windows the path alone, as before.
- **The identity is a type of its own**, `oso_core::project::DirIdentity`: `Volume { volume,
  inode }` or `Device { device, inode }`. `RootIdentity::identity` and `Project::identity` give
  it, and `TrustList::roots` the lines as kept, for the host to find those to migrate. A kept
  identity is compared in its own kind: a device's by the device and inode `std`
  gives, a volume's by a look at the volume. What one run compares within itself, a file's
  device and inode, stays as it was.
- **`trusted-projects` writes a volume's line as `<path>\tvol=<uuid> ino=<n>`**, the UUID in
  lowercase hexadecimal, hyphenated `8-4-4-4-12`, and in no other spelling, as
  `oso_core::project::uuid_text` writes it and `parse_uuid` reads it, for every record. A
  device's line is read and written as before.
- **The `spaces` and `sessions` files write a volume's identity under keys of their own**,
  `volume` (a member's, a read directory's) and `directory_volume` (a space's directory), as
  `{"uuid": "<uuid>", "inode": <n>}`. They also write the device and inode under the old keys,
  `identity` and `directory_identity`, with the device the identity was read on, as ADR 0159
  writes a `title` beside `description`: a build before this one reads those, and would leave
  out, and then drop, a space or session it could not read whole. Where both are, the volume's
  counts.
- **A record of a device and inode is migrated once**, on macOS, as it is read: each one takes
  its directory's volume identity when the directory at its path is a directory, no link, of
  the same inode, on an APFS volume, and either on the same device still (the very directory,
  a mount point or not) or, as a restart may have renumbered the volume, on its parent's device
  (no mount point) on the volume that holds the home directory: another volume mounted there or
  anywhere on the way could hold any inode. A path of another machine's share or the
  automounter's (`/net`, `/Network`, ADR 0161's `far`) is not looked at. One that does not
  qualify keeps what it had: a fresh identity on APFS is a volume's, so it then trusts or
  checks as nothing until it is trusted, or added, again.
  - `trusted-projects`: the `oso-trust` thread looks on a thread of its own, `oso-trust-rekey`,
    at each line once a run, and makes a `TrustChange::Migrate { root, to }` for each that
    qualifies, as it makes a person's change: only while the file still has that very line. It
    waits for the look up to 250 ms before it hands the record over, so that no root reads as
    untrusted for a moment; past that, the lines are migrated when the look answers. A migration
    that cannot be made, as in a file that is a link, which oso never writes, is logged, not
    said: no person asked for it.
  - `spaces` and `sessions`: the sessions worker's recall looks on a thread of its own,
    `oso-sessions-rekey`, waits up to 500 ms, puts the volume identities in place, and writes
    each file that changed at once. A look that does not answer in time is made again at the
    next start.
  - This is the one way a member's kept identity is replaced: by the same directory's identity
    in its new form.
- **A build before this one and `trusted-projects`:** it reads a `vol=` line as one it cannot
  read, which trusts nothing, and drops it when it next writes the file. A root it dropped is
  trusted again with `trust-project`. Writing a second line in the old form beside each was
  rejected: it would double the file a person reads and edits.

## Consequences

- A restart of the machine no longer refuses a space's orchestrator or untrusts a project. The
  first start of this build migrates the records written before it, which is also the remedy for
  those a restart already broke.
- A directory deleted and made again at its path, or a tree copied to another machine, is still
  another directory: a new inode, or another volume.
- The migration takes a record whose device changed by its inode alone, once, and only on the
  home directory's volume. APFS never reuses an inode, so another directory there cannot
  qualify, and a mount point is refused. A root on another volume whose device a restart
  changed is not migrated, and is trusted, or added to its space, again. The records are files this user's processes can write (security.md), so the identity
  tells apart a directory replaced by mistake or by another user, not one this user's own
  processes replaced.
- Each look at a kept volume identity opens the directory once, on a worker, never on the UI
  thread.
- An older build run beside this one drops migrated lines from `trusted-projects` when it writes
  it, and writes spaces and sessions without the volume keys, which this build migrates again.
- Follow-ups: Linux, whose `st_dev` can also change at boot (btrfs subvolumes, device-mapper,
  NVMe order), could keep `statfs`'s `f_fsid` where a file system derives it from its UUID
  (ext4, btrfs), with `statx`'s birth time, as ext4 reuses inodes. Windows could keep its volume
  serial number and 128-bit file ID (`FileIdInfo`), which needs `windows-sys`. Both wait for a
  later step.

## Alternatives considered

- **Keep the device and inode, and compare the inode and birth time alone on macOS.** No new
  call, but two volumes can share an inode, and `trusted-projects` would still change form to
  hold the birth time.
- **Ask the person when only the device changed.** Nothing weaker, but every space and project
  asks after each restart that renumbers the volume, one question each.
- **Migrate only a record whose device still matches.** No record is taken by its inode alone,
  but the records a restart already broke stay broken, which is the bug.
- **Write the trust file's old line beside the new one** for older builds: rejected above.

## Changes to accepted ADRs

- [ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md), "The record is a
  file oso writes" and "A project is trusted when its root's path and its device and inode are
  both in the file" (Q5): on macOS the root's volume UUID and inode, as above; a line of a
  device and inode is migrated once.
- [ADR 0136](0136-issue-spaces.md), "A member repository", "A space's directory is fixed when
  the space is made" and "a member's kept device and inode are never replaced": the identity is
  the one above; it is replaced only by the migration, with the same directory's identity in its
  new form.
- [ADR 0121](0121-agent-sessions-and-spaces.md): the directories a session's record also reads
  keep the same identity, and are migrated with the spaces.
- [ADR 0161](0161-an-orchestrator-adds-a-repository-to-its-space.md): a repository's "device
  and inode" (a member already, the home directory by another name, what a refusal is kept
  for) is its identity as above.
- [ADR 0163](0163-reviews-in-a-space.md): a review's repository is found again by its identity as
  above.
