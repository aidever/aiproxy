#!/usr/bin/env python3
"""Verify the packaged .command entry point in an isolated temporary directory."""
import http.client
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time

def check():
    program = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(prefix="jing preview launcher ") as root:
        # Allocate distinct loopback ports without touching the normal user's state.
        sockets = [socket.socket() for _ in range(3)]
        try:
            for sock in sockets:
                sock.bind(("127.0.0.1", 0))
            web, control, proxy = [sock.getsockname()[1] for sock in sockets]
        finally:
            for sock in sockets:
                sock.close()
        env = dict(os.environ, JING_NO_OPEN="1", JING_STATE_DIR=root,
                   JING_WEB_PORT=str(web), JING_CONTROL_PORT=str(control), JING_MIXED_PORT=str(proxy))
        for name in ("JING_MODEL", "JING_MODEL_BASE_URL", "JING_MODEL_API_KEY", "JING_BASE_CONFIG"):
            env.pop(name, None)
        proc = subprocess.Popen([str(program)], env=env, cwd="/tmp")
        try:
            for _ in range(120):
                if proc.poll() is not None:
                    raise RuntimeError(f"packaged launcher exited during startup: {proc.returncode}")
                conn = http.client.HTTPConnection("127.0.0.1", web, timeout=2)
                try:
                    conn.request("GET", "/api/status")
                    res = conn.getresponse()
                    assert res.status == 200
                    status = json.loads(res.read())
                    assert status["revision"] == 0 and not status["model"]
                    conn.request("GET", "/")
                    res = conn.getresponse()
                    assert res.status == 200 and "径".encode() in res.read()
                    print("PASS: packaged .command starts real jingd and serves the local Workbench.")
                    return
                except OSError:
                    time.sleep(.1)
                finally:
                    conn.close()
            raise RuntimeError("packaged Workbench did not start")
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()

if __name__ == "__main__":
    check()
