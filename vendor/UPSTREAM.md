# Upstream source

The subscription decoder is copied from Clash Verge Rev, development commit
[ed1ec332e16afa6fbae03cda5cd821afe263abaa](https://github.com/clash-verge-rev/clash-verge-rev/tree/ed1ec332e16afa6fbae03cda5cd821afe263abaa/crates/clash-verge-subscription).
Its source and package manifest are retained under `vendor/clash-verge-subscription` under the upstream GPL-3.0 license (see `LICENSE`). Workspace dependency values are defined locally. This repository takes a selective source-fork approach; it is not a GitHub network fork or a copy of the upstream Tauri application.

The `jingd` runtime uses the upstream decoder to recognize and parse a trusted local base YAML. It does not yet implement subscription URL fetching or upstream profile updates. Mihomo is an independently installed executable; this repository does not bundle its binary.
