#!/usr/bin/env python3
"""Runs only in a disposable Android emulator with a debug Jing VPN APK."""
import concurrent.futures
import http.server
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

APP, PROBE = "cn.jingproxy.verge", "cn.jingproxy.vpn.probe"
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
            if not names.intersection(node.attrib.get(key) for key in ("text", "content-desc", "resource-id")):
                continue
            a,b,c,d=map(int,re.findall(r"[0-9]+",node.attrib["bounds"]))
            adb("shell","input","tap",str((a+c)//2),str((b+d)//2))
            return
        time.sleep(.25)
    raise RuntimeError(f"Did not find UI action {names}")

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
        try:
            wait_for_state(False)
            probe("pre")
            open_app()
            tap({"启动 VPN", "Start VPN"}, 45)
            tap({"OK","确定","com.android.vpndialogs:id/button1","android:id/button1"})
            wait_for_state(True)
            probe("after")
            open_app()
            tap({"代理", "Proxies"}, 30)
            tap({"DIRECT", "Selector"}, 30)
            tap({"REJECT"}, 30)
            probe("vpn")
            open_app()
            tap({"规则", "Rules"}, 30)
            tap({"首页", "Home"}, 30)
            tap({"停止 VPN", "Stop VPN"}, 30)
            wait_for_state(False)
            probe("after")
        finally:
            adb("shell","am","force-stop",APP)
            for server in servers: server.shutdown();server.server_close()
    print("PASS: Android VPN permission, system connection, independent UID interception, allow/reject, stop restores connectivity")

if __name__=="__main__":
    main(*sys.argv[1:])
