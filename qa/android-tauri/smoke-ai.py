#!/usr/bin/env python3
"""Debug APK only: use real Android consent, UI review, actual new traffic and Undo."""
import concurrent.futures
import http.server
import json
import re
import subprocess
import sys
import time
import urllib.request

from smoke import APP, Handler, adb, open_app, probe, tap, wait_for_state

DEVTOOLS = 18787
MOCK = 18788
PROFILE_ID = "c2c5876d-34cf-4bc0-9ad4-f7de14afe989"
SOURCE = "mode: rule\nrules:\n  - MATCH,DIRECT\n"
PLAN = {"summary": "Block the test port", "rules": [{"kind": "DST-PORT", "value": "18444", "target": "REJECT"}]}


class Responses(http.server.BaseHTTPRequestHandler):
    calls = 0

    def log_message(self, *_):
        pass

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        if self.path != "/v1/responses" or not 1 <= length <= 200_000 or self.headers.get("Authorization") != "Bearer android-ci-fixture":
            self.send_error(400)
            return
        request = json.loads(self.rfile.read(length))
        if request.get("store") is not False or request.get("model") != "fixture" or "android-ci-fixture" in json.dumps(request):
            self.send_error(400)
            return
        context = json.loads(request["input"][0]["content"])
        if "REJECT" not in context["targets"] or context.get("nodes"):
            self.send_error(400)
            return
        type(self).calls += 1
        body = json.dumps({
            "status": "completed", "error": None, "incomplete_details": None,
            "output": [{"type": "message", "role": "assistant", "content": [
                {"type": "output_text", "text": json.dumps(PLAN)}]}],
        }).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def devtools_endpoint():
    for _ in range(30):
        pid = adb("shell", "pidof", APP).strip()
        if re.fullmatch(r"[0-9]+", pid):
            adb("forward", f"tcp:{DEVTOOLS}", f"localabstract:webview_devtools_remote_{pid}")
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{DEVTOOLS}/json/list", timeout=2) as stream:
                    pages = json.load(stream)
                for page in pages:
                    if page.get("type") == "page" and "tauri.localhost" in page.get("url", ""):
                        return page["webSocketDebuggerUrl"]
            except OSError:
                pass
        time.sleep(.5)
    raise RuntimeError("Tauri debug WebView is unavailable")


def interact(ws, script):
    program = r"""
    const [address, expression] = process.argv.slice(1);
    const ws = new WebSocket(address);
    setTimeout(() => process.exit(3), 8000).unref();
    ws.addEventListener('open', () => ws.send(JSON.stringify({
      id: 1, method: 'Runtime.evaluate',
      params: { expression, returnByValue: true }
    })));
    ws.addEventListener('error', () => process.exit(2));
    ws.addEventListener('message', event => {
      const reply = JSON.parse(event.data);
      if (reply.id !== 1) return;
      if (reply.error || reply.result.exceptionDetails) process.exit(4);
      process.stdout.write(JSON.stringify(reply.result.result.value ?? null));
      ws.close();
    });
    """
    until = time.monotonic() + 25
    while time.monotonic() < until:
        result = subprocess.run(["node", "-e", program, ws, script], capture_output=True, check=True, timeout=10)
        if json.loads(result.stdout):
            return
        time.sleep(.3)
    raise RuntimeError("Expected Android AI WebView control did not become available")


def click(ws, *labels):
    interact(ws, """(() => {
      const labels = %s;
      const el = [...document.querySelectorAll('button,[role=button]')].find(e =>
        !e.disabled && e.getClientRects().length && labels.includes(e.getAttribute('aria-label') || e.textContent.trim()));
      if (!el) return false;
      el.click(); return true;
    })()""" % json.dumps(labels))


def fill(ws, selector, value):
    interact(ws, """(() => {
      const input = document.querySelector(%s);
      if (!input || !input.getClientRects().length || input.disabled) return false;
      const prototype = input instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
      Object.getOwnPropertyDescriptor(prototype, 'value').set.call(input, %s);
      input.dispatchEvent(new Event('input', {bubbles: true}));
      return true;
    })()""" % (json.dumps(selector), json.dumps(value)))


def main(apk, probe_apk):
    if adb("shell", "getprop", "ro.kernel.qemu").strip() != "1":
        raise RuntimeError("Use a disposable Android emulator")
    adb("install", "-r", apk)
    adb("install", "-r", probe_apk)
    adb("shell", "pm", "clear", APP)
    adb("shell", "run-as", APP, "mkdir", "-p", "files/profiles")
    profile_path = f"files/profiles/{PROFILE_ID}.json"
    record = json.dumps({"name": "CI direct setup", "yaml": SOURCE, "version": "fixture"})
    adb("shell", f"run-as {APP} sh -c 'cat > {profile_path}'", input=record.encode())
    adb("shell", f"run-as {APP} sh -c 'cat > files/vpn-active'", input=PROFILE_ID.encode())
    adb("reverse", f"tcp:{MOCK}", f"tcp:{MOCK}")
    servers = [http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler) for port in (18443, 18444)]
    servers.append(http.server.ThreadingHTTPServer(("127.0.0.1", MOCK), Responses))
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as pool:
        for server in servers:
            pool.submit(server.serve_forever)
        try:
            open_app()
            tap({"启动 VPN", "Start VPN"}, 45)
            try:
                tap({"OK", "确定", "com.android.vpndialogs:id/button1", "android:id/button1"}, 5)
            except RuntimeError:
                # A preceding VPN smoke test may already have obtained the user's consent.
                pass
            wait_for_state(True)
            ws = devtools_endpoint()
            click(ws, "规则", "Rules")
            click(ws, "AI 写规则", "AI rules")
            fill(ws, "input[name=endpoint]", f"http://127.0.0.1:{MOCK}/v1")
            fill(ws, "input[name=model]", "fixture")
            fill(ws, "input[name=key]", "android-ci-fixture")
            click(ws, "保存", "Save")
            fill(ws, 'textarea:not([aria-hidden])', "Block destination port 18444")
            click(ws, "预览改动", "Preview changes")
            interact(ws, "document.body.innerText.includes('18444') && Array.from(document.querySelectorAll('button')).some(e => /应用 1 条规则|Apply changes/.test(e.textContent))")
            assert Responses.calls == 1
            assert adb("shell", "run-as", APP, "cat", profile_path) == record
            probe("pre")
            open_app()
            click(ws, "应用 1 条规则", "Apply changes (+1)")
            interact(ws, "document.body.innerText.includes('已应用 1 条规则') || document.body.innerText.includes('Changes applied (+1)')")
            probe("vpn")
            open_app()
            click(ws, "撤销", "Undo")
            interact(ws, "document.body.innerText.includes('已恢复之前的规则') || document.body.innerText.includes('Previous rules restored')")
            probe("after")
            assert adb("shell", "run-as", APP, "cat", profile_path) == record
            print("PASS: Android AI review left traffic unchanged, confirmed apply changed routing, Undo restored traffic, and source profile was untouched")
        finally:
            adb("shell", "am", "force-stop", APP)
            adb("reverse", "--remove", f"tcp:{MOCK}")
            adb("forward", "--remove", f"tcp:{DEVTOOLS}")
            for server in servers:
                server.shutdown()
                server.server_close()


if __name__ == "__main__":
    main(*sys.argv[1:])
