"""Makes the CRX3 packages oso-browser's extension tests use (ADR 0206, B5; ADR 0311).

    python3 -I make.py <new empty directory> [own]

It makes, with openssl, a developer's RSA key and a stand-in publisher's P-256 key in that
directory, which are not kept in the repository, and signs a small archive as version 1.2.3
(test.crx), 1.2.4 (test-1.2.4.crx, which asks for `tabs` too) and 1.2.5 (test-keyed.crx,
whose manifest names a `key` of its own, which oso refuses), and oso's dev-only probe from
`probe/` (probe.crx, with a developer key of its own), as Chromium's CRX3 format
has it: every proof signs "CRX3 SignedData\\0", the signed header's length (little-endian, 32
bits), the signed header, and the archive. It prints the extension's ID and the publisher key's
SHA-256, which `testing.rs` names. Run again with the same directory, it keeps the keys.

It also makes the person's own extension's packages (ADR 0311), with a developer key of their
own and no publisher's proof: own.crx (version 2.0.0, asking for native messaging and every
host, files among them) and own-keyed.crx (2.0.1, whose manifest names its developer key, as a
developer keeps an ID). With `own`, it makes only these, so that the others and their IDs stay.
It prints their ID too.
"""

import base64
import hashlib
import io
import os
import struct
import subprocess
import sys
import zipfile

OUT = sys.argv[1]
ONLY_OWN = sys.argv[2:] == ["own"]


def run(*args):
    subprocess.run(args, check=True, cwd=OUT, stderr=subprocess.DEVNULL)


def path(name):
    return os.path.join(OUT, name)


for name in ["dev", "probe", "own"]:
    if not os.path.exists(path(name + ".pem")):
        run("openssl", "genrsa", "-out", name + ".pem", "2048")
    run("openssl", "rsa", "-in", name + ".pem", "-pubout", "-outform", "DER", "-out", name + ".spki")
if not os.path.exists(path("pub.pem")):
    run("openssl", "ecparam", "-name", "prime256v1", "-genkey", "-noout", "-out", "pub.pem")
run("openssl", "ec", "-in", "pub.pem", "-pubout", "-outform", "DER", "-out", "pub.spki")
DEV = open(path("dev.spki"), "rb").read()
PUB = open(path("pub.spki"), "rb").read()
OWN = open(path("own.spki"), "rb").read()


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


def sign(archive, name, developer="dev", publisher=True):
    dev_key = open(path(developer + ".spki"), "rb").read()
    signed = field(1, hashlib.sha256(dev_key).digest()[:16])
    message = b"CRX3 SignedData\x00" + struct.pack("<I", len(signed)) + signed + archive
    open(path("message"), "wb").write(message)
    run("openssl", "dgst", "-sha256", "-sign", developer + ".pem", "-out", "dev.sig", "message")
    dev_sig = open(path("dev.sig"), "rb").read()
    header = field(2, field(1, dev_key) + field(2, dev_sig))
    if publisher:
        run("openssl", "dgst", "-sha256", "-sign", "pub.pem", "-out", "pub.sig", "message")
        pub_sig = open(path("pub.sig"), "rb").read()
        header += field(3, field(1, PUB) + field(2, pub_sig))
    header += field(10000, signed)
    package = b"Cr24" + struct.pack("<II", 3, len(header)) + header + archive
    open(path(name), "wb").write(package)


def build(version, permissions, name, key=""):
    manifest = (
        '{"name":"oso test","version":"%s","manifest_version":3,%s'
        '"action":{"default_popup":"popup.html"},"options_page":"options.html",'
        '"permissions":%s,"host_permissions":["<all_urls>"]}' % (version, key, permissions)
    )
    archive = io.BytesIO()
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("manifest.json", manifest)
        z.writestr("popup.html", "<p>popup</p>")
        z.writestr("options.html", "<p>options</p>")
        z.writestr("js/a.js", "1;")
    sign(archive.getvalue(), name)


def ident(key):
    return "".join(chr(ord("a") + int(c, 16)) for c in hashlib.sha256(key).digest()[:16].hex())


def build_probe():
    """oso's dev-only probe, from `probe/`, with a developer key of its own."""
    here = os.path.join(os.path.dirname(os.path.abspath(__file__)), "probe")
    archive = io.BytesIO()
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
        for name in sorted(os.listdir(here)):
            z.write(os.path.join(here, name), name)
    sign(archive.getvalue(), "probe.crx", "probe")


def build_own(version, name, key=""):
    """The person's own extension (ADR 0311): signed by its developer key alone."""
    manifest = (
        '{"name":"oso own","version":"%s","manifest_version":3,%s'
        '"action":{"default_popup":"popup.html"},'
        '"permissions":["storage","nativeMessaging"],'
        '"optional_permissions":["nativeMessaging","tabs"],'
        '"host_permissions":["<all_urls>","file:///*"],'
        '"content_scripts":[{"matches":["<all_urls>"],"js":["c.js"]}]}' % (version, key)
    )
    archive = io.BytesIO()
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("manifest.json", manifest)
        z.writestr("popup.html", "<p>own</p>")
        z.writestr("c.js", "1;")
    sign(archive.getvalue(), name, "own", publisher=False)


print("own", ident(OWN))
build_own("2.0.0", "own.crx")
build_own("2.0.1", "own-keyed.crx", '"key":"%s",' % base64.b64encode(OWN).decode())
if not ONLY_OWN:
    print("id", ident(DEV))
    print("probe", ident(open(path("probe.spki"), "rb").read()))
    print("publisher", hashlib.sha256(PUB).hexdigest())
    build("1.2.3", '["storage"]', "test.crx")
    build("1.2.4", '["storage","tabs"]', "test-1.2.4.crx")
    build("1.2.5", '["storage"]', "test-keyed.crx", '"key":"QUJD",')
    build_probe()
