"""Packs the person's own extension as a CRX3 package signed with their key (ADR 0311).

    python3 -I -B pack-extension.py DIR KEY OUT

`just pack-extension DIR KEY OUT` runs it. It zips DIR (its regular files and directories,
none whose name starts with `.`, as Chromium's packer leaves them out; a link or any other kind
of file is refused), signs the package with KEY, an RSA private key in a PEM file, writes OUT
whole through `OUT.part`, and prints the ID the key gives, as `id <32 letters>`.

The key is handed to `openssl` by its path alone: this never opens, reads, prints, copies or
keeps it, and `openssl` asks for its passphrase itself, once for the public key and once for
the signature. Nothing is written but OUT: the message and the signature go through pipes. A
KEY or an OUT inside DIR is refused, so a key is never packed.

The package is as Chromium's CRX3 format has it: one RSA proof by the developer key, which
signs "CRX3 SignedData\\0", the signed header's length (little-endian, 32 bits), the signed
header, and the archive; no publisher's proof, which only the Chrome Web Store adds.
"""

import hashlib
import io
import os
import stat
import struct
import subprocess
import sys
import zipfile

# The DER of rsaEncryption's OID, 1.2.840.113549.1.1.1, as a public key's algorithm names it.
RSA_OID = bytes.fromhex("06092a864886f70d010101")


class Refused(Exception):
    """Why nothing was packed, in words for the person."""


def varint(n):
    out = b""
    while True:
        low, n = n & 0x7F, n >> 7
        if n:
            out += bytes([low | 0x80])
        else:
            return out + bytes([low])


def field(number, data):
    return varint(number << 3 | 2) + varint(len(data)) + data


def ident(key):
    """The extension's ID the public key `key` (DER) gives: 32 letters `a` to `p`."""
    return "".join(chr(ord("a") + int(c, 16)) for c in hashlib.sha256(key).digest()[:16].hex())


def signed_data(key):
    """The signed header for the public key `key`: its ID's 16 bytes."""
    return field(1, hashlib.sha256(key).digest()[:16])


def message(signed, archive):
    """What every proof signs."""
    return b"CRX3 SignedData\x00" + struct.pack("<I", len(signed)) + signed + archive


def package(archive, signed, rsa_proofs=(), ecdsa_proofs=()):
    """The CRX3 package of `archive`, with each proof a (public key, signature) pair."""
    header = b""
    for key, signature in rsa_proofs:
        header += field(2, field(1, key) + field(2, signature))
    for key, signature in ecdsa_proofs:
        header += field(3, field(1, key) + field(2, signature))
    header += field(10000, signed)
    return b"Cr24" + struct.pack("<II", 3, len(header)) + header + archive


def archive_of(directory):
    """The zip of `directory`'s regular files, in a fixed order, none named from `.`."""
    files = []
    for root, dirs, names in os.walk(directory):
        dirs[:] = sorted(d for d in dirs if not d.startswith("."))
        for name in dirs:
            full = os.path.join(root, name)
            if not stat.S_ISDIR(os.lstat(full).st_mode):
                raise Refused("%s is a link: only files and directories are packed" % full)
        for name in sorted(names):
            if name.startswith("."):
                continue
            full = os.path.join(root, name)
            mode = os.lstat(full).st_mode
            if not stat.S_ISREG(mode):
                kind = "a link" if stat.S_ISLNK(mode) else "no regular file"
                raise Refused("%s is %s: only files and directories are packed" % (full, kind))
            files.append(os.path.relpath(full, directory))
    if "manifest.json" not in files:
        raise Refused("%s has no manifest.json at its top" % directory)
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name in sorted(files):
            info = zipfile.ZipInfo(name.replace(os.sep, "/"), date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            with open(os.path.join(directory, name), "rb") as f:
                z.writestr(info, f.read())
    return out.getvalue()


def openssl(args, data=b""):
    """`openssl` with `args`, `data` on its input: its output. It asks on the terminal for a
    passphrase itself."""
    done = subprocess.run(["openssl", *args], input=data, stdout=subprocess.PIPE)
    if done.returncode != 0:
        raise Refused("openssl %s did not succeed" % args[0])
    return done.stdout


def inside(path, directory):
    path, directory = os.path.realpath(path), os.path.realpath(directory)
    return path == directory or path.startswith(directory.rstrip(os.sep) + os.sep)


def write_whole(out, data):
    """Writes `data` to `out` through `out.part`, so that `out` is whole or as it was."""
    part = out + ".part"
    try:
        fd = os.open(part, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
    except FileExistsError:
        raise Refused("%s is there from an earlier run: remove it first" % part) from None
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
        os.rename(part, out)
    except BaseException:
        os.unlink(part)
        raise


def pack(directory, key, out):
    """Packs `directory` as `out`, signed with the key at `key`: the ID it gives."""
    if not os.path.isdir(directory):
        raise Refused("%s is no directory" % directory)
    if inside(key, directory):
        raise Refused("the key %s is inside %s, which would pack it" % (key, directory))
    if inside(out, directory):
        raise Refused("%s is inside %s, which the next pack would hold" % (out, directory))
    archive = archive_of(directory)
    public = openssl(["pkey", "-in", key, "-pubout", "-outform", "DER"])
    if RSA_OID not in public[:32]:
        raise Refused("the key %s is no RSA key, as an extension's developer key is" % key)
    signed = signed_data(public)
    signature = openssl(["dgst", "-sha256", "-sign", key], message(signed, archive))
    write_whole(out, package(archive, signed, rsa_proofs=[(public, signature)]))
    return ident(public)


def main(argv):
    if len(argv) != 4:
        print("usage: pack-extension.py DIR KEY OUT", file=sys.stderr)
        return 2
    try:
        print("id", pack(argv[1], argv[2], argv[3]))
    except Refused as why:
        print("error: %s; nothing was packed" % why, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
