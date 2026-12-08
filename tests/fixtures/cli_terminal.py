"""Exercise real controlling-TTY boundaries; always bound, drain and reap children."""
import errno
import fcntl
import json
import os
import select
import signal
import struct
import sys
import termios
import time

binary, working_dir, operations_cli = sys.argv[1:4]


def run(response=None, redirect_stderr=False, args=None, prompt=b"Password (masked)", masked=True):
    read_stdout, write_stdout = os.pipe()
    pid, terminal = os.forkpty()
    if pid == 0:
        os.close(read_stdout)
        os.dup2(write_stdout, 1)
        if redirect_stderr:
            os.dup2(write_stdout, 2)
        os.close(write_stdout)
        fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 100, 0, 0))
        os.chdir(working_dir)
        os.environ["TERM"] = "xterm-256color"
        os.execv(binary, [binary] + (args or ["hash-password"]))
    os.close(write_stdout)
    streams = {terminal: bytearray(), read_stdout: bytearray()}
    buffers = {fd: value for fd, value in streams.items()}
    status = None
    sent = False
    cursor_tail = b""
    deadline = time.monotonic() + 30
    try:
        while time.monotonic() < deadline:
            for fd in select.select(list(streams), [], [], 0.05)[0]:
                try:
                    chunk = os.read(fd, 65536)
                except OSError as error:
                    if error.errno != errno.EIO:
                        raise
                    chunk = b""
                if not chunk:
                    del streams[fd]
                    continue
                buffers[fd].extend(chunk)
                if fd == terminal:
                    queries = (cursor_tail + chunk).count(b"\x1b[6n")
                    cursor_tail = (cursor_tail + chunk)[-3:]
                    if queries:
                        os.write(terminal, b"\x1b[1;1R" * queries)
                    echo = bool(termios.tcgetattr(terminal)[3] & termios.ECHO)
                    if response is not None and not sent and (not masked or not echo) and prompt in buffers[fd]:
                        os.write(terminal, response)
                        sent = True
            if status is None:
                child, child_status = os.waitpid(pid, os.WNOHANG)
                if child:
                    status = child_status
            # Reaping and EOF are independent: include the complete output tail.
            if status is not None and not streams:
                break
        if status is None or streams:
            raise RuntimeError("bounded PTY interaction timed out")
        stdout = buffers[read_stdout].decode(errors="replace")
        transcript = buffers[terminal].decode(errors="replace")
        return {"exit": os.waitstatus_to_exitcode(status),
                "stdout": "" if redirect_stderr else stdout,
                "terminal": transcript + (stdout if redirect_stderr else "")}
    finally:
        if status is None:
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            os.waitpid(pid, 0)
        os.close(terminal)
        os.close(read_stdout)


if len(sys.argv) > 4:
    command_args = json.loads(sys.argv[4])
    cases = [run(response, args=command_args, prompt=b"Apply schema migrations", masked=False)
             for response in [b"n\r", b"\x1b", b"y\r"]]
else:
    cases = [run(b"pty-secret\r")]
    if operations_cli == "true":
        cases += [run(b"\x1b"), run(redirect_stderr=True)]
print(json.dumps(cases))
