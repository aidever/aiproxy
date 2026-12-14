#!/usr/bin/env python3
"""Runs only in a disposable Android emulator with a debug Jing VPN APK."""
import concurrent.futures
import http.server
import json
import re
import subprocess
import sys
import time
import urllib.request
import xml.etree.ElementTree as ET

APP, PROBE = "cn.jingproxy.verge", "cn.jingproxy.vpn.probe"
DEVTOOLS = 18787
CFG = b"""mode: rule
log-level: warning
allow-lan: false
ipv6: true
proxies: []
proxy-groups:
 - name: Fixture Selector
   type: select
   proxies: [DIRECT, REJECT]
rules:
 - DST-PORT,18444,Fixture Selector
 - MATCH,DIRECT
"""

class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass
    def do_GET(self):
        if self.path != "/probe":
            self.send_error(404)
            return
        payload = {18443:b"allowed",18444:b"blocked"}[self.server.server_port]
        self.send_response(200)
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

def adb(*args, **opts):
    return subprocess.run(["adb", *args], check=True, stdout=subprocess.PIPE, timeout=35, **opts).stdout.decode(errors="replace")

def tap(names, seconds=15):
    expires=time.monotonic()+seconds
    while time.monotonic()<expires:
        adb("shell","uiautomator","dump","/sdcard/jing-window.xml")
        doc=ET.fromstring(adb("shell","cat","/sdcard/jing-window.xml"))
        for node in doc.iter("node"):
            if node.get("package") != "com.android.vpndialogs":
                continue
            if not names.intersection(node.attrib.get(key) for key in ("text", "content-desc", "resource-id")):
                continue
            a,b,c,d=map(int,re.findall(r"[0-9]+",node.attrib["bounds"]))
            adb("shell","input","tap",str((a+c)//2),str((b+d)//2))
            return
        time.sleep(.25)
    raise RuntimeError(f"Did not find UI action {names}")

def devtools_endpoint():
    for _ in range(30):
        try:
            pid = adb("shell", "pidof", APP).strip()
        except subprocess.CalledProcessError:
            time.sleep(.5)
            continue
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


def evaluate(ws, script, click_point=False):
    program = r"""
    const [address, expression, clickPoint] = process.argv.slice(1);
    const ws = new WebSocket(address);
    const timer = setTimeout(() => process.exit(3), 8000);
    let id = 0;
    const pending = new Map();
    const call = (method, params) => new Promise((resolve, reject) => {
      pending.set(++id, {resolve, reject});
      ws.send(JSON.stringify({id, method, params}));
    });
    ws.addEventListener('error', () => process.exit(2));
    ws.addEventListener('message', event => {
      const reply = JSON.parse(event.data);
      const op = pending.get(reply.id);
      if (!op) return;
      pending.delete(reply.id);
      if (reply.error || reply.result.exceptionDetails) {
        op.reject(new Error(JSON.stringify(reply.error || reply.result.exceptionDetails)));
      } else {
        op.resolve(reply.result);
      }
    });
    ws.addEventListener('open', async () => {
      try {
        const reply = await call('Runtime.evaluate', {expression, returnByValue: true});
        const value = reply.result.value ?? null;
        if (clickPoint === 'yes' && value) {
          for (const type of ['mousePressed', 'mouseReleased']) {
            await call('Input.dispatchMouseEvent', {
              type, x: value.x, y: value.y, button: 'left', clickCount: 1
            });
          }
        }
        process.stdout.write(JSON.stringify(value));
        ws.close();
        clearTimeout(timer);
      } catch (error) {
        console.error(error.message);
        process.exit(4);
      }
    });
    """
    result = subprocess.run(
        ["node", "-e", program, ws, script, "yes" if click_point else "no"],
        capture_output=True, timeout=10,
    )
    if result.returncode:
        raise RuntimeError(f"WebView CDP failed ({result.returncode}): {result.stderr.decode(errors='replace')}")
    return json.loads(result.stdout)


def interact(ws, script, click_point=False, timeout=30):
    until = time.monotonic() + timeout
    while time.monotonic() < until:
        result = evaluate(ws, script, click_point)
        if result:
            return result
        time.sleep(.3)
    raise RuntimeError("Expected Android WebView control or state did not become available")


def click(ws, *labels, selector="button,[role=button]", timeout=30):
    script = """(() => {
      const normalize = v => (v || '').trim().replace(/\\s+/g, ' ').toLowerCase();
      const labels = %s.map(normalize);
      const el = [...document.querySelectorAll(%s)].find(e => {
        if (e.matches(':disabled,[aria-disabled=true]') || !e.getClientRects().length ||
            e.closest('[aria-hidden=true]') || getComputedStyle(e).visibility !== 'visible') return false;
        return [e.getAttribute('aria-label'), e.innerText, e.textContent].some(v => labels.includes(normalize(v)));
      });
      if (!el) return false;
      el.scrollIntoView({block:'center', inline:'center', behavior:'instant'});
      const rect = el.getBoundingClientRect();
      const x = Math.floor((Math.max(0, rect.left) + Math.min(innerWidth, rect.right)) / 2);
      const y = Math.floor((Math.max(0, rect.top) + Math.min(innerHeight, rect.bottom)) / 2);
      if (!el.contains(document.elementFromPoint(x, y))) return false;
      return {x, y};
    })()""" % (json.dumps(labels), json.dumps(selector))
    try:
        interact(ws, script, click_point=True, timeout=timeout)
    except RuntimeError as exc:
        raise RuntimeError(f"Could not click WebView {labels!r} matching {selector!r}: {exc}") from exc


def capture_failure(ws):
    if ws:
        try:
            data = evaluate(ws, """JSON.stringify({
              path: location.pathname,
              visible: [...document.querySelectorAll('button,[role=button],[role=combobox],[role=option],[role=alert]')]
                .filter(e => e.getClientRects().length && !e.closest('[aria-hidden=true]'))
                .slice(0,32).map(e => ({role:e.getAttribute('role') || e.tagName,
                  label:(e.getAttribute('aria-label') || e.innerText || '').slice(0,180),
                  disabled:e.matches(':disabled,[aria-disabled=true]')}))
            })""")
            print(f"WebView controls on failure: {data}", flush=True)
        except Exception as exc:
            print(f"Could not read WebView controls: {exc}", flush=True)
    try:
        subprocess.run(["bash", "qa/android-tauri/capture.sh"], check=False, timeout=45)
    except (OSError, subprocess.TimeoutExpired) as exc:
        print(f"Could not capture Android UI: {exc}", flush=True)


def vpn_connected():
    data=adb("shell","dumpsys","connectivity")
    # NetworkAgentInfo includes the live network's VPN transport and owner package.
    for line in data.splitlines():
        if "NetworkAgentInfo" not in line:
            continue
        if "VPN CONNECTED" in line and APP in line:
            return True
        if "Transports: VPN" in line and "NOT_VPN" not in line:
            # A disposable emulator must not have another VPN running; preflight
            # above verifies absence before this app is started.
            return True
    return False

def wait_for_state(active):
    for _ in range(35):
        if vpn_connected()==active: return
        time.sleep(.4)
    data=adb("shell","dumpsys","connectivity")
    print("\n".join(line for line in data.splitlines() if "VPN" in line or APP in line))
    raise RuntimeError(f"system VPN did not reach active={active}")

def open_app():
    adb("shell","am","start","-W","-n",APP+"/.MainActivity")

def probe(phase):
    adb("shell","am","force-stop",PROBE)
    adb("logcat","-c")
    adb("shell","am","start","-W","-n",PROBE+"/.Probe","--es","phase",phase)
    for _ in range(60):
        status=adb("logcat","-d","-s","JingVpnProbe:I","*:S")
        match=re.search(r"\b"+phase+r" (PASS|FAIL) allow=(true|false) second=(true|false)",status)
        if match:
            print(match[0],flush=True)
            assert match[1]=="PASS", status
            return
        time.sleep(.5)
    raise RuntimeError("ordinary test app did not produce a result")

def main(vpn_apk, probe_apk):
    if adb("shell","getprop","ro.kernel.qemu").strip()!="1":
        raise RuntimeError("this smoke must run on a disposable Android emulator")
    adb("install","-r",vpn_apk)
    adb("install","-r",probe_apk)
    adb("shell","am","force-stop",APP)
    adb("shell","run-as",APP,"mkdir","-p","files")
    adb("shell",f"run-as {APP} sh -c 'cat > files/profile.yaml'",input=CFG)
    servers=[http.server.ThreadingHTTPServer(("127.0.0.1",port),Handler) for port in (18443,18444)]
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        for server in servers: pool.submit(server.serve_forever)
        ws = None
        try:
            wait_for_state(False)
            probe("pre")
            open_app()
            ws = devtools_endpoint()
            click(ws, "启动 VPN", "Start VPN", timeout=45)
            tap({"OK","确定","com.android.vpndialogs:id/button1","android:id/button1"})
            wait_for_state(True)
            probe("after")
            open_app()
            click(ws, "代理", "Proxies")
            click(ws, "DIRECT", "Selector", selector="[role=combobox]")
            click(ws, "REJECT", selector="[role=option]")
            probe("vpn")
            open_app()
            click(ws, "规则", "Rules")
            click(ws, "首页", "Home")
            click(ws, "停止 VPN", "Stop VPN")
            wait_for_state(False)
            probe("after")
        except Exception:
            capture_failure(ws)
            raise
        finally:
            adb("shell","am","force-stop",APP)
            if ws:
                adb("forward", "--remove", f"tcp:{DEVTOOLS}")
            for server in servers: server.shutdown();server.server_close()
    print("PASS: Android VPN permission, system connection, independent UID interception, allow/reject, stop restores connectivity")

if __name__=="__main__":
    main(*sys.argv[1:])
