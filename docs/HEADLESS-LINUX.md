# Clash Verge headless preview on Linux

The CLI runs the upstream Clash Verge renderer and Mihomo without a display server or Tauri. It serves the original style and upstream Rules page in a local browser and uses the same active profile for rules, node selection, and AI proposals.

```sh
cargo build --locked -p clash-verge-headless
pnpm install --frozen-lockfile
pnpm exec vite build --mode headless
env -u DISPLAY -u WAYLAND_DISPLAY \
  ./target/debug/clash-verge-headless /path/to/mihomo /path/to/known-profile.yaml ./local-state ./dist-headless
```

- Web: http://127.0.0.1:18680; explicit HTTP/SOCKS proxy: 127.0.0.1:18682.
- `VERGE_WEB_PORT`, `VERGE_CONTROL_PORT`, and `VERGE_MIXED_PORT` override the distinct ports.
- Use the literal numeric loopback URL in the browser. Direct LAN/WAN access is not supported. The service does not need root, a system tray or OS-wide proxy.
- Profiles can import local YAML or make a one-off fetch of a direct HTTPS subscription. Redirects and plaintext HTTP are not accepted, URLs are not stored, and imports don't activate without an explicit action. A subscription that requires recurring updates or a redirect must currently be imported manually.
- Switching profiles restarts the actual Mihomo process, which may interrupt existing connections. The new profile's rules, proxy selection, and AI context are read from the same process. If activation is rejected, the previous profile is restarted and the selection stays unchanged.
- The launch profile YAML is read-only; other profiles and recoverable rule overlays are in the local state directory. Use a separate state directory if replacing the launch profile's YAML. Back up that directory privately if you need to keep imported profiles.
- Desktop OS integration (system proxy, TUN, service, tray, notifications, update/signing) is intentionally absent. Web AI provider secrets, if used, are provided only in startup environment variables.
