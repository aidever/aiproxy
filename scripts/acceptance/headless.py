#!/usr/bin/env python3
"""Run the integrated rules workbench against a real Mihomo and local Responses fixture."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import hashlib
from http.client import HTTPConnection, HTTPException
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import sys
import tempfile
import threading
import time


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def request(port, path, payload=None, status=200):
    conn = HTTPConnection('127.0.0.1', port, timeout=8)
    try:
        headers = {'Origin': f'http://127.0.0.1:{port}', 'Content-Type': 'application/json'}
        conn.request('GET' if payload is None else 'POST', path,
                     None if payload is None else json.dumps(payload), headers)
        res = conn.getresponse()
        require(status is None or status == res.status, f'{path}: HTTP {res.status}, expected {status}')
        return res.read()
    finally:
        conn.close()


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, item):
        data = json.dumps(item).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path != '/probe':
            return self.send_error(404)
        self.server.hits += 1
        self.reply(self.server.nonce)

    def do_POST(self):
        if self.path != '/v1/responses' or self.headers.get('Authorization') != 'Bearer ' + self.server.key:
            return self.send_error(403)
        self.server.captures.append(self.rfile.read(int(self.headers['Content-Length'])))
        if hasattr(self.server, 'in_flight'):
            self.server.in_flight.set()
            if not self.server.release.wait(12):
                return self.send_error(504)
        answer = {'summary': 'Reject destination port', 'rules': [
            {'kind': 'DST-PORT', 'value': str(self.server.server_port), 'target': 'REJECT'}]}
        if hasattr(self.server, 'family_plan'):
            answer = self.server.family_plan
        self.reply({'status': 'completed', 'output': [{'type': 'message', 'role': 'assistant',
                    'content': [{'type': 'output_text', 'text': json.dumps(answer)}]}]})


def exercise(web, mixed, fixture, canaries):
    port = fixture.server_port

    def api(path, payload=None, status=200):
        data = request(web, '/api/' + path, payload, status)
        require(not any(secret.encode() in data for secret in canaries), f'secret in API {path}')
        return json.loads(data)

    def probe(allowed):
        before = fixture.hits
        try:
            data = request(mixed, f'http://127.0.0.1:{port}/probe', status=None)
            ok = data == json.dumps(fixture.nonce).encode()
        except (HTTPException, ConnectionError):
            ok = False
        require(ok == allowed and fixture.hits - before == int(allowed), 'unexpected mixed-port routing')
        require(api('runtime/status')['core']['version'], 'Mihomo unavailable')

    core = api('runtime/status')
    require(core['mixedPort'] == mixed, 'incorrect active mixed port')
    require(b'<html' in request(web, '/rules').lower(), 'no usable Web index')
    print('headless:', core['core']['version'], 'loopback', mixed)
    # The controller may be available a few milliseconds before the mixed listener.
    for _ in range(50):
        try:
            with socket.create_connection(('127.0.0.1', mixed), timeout=.3):
                break
        except OSError:
            time.sleep(.04)
    probe(True)
    def live_rules():
        # Hit counters and timestamps change on every probe.
        return [(rule['index'], rule['type'], rule['payload'], rule['proxy'], rule['extra']['disabled'])
                for rule in api('runtime/rules')['rules']]
    initial = live_rules()
    preview = api('ai/preview', {})
    require(not fixture.captures and preview['nodes'], 'preview must be local, with test node present')
    base = {key: preview[key] for key in ('profileId', 'revision')}
    require(base['revision'] == core['revision'], 'AI and core disagree on revision')
    require(b'<html' in request(web, '/proxies').lower(), 'no selector Web index')
    for node in ('QA', 'DIRECT'):
        api('runtime/selectors/select', {**base, 'group': 'Manual', 'node': node})
        selectors = api('runtime/selectors')
        require(any(g['name'] == 'Manual' and g['now'] == node for g in selectors['groups']),
                'Mihomo did not switch the selector')
    print('selector switch and readback: PASS')
    proposals = []
    for enabled in (False, True):
        item = api('ai/propose', {**base, 'providerId': preview['providers'][0]['providerId'],
                   'instruction': f'Reject destination port {port}', 'includeEndpoints': enabled})
        diff = item['diff']
        require(diff['added'] == [f'DST-PORT,{port},REJECT'] and diff['position'] == 'prepend'
                and diff['afterCount'] == diff['beforeCount'] + 1, 'unexpected diff')
        proposals.append({**base, 'proposalId': item['proposalId']})
    require(len(fixture.captures) == 2, 'unexpected model calls')
    for enabled, body in zip((False, True), fixture.captures):
        req = json.loads(body)
        require(req['model'] == 'fixture' and req['store'] is False, 'unexpected model or storage')
        require(not any(value.encode() in body for value in canaries), 'secret in model body')
        require((b'fixture.invalid' in body) == enabled, 'endpoint consent ignored')
    require(api('runtime/status')['revision'] == base['revision'], 'proposal changed state')
    probe(True)
    print('local preview, Responses privacy, endpoint opt-in, non-mutating exact diff: PASS')
    applied = api('ai/apply', proposals[0])
    require(applied['revision'] != base['revision'], 'missing revision change')
    rules = api('runtime/rules')['rules']
    require(len(rules) == len(initial) + 1 and rules[0]['proxy'] == 'REJECT'
            and rules[0]['payload'] == str(port), 'confirmed rule missing in live Mihomo')
    probe(False)
    api('ai/apply', proposals[1], 409)
    require(api('runtime/status')['revision'] == applied['revision'], 'stale proposal changed state')
    rollback = api('ai/rollback', {'profileId': base['profileId'], 'revision': applied['revision'],
                                    'rollbackId': applied['rollbackId']})
    require(rollback['revision'] not in (base['revision'], applied['revision']), 'rollback reused revision')
    require(live_rules() == initial, 'rollback did not restore live rules')
    probe(True)
    print('confirmation, real mixed-port allow/reject/allow, stale revision 409, rollback: PASS')


def rule_families(web, fixture):
    """Use all supported rule types and a named group, then restore the profile."""
    def api(path, data=None):
        return json.loads(request(web, '/api/' + path, data))

    families = [
        ('DOMAIN', 'work.example.org'), ('DOMAIN-SUFFIX', 'example.com'),
        ('IP-CIDR', '192.0.2.0/24'), ('IP-CIDR6', '2001:db8::/32'), ('DST-PORT', '37492'),
    ]
    context = api('ai/preview', {})
    base = {key: context[key] for key in ('profileId', 'revision')}
    alias = 'GROUP_' + str(context['targets'].index('Manual'))
    fixture.family_plan = {'summary': 'Use selected policy', 'rules': [
        {'kind': kind, 'value': value, 'target': alias} for kind, value in families]}
    try:
        proposal = api('ai/propose', {**base, 'instruction': 'Route these test destinations via [Manual]',
                                      'providerId': context['providers'][0]['providerId']})
    finally:
        del fixture.family_plan
    require(alias.encode() in fixture.captures[-1] and b'Manual' not in fixture.captures[-1],
            'a routing alias revealed the group name')
    require(proposal['diff']['added'] == [f'{k},{v},Manual' for k, v in families], 'incorrect review')
    change = api('ai/apply', {**base, 'proposalId': proposal['proposalId']})
    rules = api('runtime/rules')['rules']
    require([(r['payload'], r['proxy']) for r in rules[:-1]] == [(v, 'Manual') for _, v in families],
            'rule group or payload changed in Mihomo')
    api('ai/rollback', {**change, 'profileId': base['profileId']})
    require(len(api('runtime/rules')['rules']) == 1, 'rollback left generated rules behind')
    print('Named group alias and domain, suffix, IPv4, IPv6, destination port activation: PASS')


def switch_during_preview(web, fixture):
    """A slow remote proposal must not lock the catalog or apply to a new profile."""
    def api(path, data=None, status=200):
        return json.loads(request(web, '/api/' + path, data, status))

    name = 'Switch during preview'
    listing = api('profiles/import', {'name': name, 'yaml': 'rules:\n  - MATCH,REJECT\n'})
    target = next(p['id'] for p in listing['profiles'] if p['name'] == name)
    active = listing['activeId']
    view = api('ai/preview', {})
    fixture.in_flight = threading.Event()
    fixture.release = threading.Event()
    with ThreadPoolExecutor(max_workers=1) as pool:
        stale = pool.submit(api, 'ai/propose', {
            'profileId': view['profileId'], 'revision': view['revision'],
            'instruction': f'Reject destination port {fixture.server_port}',
            'providerId': view['providers'][0]['providerId'],
        }, 409)
        try:
            require(fixture.in_flight.wait(4), 'model request never arrived')
            changed = api('profiles/switch', {'expectedActiveId': active, 'id': target})
            require(changed['activeId'] == target, 'profile switch blocked by proposal')
            require(api('runtime/status')['core']['version'], 'Mihomo unavailable while planning')
            require(api('runtime/rules')['rules'][-1]['proxy'] == 'REJECT', 'wrong profile active')
        finally:
            fixture.release.set()
        stale.result(timeout=4)
    api('profiles/switch', {'expectedActiveId': target, 'id': active})
    require(api('runtime/rules')['rules'][-1]['proxy'] == 'DIRECT', 'original profile not restored')
    print('Profile switch without waiting for the model, stale preview rejected: PASS')


def main(server, mihomo, web_dir):
    with tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(('127.0.0.1', 0), Fixture) as fixture:
        fixture.captures, fixture.hits, fixture.nonce = [], 0, secrets.token_hex()
        password, cookie, fixture.key = (secrets.token_hex() for _ in range(3))
        profile = Path(tmp) / 'source.yaml'
        profile.write_text(f"""mode: rule
