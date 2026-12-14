#!/usr/bin/env python3
"""Bounded local-only headless profile import/restart test."""
from contextlib import ExitStack
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import ssl, threading, secrets
from pathlib import Path
import json, os, socket, subprocess, sys, tempfile, time

def main(binary, engine, dist):
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        base = directory / 'source.yaml'
        base.write_text('rules:\n  - MATCH,DIRECT\n')
        with ExitStack() as stack:
            socks = [stack.enter_context(socket.socket()) for _ in range(3)]
            for sock in socks:
                sock.bind(('127.0.0.1', 0))
            web, control, mixed = [sock.getsockname()[1] for sock in socks]
        env = dict(PATH=os.environ['PATH'], HOME=tmp, VERGE_WEB_PORT=str(web),
                   VERGE_CONTROL_PORT=str(control), VERGE_MIXED_PORT=str(mixed))
        cert, key = directory / 'fixture.pem', directory / 'key.pem'
        ca, ca_key, csr, ext = [directory / n for n in ('ca.pem', 'ca.key', 'leaf.csr', 'extensions.cnf')]
        ext.write_text('subjectAltName=IP:127.0.0.1\nbasicConstraints=critical,CA:FALSE\nextendedKeyUsage=serverAuth\n')
        def openssl(*args):
            subprocess.run(['openssl', *map(str,args)], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        openssl('req','-x509','-newkey','rsa:2048','-nodes','-days','1','-subj','/CN=Fixture root',
                '-addext','basicConstraints=critical,CA:TRUE','-keyout',ca_key,'-out',ca)
        openssl('req','-new','-newkey','rsa:2048','-nodes','-subj','/CN=127.0.0.1','-keyout',key,'-out',csr)
        openssl('x509','-req','-in',csr,'-CA',ca,'-CAkey',ca_key,'-CAcreateserial','-days','1','-extfile',ext,'-out',cert)
        env['SSL_CERT_FILE'] = str(ca)
        env['SSL_CERT_DIR'] = tmp
        token = secrets.token_urlsafe(20)
        hits = []
        class Subscription(BaseHTTPRequestHandler):
            def do_GET(self):
                hits.append(self.path)
                if self.path != '/subscription?token=' + token:
                    return self.send_error(403)
                body = b'proxies: []\nrules:\n  - MATCH,DIRECT\n'
                self.send_response(200)
                self.send_header('Content-Length', str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            def log_message(self,*args):
                pass
        tls = ThreadingHTTPServer(('127.0.0.1',0), Subscription)
        context=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(cert,key)
        tls.socket=context.wrap_socket(tls.socket,server_side=True)
        threading.Thread(target=tls.serve_forever,daemon=True).start()
        def request(path, data=None, code=200):
            conn = HTTPConnection('127.0.0.1', web, timeout=7)
            try:
                conn.request('GET' if data is None else 'POST', path,
                    None if data is None else json.dumps(data),
                    {'Origin':f'http://127.0.0.1:{web}', 'Content-Type':'application/json'})
                res = conn.getresponse()
                body = res.read()
                assert res.status == code, (path, res.status, body)
                return json.loads(body) if path.startswith('/api/') else body
            finally:
                conn.close()
        def start():
            proc = subprocess.Popen([str(binary), str(engine), str(base), str(directory / 'state'), str(dist)],env=env)
            try:
                for _ in range(90):
                    assert proc.poll() is None, proc.poll()
                    try:
                        request('/api/runtime/status')
                        return proc
                    except (ConnectionError, TimeoutError):
                        time.sleep(.15)
                raise RuntimeError('readiness timeout')
            except BaseException:
                stop(proc)
                raise
        def stop(proc):
            proc.terminate()
            proc.wait(timeout=10)
        proc = start()
        try:
            assert b'<html' in request('/profile').lower()
            base_view = request('/api/ai/preview', {})
            assert request('/api/profiles')['activeId'] == 'initial'
            entries = request('/api/profiles/import', {
                'name':'Fixture deny', 'yaml':'rules:\n  - MATCH,REJECT\n',
            })
            new = entries['profiles'][1]['id']
            assert entries['activeId'] == 'initial'
            request('/api/profiles/switch', {'id':new,'expectedActiveId':'initial'})
            assert request('/api/runtime/rules')['rules'][-1]['proxy'] == 'REJECT'
            new_view = request('/api/ai/preview', {})
            assert new_view['profileId'] != base_view['profileId']
            assert new_view['revision'] != base_view['revision']
            request('/api/profiles/switch', {'id':'initial','expectedActiveId':'initial'}, 409)
            invalid = request('/api/profiles/import', {
                'name':'Fixture invalid','yaml':'rules:\n  - UNSUPPORTED,fixture.invalid,REJECT\n',
            })['profiles'][-1]['id']
            request('/api/profiles/switch', {'id':invalid,'expectedActiveId':new}, 422)
            assert request('/api/profiles')['activeId'] == new
            assert request('/api/runtime/rules')['rules'][-1]['proxy'] == 'REJECT'
            link = f'https://127.0.0.1:{tls.server_port}/subscription?token={token}'
            remote = request('/api/profiles/import', {'name':'Fixture HTTPS','subscriptionUrl':link})
            assert remote['profiles'][-1]['type'] == 'remote'
            assert len(hits) == 1
            assert token not in json.dumps(remote)
            assert token not in (directory/'state/catalog/profiles.yaml').read_text()
            request('/api/profiles/import', {'name':'Block plaintext','subscriptionUrl':'http://127.0.0.1:1'}, 422)
        finally:
            stop(proc)
        proc = start()
        try:
            assert request('/api/profiles')['activeId'] == new
            assert request('/api/runtime/rules')['rules'][-1]['proxy'] == 'REJECT'
            request('/api/profiles/switch', {'id':'initial','expectedActiveId':new})
            assert request('/api/ai/preview', {})['revision'] != base_view['revision']
            assert request('/api/runtime/rules')['rules'][-1]['proxy'] == 'DIRECT'
        finally:
            stop(proc)
        assert base.read_text() == 'rules:\n  - MATCH,DIRECT\n'
        tls.shutdown(); tls.server_close()
        print('HTTPS subscription (fixture TLS, token omitted), YAML import, live profile switch, stale switch, invalid profile recovery, restart, readonly original: PASS')

if __name__ == '__main__':
    main(*(Path(arg).resolve(strict=True) for arg in sys.argv[1:]))
