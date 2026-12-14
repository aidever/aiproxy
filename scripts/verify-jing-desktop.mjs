import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const source = (name) =>
  readFileSync(fileURLToPath(new URL('../' + name, import.meta.url)), 'utf8')
const config = (name) => JSON.parse(source('src-tauri/' + name + '.json'))
const id = 'cn.jingproxy.verge'
const main = config('tauri.conf')
assert.equal(main.productName, 'Jing')
assert.equal(main.mainBinaryName, 'jing')
assert.equal(main.identifier, id)
assert.equal(main.bundle.createUpdaterArtifacts, false)
assert.ok(!main.plugins.updater)
assert.deepEqual(main.plugins['deep-link'].desktop.schemes, ['jing'])
assert.deepEqual(main.bundle.externalBin, [
  'sidecar/jing-mihomo',
  'sidecar/jing-mihomo-alpha',
])
for (const os of ['windows', 'macos', 'linux']) {
  assert.equal(config('tauri.' + os + '.conf').identifier, id)
}
for (const arch of ['x64', 'x86', 'arm64']) {
  assert.equal(config('webview2.' + arch).identifier, id)
}
const app = (name) => source('src-tauri/src/' + name + '.rs')
const svc = (name) => source('vendor/jing-service/src/' + name + '.rs')
const dirs = app('utils/dirs')
const channel = svc('channel')
const nsi = source('src-tauri/packages/windows/installer.nsi')
const prep = source('scripts/prebuild.mjs')
for (const name of [
  'jing-service',
  'jing-service-install',
  'jing-service-uninstall',
]) {
  assert.ok(
    source('vendor/jing-service/Cargo.toml').includes('name = "' + name + '"'),
  )
  assert.ok(prep.includes("'" + name + "'"))
}
assert.ok(
  source('src-tauri/Cargo.toml').includes('path = "../vendor/jing-service"'),
)
assert.ok(!prep.includes('resolveServiceRelease'))
assert.ok(prep.includes("'--locked'"))
assert.ok(channel.includes('macos_service_id: "' + id + '.service"'))
assert.ok(channel.includes('windows_service_name: "jing_service"'))
assert.ok(channel.includes('service_slug: "jing-service"'))
assert.ok(dirs.includes('APP_ID: &str = "' + id + '"'))
assert.ok(dirs.includes('app_home_dir()?.join("logs")'))
assert.ok(dirs.includes('jing-mihomo-sidecar-'))
assert.ok(svc('lib').includes('pipe\\jing-service'))
assert.ok(svc('lib').includes('/var/run/jing-service/service.sock'))
assert.ok(svc('execution').includes('jing-mihomo-alp"'))
assert.ok(nsi.includes('SimpleSC::ExistsService "jing_service"'))
assert.ok(nsi.includes('jing-service-install.exe'))
assert.ok(nsi.includes('jing-mihomo.exe'))
assert.ok(app('utils/init').includes('Classes\\\\Jing'))
for (const text of [
  nsi,
  channel,
  dirs,
  svc('bin/shared/mod'),
  app('utils/schtasks'),
  app('core/service'),
  app('utils/init'),
  svc('execution_windows'),
]) {
  assert.doesNotMatch(
    text,
    /io\.github\.clash|verge-mihomo|clash-meta\.exe|clash-verge-service\b|clash_verge_service\b|Clash[ -]Verge|Classes\\+Clash/i,
  )
}
for (const key of [
  'enable_global_hotkey',
  'enable_system_proxy',
  'enable_auto_launch',
  'enable_proxy_guard',
  'enable_tun_mode',
  'auto_check_update',
]) {
  assert.ok(app('config/verge').includes(key + ': Some(false)'), key)
}
for (const [key, port] of Object.entries({
  REDIR: 17895,
  TPROXY: 17896,
  MIXED: 17897,
  SOCKS: 17898,
  HTTP: 17899,
})) {
  assert.ok(
    app('constants').includes('DEFAULT_' + key + ': u16 = ' + port + ';'),
  )
}
assert.ok(app('constants').includes('127.0.0.1:19097'))
assert.ok(source('src/utils/mixed-port.ts').includes('?? 17897'))
assert.ok(
  source('crates/clash-verge-subscription/src/deep_link.rs').includes(
    'link.scheme(), "jing"',
  ),
)
assert.ok(!app('lib').includes('tauri_plugin_updater::Builder'))
console.log(
  'Jing desktop: independent app, service, startup, core, IPC and port defaults verified',
)

// A disabled setting must drop only a receipt, not apply a new "direct" transaction.
const serviceProxy = svc('core/proxy')
assert.match(
  serviceProxy,
  /clear_owned_proxy\(slot\)\.await\?;[^{}]*if matches!\(config, MacosProxyConfig::Disabled\) \{\s*return Ok\(ProxyApplyOutcome::Applied\);/,
)
assert.match(
  app('core/sysopt'),
  /if !verge\.enable_system_proxy\.unwrap_or_default\(\) \{\s*return self\.release_proxy_locked\(&mut proxy_state\)\.await;/,
)
