#!/usr/bin/env python3
"""GPL-3.0-only. Authenticated HTTPS bridge for private device tests only."""
import argparse
import hmac
import http.client
import ipaddress
import json
import os
from pathlib import Path
import re
import secrets
import ssl
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

READ = ("GET", "/api/status")
WRITES = {("POST", "/api/" + p) for p in ("preview", "apply", "undo")}
LIMIT = 32_768
TOKEN_RE = re.compile(r"[a-f0-9]{64}", re.ASCII)
LAN = [ipaddress.ip_network(n) for n in (
    "127.0.0.0/8", "10.0.0.0/8", "172.16.0.0/12",
    "192.168.0.0/16", "100.64.0.0/10",
)]

def token_file(path):
    if os.name == "posix" and (path.stat().st_mode & 0o077):
        raise ValueError("令牌文件权限过宽，需 chmod 600")
    if path.stat().st_size > 256:
        raise ValueError("令牌文件不合法")
    value = path.read_text(encoding="ascii").strip()
    if not TOKEN_RE.fullmatch(value):
        raise ValueError("令牌必须是 64 位小写十六进制")
    return value

class PrivateServer(ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 8

    def __init__(self, args, context):
        self.context = context
        self.args = args
        self.slots = threading.BoundedSemaphore(8)
        super().__init__((args.listen, args.port), Handler)

    def get_request(self):
        connection, addr = super().get_request()
        connection.settimeout(12)
        try:
            return self.context.wrap_socket(
                connection, server_side=True, do_handshake_on_connect=False
            ), addr
        except Exception:
            connection.close()
            raise

    def process_request(self, request, client_address):
        if not self.slots.acquire(blocking=False):
            request.close()
            return
        try:
            super().process_request(request, client_address)
        except BaseException:
            self.slots.release()
            raise

    def process_request_thread(self, request, client_address):
        try:
            super().process_request_thread(request, client_address)
        finally:
            self.slots.release()

    def handle_error(self, request, client_address):
        # Never log input, request paths, TLS details or tokens.
        pass

class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "Jing-Remote/0.1"
    sys_version = ""

    def log_message(self, *_):
        pass

    def reject(self, code, note):
        self.deliver(code, json.dumps({"error": note}, ensure_ascii=False).encode("utf-8"))

    def deliver(self, code, payload):
        self.close_connection = True
        self.send_response(code)
        for k, v in (
            ("Content-Type", "application/json; charset=utf-8"),
            ("Cache-Control", "no-store"),
            ("Content-Length", str(len(payload))),
            ("Connection", "close"),
            ("X-Content-Type-Options", "nosniff"),
        ):
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(payload)

    def handle_expect_100(self):
        self.reject(417, "不支持分段上传。")
        return False

    def do_OPTIONS(self):
        self.reject(403, "不允许跨站调用。")

    def do_GET(self):
        self.forward()

    def do_POST(self):
        self.forward()

    def forward(self):
        args = self.server.args
        route = (self.command, self.path)
        if route != READ and route not in WRITES:
            self.reject(404, "此接口不开放。")
            return
        if self.headers.get_all("Host") != [args.authority] or self.headers.get_all("Origin"):
            self.reject(403, "不是来自已配置设备的客户端。")
            return
        if self.headers.get_all("Transfer-Encoding") or self.headers.get_all("Expect"):
            self.reject(400, "不支持此请求格式。")
            return
        auth = self.headers.get_all("Authorization") or []
        try:
            token = token_file(args.token_file)
            supplied = auth[0].encode("ascii") if len(auth) == 1 else b""
            accepted = hmac.compare_digest(supplied, ("Bearer " + token).encode("ascii"))
        except (ValueError, UnicodeError, OSError):
            accepted = False
        if not accepted:
            self.reject(401, "访问令牌无效。")
            return
        lengths = self.headers.get_all("Content-Length") or []
        if route == READ:
            if lengths not in ([], ["0"]):
                self.reject(400, "状态接口不接受请求体。")
                return
            payload = None
        else:
            if (len(lengths) != 1 or not re.fullmatch(r"[1-9][0-9]{0,4}", lengths[0])
                    or int(lengths[0]) > LIMIT
                    or self.headers.get_all("Content-Type") not in (
                       ["application/json"], ["application/json; charset=utf-8"])):
                self.reject(400, "请输入有效的 JSON 请求。")
                return
            payload = self.rfile.read(int(lengths[0]))
            if len(payload) != int(lengths[0]):
                self.reject(400, "请求不完整。")
                return
        origin = f"http://127.0.0.1:{args.jingd_port}"
        headers = {"Host": f"127.0.0.1:{args.jingd_port}", "Connection": "close"}
        if route in WRITES:
            headers.update({"Origin": origin, "Content-Type": "application/json"})
        connection = http.client.HTTPConnection("127.0.0.1", args.jingd_port, timeout=30)
        try:
            connection.request(self.command, self.path, payload, headers)
            response = connection.getresponse()
            content = response.read(LIMIT + 1)
            if (len(content) > LIMIT or not response.getheader("Content-Type", "").startswith("application/json")
                    or response.status not in (200, 400, 403, 409, 422, 500, 502)):
                raise ValueError("unexpected upstream response")
        except (OSError, http.client.HTTPException, ValueError):
            self.reject(502, "无法确认径服务状态。若刚提交了改动，请先刷新，不要重复操作。")
            return
        finally:
            connection.close()
        self.deliver(response.status, content)

def generate(path):
    # Startup command only. Rotation can atomically rename a new protected file.
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w", encoding="ascii") as stream:
        stream.write(secrets.token_hex(32) + "\n")
    print("令牌文件已生成；在受信任的本机终端查看，不要分享。")

def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--generate-token", type=Path)
    cli.add_argument("--token-file", type=Path)
    cli.add_argument("--cert", type=Path)
    cli.add_argument("--key", type=Path)
    cli.add_argument("--jingd-port", type=int, default=18680)
    cli.add_argument("--listen", default="127.0.0.1")
    cli.add_argument("--port", type=int, default=18781)
    cli.add_argument("--authority", help="客户端 HTTPS 地址的 Host（如 jing.lan:18781）")
    cli.add_argument("--allow-private-lan", action="store_true")
    args = cli.parse_args()
    if args.generate_token is not None:
        generate(args.generate_token)
        return
    if not all((args.token_file, args.cert, args.key)):
        cli.error("启动时需要 --token-file、--cert、--key")
    if not (1 <= args.port <= 65535 and 1 <= args.jingd_port <= 65535):
        cli.error("端口不合法")
    try:
        bind = ipaddress.IPv4Address(args.listen)
    except ipaddress.AddressValueError:
        cli.error("绑定必须是具体 IPv4 地址；不接受域名、通配或任意地址")
    if not any(bind in net for net in LAN) or (not bind.is_loopback and not args.allow_private_lan):
        cli.error("只允许本机，或经 --allow-private-lan 明确授权的私网 IP")
    if not args.authority:
        args.authority = args.listen if args.port == 443 else f"{args.listen}:{args.port}"
    if not re.fullmatch(r"[a-z0-9.-]{1,253}(?::[0-9]{1,5})?", args.authority, flags=re.ASCII):
        cli.error("Host 必须是小写域名或 IPv4，可附端口")
    try:
        token_file(args.token_file)
    except (ValueError, UnicodeError, OSError):
        cli.error("访问令牌文件不可用（格式或权限不合法）")
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_cert_chain(args.cert, args.key)
    pem = re.search(r"-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----",
                    args.cert.read_text(encoding="ascii"), re.S).group(0)
    import hashlib
    fingerprint = hashlib.sha256(ssl.PEM_cert_to_DER_cert(pem)).hexdigest()
    with PrivateServer(args, context) as host:
        host.server_name = "jing"
        print(f"工作台： https://{args.authority}\n证书 SHA-256：{fingerprint}", flush=True)
        if not bind.is_loopback:
            print("只用于受信私网；不要把此端口转发到公网。", flush=True)
        host.serve_forever()
if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
