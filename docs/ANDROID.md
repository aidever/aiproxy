# Jing for Android

The Android build uses this repository's Tauri WebView and original React
components. Unlike the desktop app, it does not invoke a system proxy helper
or executable sidecar. Android's foreground VPN service establishes the TUN
device after system consent and passes its file descriptor to the embedded
Mihomo engine. The engine protects outgoing sockets through Android to prevent
the tunnel from feeding back into itself. Starting is always explicit.
Stopping or revoking consent releases the tunnel.

## Build

Install the pinned repository Rust/Node dependencies, Go 1.25.5, Android SDK,
NDK r28c and JDK 21. Set `ANDROID_HOME` and `NDK_HOME`, and add the matching
Rust target (`aarch64-linux-android` for phones or `x86_64-linux-android` for
an emulator). Use the official Tauri CLI via:

```sh
pnpm install --frozen-lockfile
scripts/android-build.sh aarch64 --debug
```

The build generates the Android project, overlays the VPN service and Kotlin
plugin, and bundles the matching Mihomo JNI library. Set
`JING_ANDROID_SDK_API=36` if the stable SDK repository available to you lacks
the API 37 used by the pinned Tauri template. The application ID is
`cn.jingproxy.verge`; it does not replace any previous standalone prototype
or Clash Verge installation.

## Android profile and engine scope

Local YAML and explicitly added HTTPS subscriptions can be stored privately,
activated, refreshed or deleted when the VPN is stopped. Subscription downloads
reuse the workspace's Clash Verge subscription parser; redirects, cleartext
HTTP, and documents above 1 MiB are rejected. Imported profiles require
explicit rules. Offline `type: inline` rule or proxy providers are supported. Remote provider
URLs, local provider paths, and user-defined bind listeners are not supported
by this Android path; they are rejected before saving. Subscription URLs and node
credentials are not included in lists or logs. An active VPN shows live
Mihomo rule rows and lets users select real group members; current node
selection is scoped to the run. Advanced desktop proxy controls, app-scoped
routing, always-on VPN, and hot profile changes are not exposed.

Built-in rules send ordinary connections directly; adding a VPN tunnel does
not by itself change the public egress IP. Built-in DNS upstreams are
1.1.1.1 and 9.9.9.9. These defaults do not imply that Android Private DNS,
IPv6 egress or every proxy protocol has been verified.

The pinned engine is Mihomo v1.19.17
(`a001b1b11008ba469442e5e59b058dd032263470`, GPL-3.0). Its Android TUN pattern
is based on MetaCubeX/ClashMetaForAndroid. See the root LICENSE and
`src-tauri/android-vpn/native/go.mod` for the source and version pins.

## AI-assisted rule changes

The same rule-review dialog is available while an imported profile is active
in the real Android VPN. Android supports an API key and a custom Responses
endpoint, not ChatGPT OAuth. The key is held in memory. The assistant previews
and proposes only; actual rules change only after the user's review.

Approved rules are saved separately from the imported profile or downloaded
subscription. Their revision binds the actual VPN start, profile generation,
and reviewed rules. A process stop or profile change invalidates old approval.
Android checks the same native proxy targets again before swapping the live
rule list; no VPN restart or replacement of DNS or node state is required.
New connections use the new rules. A failed persistence operation restores the
previous live rules and a confirmed write issues a single undo receipt.
