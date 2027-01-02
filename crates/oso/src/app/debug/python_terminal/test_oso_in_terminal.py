"""The file that runs debugpy's launcher in a terminal of oso's, with a launcher of this test's (ADR 0371). No debugpy is here."""
import fcntl
import json
import os
import pty
import struct
import subprocess
import sys
import tempfile
import termios
import time
import unittest
from pathlib import Path

FILE = Path(__file__).with_name("oso_in_terminal.sh")
# As debugpy's launcher does it: the program leads a group of its own in the terminal's foreground.
LAUNCHER = """
import os, signal, subprocess, sys
def first():
    os.setpgrp()
    was = signal.signal(signal.SIGTTOU, signal.SIG_IGN)
    tty = os.open("/dev/tty", os.O_RDWR); os.tcsetpgrp(tty, os.getpgrp()); os.close(tty)
    signal.signal(signal.SIGTTOU, was)
sys.exit(subprocess.Popen([sys.executable, *sys.argv[sys.argv.index("--") + 1:]], preexec_fn=first).wait())
"""
PROGRAM = """
import json, os, signal, sys
signal.signal(signal.SIGWINCH, lambda *_: print("size", *os.get_terminal_size()[::-1], flush=True))
print(json.dumps({"argv": sys.argv[1:], "tty": [os.isatty(end) for end in (0, 1, 2)], "left": [name for name in os.environ if name.startswith("OSO_DEBUG_")],
                  "open": [end for end in range(3, 50) if os.path.exists(f"/dev/fd/{end}") and end != 3], "cwd": os.getcwd()}), flush=True)
try:
    print("hello", input(), flush=True)
    input()
except KeyboardInterrupt:
    print("interrupted", flush=True)
"""


class InTerminal(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        here = Path(self.dir.name).resolve()
        (here / "launcher.py").write_text(LAUNCHER)
        (here / "pro gram.py").write_text(PROGRAM)
        self.here, self.seen, self.child = here, b"", None
        self.master, self.slave = pty.openpty()
        fcntl.ioctl(self.master, termios.TIOCSWINSZ, struct.pack("HHHH", 20, 70, 0, 0))

    def started(self, python=sys.executable):
        env = {**os.environ, "OSO_DEBUG_PYTHON": python, "OSO_DEBUG_TERMINAL": os.ttyname(self.slave)}
        # The adapter's own streams carry its messages: nothing of the program may come there.
        self.child = subprocess.Popen(["/bin/sh", FILE, self.here / "launcher.py", "12345", "--", self.here / "pro gram.py", "a b", "--x=$HOME"],
                                      env=env, cwd=self.here, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.until(b"}\r\n")
        os.close(self.slave)
        self.slave = None

    def tearDown(self):
        for end in (self.slave, self.master):
            if end is not None:
                os.close(end)
        if self.child is not None:
            self.child.communicate(timeout=20)
        self.dir.cleanup()

    def reads(self):
        """Reads what is there; whether the terminal goes on."""
        os.set_blocking(self.master, False)
        try:
            self.seen += os.read(self.master, 4096)
        except BlockingIOError:
            time.sleep(0.01)
        except OSError:
            return False
        return True

    def until(self, wanted):
        end = time.monotonic() + 20
        while wanted not in self.seen:
            self.assertLess(time.monotonic(), end, self.seen)
            if not self.reads():
                break
        self.assertIn(wanted, self.seen)

    def test_the_program_has_the_terminal_and_its_words_and_nothing_of_oso_s(self):
        self.started()
        said = json.loads(self.seen.split(b"\r\n")[0])
        self.assertEqual(said["argv"], ["a b", "--x=$HOME"])
        self.assertEqual(said["tty"], [True] * 3)
        self.assertEqual(said["left"], [])
        self.assertEqual(said["open"], [])
        self.assertEqual(Path(said["cwd"]), self.here)
        os.write(self.master, b"tama\n")
        self.until(b"hello tama")
        fcntl.ioctl(self.master, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 90, 0, 0))
        self.until(b"size 30 90")
        # `^C` reaches the program and not its launcher, which waits for it.
        os.write(self.master, b"\x03")
        self.until(b"interrupted")
        self.assertEqual(self.child.wait(20), 0)
        self.assertEqual(self.child.communicate(), (b"", b""))

    def test_a_terminal_that_closes_ends_the_program(self):
        self.started()
        os.close(self.master)
        self.master = None
        self.assertNotEqual(self.child.wait(20), 0)

    def one_that_fails(self, python=sys.executable, **how):
        env = {**os.environ, "OSO_DEBUG_PYTHON": python, "OSO_DEBUG_TERMINAL": os.ttyname(self.slave), **how.pop("env", {})}
        child = subprocess.Popen(["/bin/sh", FILE, self.here / "launcher.py", "1", "--", self.here / "pro gram.py"], env=env,
                                 stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **how)
        # It ends only once its words were read, as oso reads them.
        end = time.monotonic() + 20
        while child.poll() is None:
            self.assertLess(time.monotonic(), end, self.seen)
            self.reads()
        said = child.communicate()
        self.assertNotEqual(child.returncode, 0)
        self.assertEqual(said[0], b"")
        return said[1].decode()

    def test_without_a_session_of_its_own_it_says_why_in_the_terminal(self):
        # One that leads a session already cannot begin another.
        self.assertEqual(self.one_that_fails(start_new_session=True), "")
        self.until(b"The program cannot have its terminal: [Errno 1]")

    def test_a_python_that_cannot_begin_says_why_in_the_terminal(self):
        # As one that is too old does, which does not know `-I`.
        old = self.here / "old"
        old.write_text('#!/bin/sh\necho "Unknown option: $1" >&2\nexit 2\n')
        old.chmod(0o700)
        self.assertEqual(self.one_that_fails(str(old)), "")
        self.until(b"Unknown option: -I")
        self.assertEqual(self.one_that_fails(str(self.here / "missing")), "")
        self.until(b"missing")

    def test_without_the_terminal_nothing_runs(self):
        self.assertIn("nowhere", self.one_that_fails(env={"OSO_DEBUG_TERMINAL": "/dev/nowhere"}))

    def test_a_python_that_is_a_script_before_the_real_one_works_too(self):
        shim = self.here / "shim"
        shim.write_text(f'#!/bin/sh\nexec "{sys.executable}" "$@"\n')
        shim.chmod(0o700)
        self.started(str(shim))
        self.assertEqual(json.loads(self.seen.split(b"\r\n")[0])["left"], [])


if __name__ == "__main__":
    unittest.main()
