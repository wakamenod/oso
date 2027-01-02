#!/bin/sh
# Runs debugpy's launcher in a terminal of oso's (ADR 0371). The adapter starts this file in place of a Python, with the
# launcher's file and words. It begins a session of its own, makes the terminal that oso named its controlling one, and becomes
# the real Python with the same words. The two names that oso gave it go no further. It reads and writes no file.
# What goes wrong before that is said in the terminal: debugpy's adapter drops it.
exec "$OSO_DEBUG_PYTHON" -I -c '
import fcntl, os, sys, termios
python, name = os.environ.pop("OSO_DEBUG_PYTHON"), os.environ.pop("OSO_DEBUG_TERMINAL")
try:
    os.setsid()
    terminal = os.open(name, os.O_RDWR)
    fcntl.ioctl(terminal, termios.TIOCSCTTY, 0)
except OSError as why:
    sys.exit("The program cannot have its terminal: %s" % why)
for end in (0, 1, 2):
    os.dup2(terminal, end)
if terminal > 2:
    os.close(terminal)
os.execv(python, [python] + sys.argv[1:])
' "$@" 2> "$OSO_DEBUG_TERMINAL"
