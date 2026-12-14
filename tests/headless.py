#!/usr/bin/env python3
"""End-to-end fixture. No system proxy, privileges, credentials or public traffic."""
import http.client
import http.server
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time


def sockets():
    with socket.socket() as server:
        server.bind(("127.0.0.1", 0))
        return server.getsockname()[1]


class Fixture(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"local-origin")

    def do_POST(self):
        assert self.path == "/v1/responses"
        assert self.headers["Authorization"] == "Bearer fixture-key"
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert body["store"] is False and body["stream"] is True
        assert json.loads(body["input"])["policy_labels"] == ["DIRECT", "REJECT"]
        assert "local-fixture-secret" not in repr(body)
        event = {"type": "response.completed", "response": {
            "status": "completed", "output": [{"type": "message", "role": "assistant", "content": [
                {"type": "output_text", "text": json.dumps({"intent": {
                    "domain": "origin.test", "kind": "domain", "target": "DIRECT"
                }})}
            ]}]
        }}
        data = ("data: " + json.dumps(event) + "\n\n").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def run(jing, mihomo, path, fixture):
    ports = set()
    while len(ports) < 3:
        ports.add(sockets())
    web, control, proxy = ports
    origin = f"http://127.0.0.1:{web}"
    origin_port = fixture.server_port
    env = dict(os.environ, JING_WEB_PORT=str(web), JING_CONTROL_PORT=str(control), JING_MIXED_PORT=str(proxy))
    for key in ("JING_MODEL", "JING_MODEL_BASE_URL", "JING_MODEL_API_KEY"):
        env.pop(key, None)
    base = path / "base.yaml"
    base.write_text("proxies: []\nhosts:\n  origin.test: 127.0.0.1\nrules:\n  - MATCH,REJECT\nsecret: local-fixture-secret\n")

    def call(endpoint, data=None, code=200, origin_header=origin):
        headers = {"Origin": origin_header, "Content-Type": "application/json"}
        conn = http.client.HTTPConnection("127.0.0.1", web, timeout=25)
        try:
            conn.request("POST" if data is not None else "GET", endpoint,
                         json.dumps(data) if data is not None else None, headers)
            response = conn.getresponse()
            raw = response.read()
            assert response.status == code, (response.status, raw)
            return json.loads(raw) if endpoint.startswith("/api/") else raw
        finally:
            conn.close()

    def origin_through_proxy():
        conn = http.client.HTTPConnection("127.0.0.1", proxy, timeout=4)
        try:
            conn.request("GET", f"http://origin.test:{origin_port}/")
            res = conn.getresponse()
            return res.status == 200 and res.read() == b"local-origin"
        except (OSError, http.client.HTTPException):
            return False
        finally:
            conn.close()

    def start(model=False):
        proc_env = dict(env)
        if model:
            proc_env.update(JING_MODEL="mock", JING_MODEL_API_KEY="fixture-key",
                            JING_MODEL_BASE_URL=f"http://127.0.0.1:{origin_port}/v1")
        proc = subprocess.Popen([jing, mihomo, base, path / "state"], env=proc_env)
        try:
            for _ in range(120):
                assert proc.poll() is None, "jingd exited"
                try:
                    return proc, call("/api/status")
                except OSError:
                    time.sleep(.1)
            raise RuntimeError("jingd did not start")
        except BaseException:
            stop(proc)
            raise

    def stop(proc):
        proc.terminate()
        try:
            proc.wait(timeout=8)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()

    proc, status = start()
    try:
        assert status["revision"] == 0 and not status["model"]
        assert b"\xe5\xbe\x84" in call("/")
        assert not origin_through_proxy()
        call("/api/preview", {"text": "让 origin.test 走 DIRECT"}, 403, "https://not-local.invalid")
        call("/api/preview", {"text": "让 127.0.0.1 走 DIRECT"}, 400)
        proposal = call("/api/preview", {"text": "让 origin.test 走 DIRECT"})
        replacement = call("/api/preview", {"text": "让 origin.test 走 DIRECT"})
        assert not origin_through_proxy(), "preview mutated network"
        call("/api/apply", {"id": proposal["id"], "base": 0}, 409)
        state = call("/api/apply", {"id": replacement["id"], "base": 0})
        assert state["revision"] == 1 and state["can_undo"]
        assert origin_through_proxy()
        call("/api/apply", {"id": replacement["id"], "base": 0}, 409)
        call("/api/undo", {"base": 0}, 409)
    finally:
        stop(proc)

    proc, status = start(model=True)
    try:
        assert status["model"] and status["revision"] == 1, status
        assert origin_through_proxy(), "restart lost active rules"
        assert call("/api/undo", {"base": 1})["revision"] == 2
        assert not origin_through_proxy(), "undo did not restore routing"
        model_draft = call("/api/preview", {"text": "只让 origin.test 直连，别改其他网站"})
        assert model_draft["after"] == "DOMAIN,origin.test,DIRECT"
        assert not origin_through_proxy()
        assert call("/api/apply", {"id": model_draft["id"], "base": 2})["revision"] == 3
        assert origin_through_proxy()
    finally:
        stop(proc)


if __name__ == "__main__":
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as httpd:
        worker = threading.Thread(target=httpd.serve_forever, daemon=True)
        worker.start()
        try:
            with tempfile.TemporaryDirectory() as state:
                run(*(str(Path(arg).resolve()) for arg in sys.argv[1:3]), Path(state), httpd)
        finally:
            httpd.shutdown()
    print("Pass: real Mihomo routing, non-mutating preview, apply/stale/undo, restart, Responses SSE.")
