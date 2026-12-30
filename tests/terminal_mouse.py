"""Exercise the real Unix terminal driver with xterm mouse reports."""
import errno
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import signal
import struct
import sys
import tempfile
import termios
import time


def exchange(fd, data, marker):
    if data:
        os.write(fd, data)
    deadline = time.monotonic() + 8
    received = bytearray()
    while time.monotonic() < deadline:
        if select.select([fd], [], [], 0.1)[0]:
            chunk = os.read(fd, 65536)
            if not chunk:
                break
            received.extend(chunk)
        elif marker in received:
            return received
    assert marker in received, (data, marker, received[-300:])
    return received


def click(x, y, button=0):
    return f"\033[<{button};{x};{y}M\033[<{button};{x};{y}m".encode()


def verify(binary, root):
    env = dict(os.environ, TERM="xterm-256color", COLORTERM="truecolor")
    env.pop("NO_COLOR", None)
    for name in ("OCS_CACHE_DIR", "OCS_DATA_DIR", "OPENCODE_DATA", "CLAUDE_CONFIG_DIR",
                 "CODEX_HOME", "ANTIGRAVITY_DATA"):
        env[name] = str(root)
    config = root / "config.toml"
    env["OCS_CONFIG"] = str(config)
    mock = root / "mock"
    mock.write_text('#!/bin/sh\nprintf "%s" "$*" > clicked\n')
    mock.chmod(0o700)
    config.write_text(f'[ui]\nlang="en"\n[binaries]\nclaude={json.dumps(str(mock))}\n')
    (root / "projects").mkdir()
    for i in range(2):
        (root / "projects" / f"{i}.jsonl").write_text(json.dumps({
            "type": "user", "sessionId": f"test-{i}", "cwd": str(root),
            "timestamp": "2026-01-01T00:00:00Z", "message": {"content": f"Example {i}"},
        }))

    pid, fd = pty.fork()
    if pid == 0:
        fcntl.ioctl(1, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 120, 0, 0))
        os.execve(binary, [binary], env)
    try:
        initial = exchange(fd, b"", b"\033[?1006h")
        assert b"\033[?1002h" in initial
        # At 120 columns the Codex mark occupies columns 74 through 89.
        exchange(fd, click(80, 4), "█".encode())
        # Claude tab via legacy coordinates. Collapse and expand the project.
        exchange(fd, b"\033[M" + bytes([32, 32 + 60, 32 + 10]), b"Example")
        exchange(fd, click(4, 15), "▶".encode())
        exchange(fd, click(4, 15), "▼".encode())
        # Drag from column 51 to 73 and use the relocated sort button.
        exchange(fd, b"\033[<0;51;22M\033[<32;73;22M\033[<0;73;22m", b"Newest")
        # Ratatui only rewrites "Old"/"New" and the arrow, skipping "est".
        exchange(fd, click(68, 14), b"Old")
        exchange(fd, click(68, 14), b"New")
        exchange(fd, click(9, 17, 2), b"transcript")
        exchange(fd, click(10, 21), b"\033[?25h")
        exchange(fd, b"\033[19~", b"\033[?1002l")
        exchange(fd, b"\033[19~", b"\033[?1002h")
        exchange(fd, b"\033", b"\033[?25l")
        # Row 2 still launches the selected session in the isolated mock CLI.
        resumed = exchange(fd, click(9, 17) * 2, b"Session closed")
        assert b"\033[?1006l" in resumed and b"\033[?1006h" in resumed
        assert (root / "clicked").read_text() == "--resume test-1"
        os.write(fd, b"q")
        # macOS drains pending terminal writes while restoring the terminal
        # settings. Read the final frame and teardown before waiting for exit.
        deadline = time.monotonic() + 8
        teardown = bytearray()
        while time.monotonic() < deadline:
            if select.select([fd], [], [], 0.05)[0]:
                try:
                    chunk = os.read(fd, 65536)
                except OSError as exc:
                    if exc.errno != errno.EIO:
                        raise
                    chunk = b""
                if chunk:
                    teardown.extend(chunk)
                    continue
            finished, status = os.waitpid(pid, os.WNOHANG)
            if finished:
                pid = None
                assert os.waitstatus_to_exitcode(status) == 0
                assert b"\033[?1002l" in teardown and b"\033[?1049l" in teardown
                break
            time.sleep(0.01)
        else:
            raise TimeoutError(f"ocs did not exit after q: {teardown[-300:]!r}")
    finally:
        os.close(fd)
        if pid:
            try:
                os.kill(pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            os.waitpid(pid, 0)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        verify(str(Path(sys.argv[1]).resolve()), Path(tmp).resolve())
    print("Terminal mouse checks passed")
