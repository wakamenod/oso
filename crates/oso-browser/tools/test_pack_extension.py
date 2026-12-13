"""The tests of pack-extension.py (ADR 0311), with throwaway keys openssl makes for each run in a
temporary directory, deleted after it.

    python3 -I -B -m unittest discover -s crates/oso-browser/tools
"""

import hashlib
import importlib.util
import io
import os
import struct
import subprocess
import tempfile
import unittest
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = importlib.util.spec_from_file_location("pack_extension", os.path.join(HERE, "pack-extension.py"))
pack_extension = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(pack_extension)


def fields(data):
    """The length-delimited fields of the protobuf `data`, as (number, value) pairs."""
    out, i = [], 0
    while i < len(data):
        tag, i = varint(data, i)
        length, i = varint(data, i)
        out.append((tag >> 3, data[i : i + length]))
        i += length
    return out


def varint(data, i):
    n, shift = 0, 0
    while True:
        byte = data[i]
        i += 1
        n |= (byte & 0x7F) << shift
        shift += 7
        if not byte & 0x80:
            return n, i


class Pack(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = os.path.join(self.tmp.name, "ext")
        os.makedirs(os.path.join(self.dir, "js"))
        os.makedirs(os.path.join(self.dir, ".git"))
        for name, text in [
            ("manifest.json", '{"name":"t","version":"1.0","manifest_version":3}'),
            ("js/a.js", "1;"),
            (".hidden", "x"),
            (".git/config", "x"),
        ]:
            with open(os.path.join(self.dir, name), "w") as f:
                f.write(text)
        self.key = self.make_key("rsa", ["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048"])
        self.out = os.path.join(self.tmp.name, "t.crx")

    def make_key(self, name, args):
        path = os.path.join(self.tmp.name, name + ".pem")
        subprocess.run(["openssl", *args, "-out", path], check=True, stderr=subprocess.DEVNULL)
        return path

    def refused(self, pattern, *args):
        with self.assertRaisesRegex(pack_extension.Refused, pattern):
            pack_extension.pack(*args)
        self.assertFalse(os.path.exists(self.out))

    def test_a_package_holds_one_rsa_proof_that_verifies_and_the_files_but_dot_files(self):
        ident = pack_extension.pack(self.dir, self.key, self.out)
        self.assertRegex(ident, "^[a-p]{32}$")
        self.assertFalse(os.path.exists(self.out + ".part"))
        data = open(self.out, "rb").read()
        self.assertEqual(data[:4], b"Cr24")
        version, length = struct.unpack("<II", data[4:12])
        self.assertEqual(version, 3)
        header, archive = data[12 : 12 + length], data[12 + length :]
        top = fields(header)
        self.assertEqual([number for number, _ in top], [2, 10000])
        proof = dict(fields(top[0][1]))
        key, signature = proof[1], proof[2]
        self.assertEqual(pack_extension.ident(key), ident)
        signed = top[1][1]
        self.assertEqual(signed, pack_extension.signed_data(key))
        self.assertEqual(dict(fields(signed))[1], hashlib.sha256(key).digest()[:16])
        public = os.path.join(self.tmp.name, "pub.der")
        with open(public, "wb") as f:
            f.write(key)
        sig = os.path.join(self.tmp.name, "sig")
        with open(sig, "wb") as f:
            f.write(signature)
        verified = subprocess.run(
            ["openssl", "dgst", "-sha256", "-verify", public, "-keyform", "DER", "-signature", sig],
            input=pack_extension.message(signed, archive),
            stdout=subprocess.DEVNULL,
        )
        self.assertEqual(verified.returncode, 0)
        names = zipfile.ZipFile(io.BytesIO(archive)).namelist()
        self.assertEqual(names, ["js/a.js", "manifest.json"])
        # The same tree packs the same archive.
        self.assertEqual(pack_extension.archive_of(self.dir), archive)

    def test_a_key_or_an_out_inside_the_directory_is_refused(self):
        inner = os.path.join(self.dir, "key.pem")
        os.link(self.key, inner)
        self.refused("inside", self.dir, inner, self.out)
        self.refused("inside", self.dir, self.key, os.path.join(self.dir, "t.crx"))
        self.refused("inside", self.dir, self.dir, self.out)

    def test_a_link_and_a_missing_manifest_are_refused(self):
        os.symlink(self.key, os.path.join(self.dir, "js", "k"))
        self.refused("is a link", self.dir, self.key, self.out)
        os.unlink(os.path.join(self.dir, "js", "k"))
        os.symlink(self.tmp.name, os.path.join(self.dir, "up"))
        self.refused("is a link", self.dir, self.key, self.out)
        os.unlink(os.path.join(self.dir, "up"))
        os.unlink(os.path.join(self.dir, "manifest.json"))
        self.refused("no manifest.json", self.dir, self.key, self.out)
        self.refused("no directory", os.path.join(self.tmp.name, "none"), self.key, self.out)

    def test_an_ec_key_and_a_part_left_over_are_refused(self):
        ec = self.make_key("ec", ["genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256"])
        self.refused("no RSA key", self.dir, ec, self.out)
        open(self.out + ".part", "w").close()
        self.refused("earlier run", self.dir, self.key, self.out)
        self.assertTrue(os.path.exists(self.out + ".part"))


if __name__ == "__main__":
    unittest.main()
