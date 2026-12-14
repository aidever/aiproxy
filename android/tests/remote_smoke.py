#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Verify Android's same Java TLS transport, real HTTPS gateway, real jingd + Mihomo.
Run with javac-compatible ECJ, not an Android emulator. No real credentials."""
import argparse
import contextlib
from hashlib import sha256
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import socket
import ssl
import subprocess
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]

def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]

class Origin(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"android-remote-origin")

def call(port_num, path, *, proxy=False):
    c = http.client.HTTPConnection("127.0.0.1", port_num, timeout=4)
    try:
        c.request("GET", path)
        r = c.getresponse()
        return r.status, r.read()
    finally:
        c.close()

def proc_stop(p):
    p.terminate()
    try:
        p.wait(timeout=6)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()

def wait_ready(proc, connection):
    for i in range(100):
        if proc.poll() is not None:
            raise RuntimeError("process exited before ready")
        try:
            connection()
            return
        except OSError:
            time.sleep(.07)
    raise RuntimeError("connection timed out")

def run(jingd, mihomo, ecj, tmp, fixture, default_gateway_port=False):
    slots = set()
    while len(slots) < (3 if default_gateway_port else 4):
        chosen = port()
        if chosen != 18781 or not default_gateway_port:
            slots.add(chosen)
    if default_gateway_port:
        web, control, data = slots
        tls = 18781
    else:
        web, control, data, tls = slots
    test = tmp / "base.yaml"
    test.write_text("proxies: []\nhosts:\n  origin.test: 127.0.0.1\nrules:\n  - MATCH,REJECT\n")
    token_path = tmp / "token"
    old_token_path = tmp / "old-token"
    cert = tmp / "certificate.pem"
    key = tmp / "private-key.pem"
    gateway_path = ROOT / "gateway" / "jing_remote.py"
    java = ROOT / "app" / "src" / "cn" / "jingproxy" / "remote" / "RemoteClient.java"
    classes = tmp / "classes"
    subprocess.run(["java", "-jar", ecj, "-source", "1.8", "-target", "1.8", "-d", classes,
                    java, ROOT / "tests" / "TransportProbe.java"], check=True)
    subprocess.run(["python3", gateway_path, "--generate-token", token_path], check=True, stdout=subprocess.DEVNULL)
    old_token_path.write_bytes(token_path.read_bytes())
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
        "-keyout", key, "-out", cert, "-subj", "/CN=localhost",
        "-addext", "subjectAltName=DNS:localhost"], check=True,
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    cert_der = ssl.PEM_cert_to_DER_cert(cert.read_text())
    pin = sha256(cert_der).hexdigest()
    version = f"http://origin.test:{fixture.server_port}/"
    env = dict(os.environ, JING_WEB_PORT=str(web), JING_CONTROL_PORT=str(control), JING_MIXED_PORT=str(data))
    for k in ("JING_MODEL", "JING_MODEL_API_KEY", "JING_MODEL_BASE_URL"):
        env.pop(k, None)
    jing_process = subprocess.Popen([jingd, mihomo, test, tmp / "state"], env=env,
                                    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    gateway_port_args = [] if default_gateway_port else ["--port", str(tls)]
    gate = subprocess.Popen(["python3", gateway_path, *gateway_port_args, "--jingd-port", str(web),
                    "--authority", f"localhost:{tls}", "--cert", cert, "--key", key, "--token-file", token_path],
                    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        wait_ready(jing_process, lambda: call(web, "/api/status"))
        wait_ready(gate, lambda: socket.create_connection(("127.0.0.1", tls), 2).close())
        endpoint = f"https://localhost:{tls}"

        def through():
            try:
                return call(data, version, proxy=True) == (200, b"android-remote-origin")
            except (OSError, http.client.HTTPException):
                return False
        def request(action, payload=None, fingerprint=pin, url=endpoint,
                    token_input=token_path, status=0, expected=None):
            cmd = ["java", "-cp", classes, "cn.jingproxy.remote.TransportProbe",
                   url, token_input, fingerprint, action]
            if payload is not None:
                cmd.append(json.dumps(payload, ensure_ascii=False))
            reply = subprocess.run(cmd, text=True, capture_output=True, timeout=45)
            assert reply.returncode == status, reply
            if expected is not None:
                assert reply.stdout.strip() == expected, reply
            return json.loads(reply.stdout) if not status else None

        request("status", fingerprint="-", status=6, expected="TLS_VALIDATION_FAILED")
        request("status", fingerprint="0"*64, status=6, expected="TLS_VALIDATION_FAILED")
        request("status", url=f"https://127.0.0.1:{tls}", status=6, expected="TLS_VALIDATION_FAILED")
        assert request("status")["revision"] == 0
        assert not through()
        draft = request("preview", {"text": "让 origin.test 走 DIRECT"})
        assert draft["after"] == "DOMAIN,origin.test,DIRECT"
        assert not through(), "preview modified remote routing"
        commit = {"id": draft["id"], "base": draft["base"]}
        assert request("apply", commit)["revision"] == 1
        assert through()
        request("apply", commit, status=5, expected="409")
        assert request("undo", {"base": 1})["revision"] == 2
        assert not through(), "undo did not restore routing"
        token_path.write_text(secrets.token_hex(32) + "\n", encoding="ascii")
        request("status", token_input=old_token_path, status=5, expected="401")
        assert request("status")["revision"] == 2
        trusted = ssl.create_default_context(cafile=str(cert))
        for path, extra, code in (("/api/status", {"Origin":"https://untrusted.test"}, 403),
                ("/api/status?query=1", {}, 404), ("/api/configs", {}, 404),
                ("/api/status", {"Host":"untrusted.test"}, 403), ("/api/status", {}, 401)):
            c = http.client.HTTPSConnection("localhost", tls, timeout=5, context=trusted)
            headers = dict(extra)
            if code != 401:
                headers["Authorization"] = "Bearer " + token_path.read_text().strip()
            c.request("GET", path, headers=headers)
            assert c.getresponse().status == code, (path, code)
            c.close()
    finally:
        proc_stop(gate)
        proc_stop(jing_process)

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for name in ("jingd", "mihomo", "ecj"):
        parser.add_argument(name, type=lambda s: Path(s).resolve())
    parser.add_argument("--default-gateway-port", action="store_true", help="also check the default TCP port 18781")
    arg = parser.parse_args()
    with tempfile.TemporaryDirectory() as d, ThreadingHTTPServer(("127.0.0.1", 0), Origin) as proxy_origin:
        threading.Thread(target=proxy_origin.serve_forever, daemon=True).start()
        try:
            run(arg.jingd, arg.mihomo, arg.ecj, Path(d), proxy_origin, arg.default_gateway_port)
        finally:
            proxy_origin.shutdown()
    print("PASS: same Java HTTPS client + real TLS gateway + jingd + Mihomo. Valid pin and hostname; invalid pin, trust or hostname rejected; token rotation; request guards; preview/apply/undo verified with real loopback traffic.")