log-level: warning
proxies:
  - {{name: QA, type: http, server: fixture.invalid, port: 8443, username: tester, password: '{password}'}}
proxy-groups:
  - {{name: Manual, type: select, proxies: [DIRECT, QA]}}
rules:
  - MATCH,DIRECT
secret: '{cookie}'
""")
        original = hashlib.sha256(profile.read_bytes()).digest()
        with ExitStack() as stack:
            sockets = [stack.enter_context(socket.socket()) for _ in range(3)]
            for sock in sockets:
                sock.bind(('127.0.0.1', 0))
            web, control, mixed = [s.getsockname()[1] for s in sockets]
        env = dict(PATH=os.environ['PATH'], HOME=tmp, VERGE_WEB_PORT=str(web),
                   VERGE_MIXED_PORT=str(mixed), VERGE_CONTROL_PORT=str(control),
                   VERGE_AI_BASE_URL=f'http://127.0.0.1:{fixture.server_port}/v1',
                   VERGE_AI_MODEL='fixture', VERGE_AI_API_KEY=fixture.key)
        threading.Thread(target=fixture.serve_forever, daemon=True).start()
        proc = subprocess.Popen([server, mihomo, profile, Path(tmp) / 'state', web_dir], env=env)
        try:
            for _ in range(100):
                require(proc.poll() is None, 'headless exited before readiness')
                try:
                    request(web, '/api/runtime/status')
                    break
                except (ConnectionError, HTTPException):
                    time.sleep(.15)
            exercise(web, mixed, fixture, (password, cookie, fixture.key))
            if chrome := os.environ.get('VERGE_TEST_CHROME'):
                from headless_browser import exercise_browser
                exercise_browser(chrome, web, fixture.server_port, request, require)
            rule_families(web, fixture)
            switch_during_preview(web, fixture)
            require(original == hashlib.sha256(profile.read_bytes()).digest(), 'source profile modified')
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=6)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
            fixture.shutdown()


if __name__ == '__main__':
    if len(sys.argv) != 4:
        sys.exit('usage: headless.py <clash-verge-headless> <mihomo> <dist-headless>')
    main(*(Path(arg).resolve(strict=True) for arg in sys.argv[1:]))
