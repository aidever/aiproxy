# Jing privileged service

Fork of [clash-verge-service-ipc](https://github.com/clash-verge-rev/clash-verge-service-ipc/tree/3e06ff153e9cb19ae20e0a61f861b371d3f7b2aa), the exact dependency pinned by Verge dev ed1ec332. GPL-3.0; see LICENSE. Original author credits are retained in Cargo.toml.

2026-12-14: adapted by the Jing project. Service registration, bundled binaries, core allowlists, process checks, storage, lock names, IPC endpoints and macOS identities belong to Jing. No inherited helper is removed. This directory contains the library, executable sources, tests, resources and standalone lockfile. It excludes upstream CI, release scripts and development tools.

The Tauri client uses the library by path; scripts/prebuild.mjs builds the three binaries from this same tree with --locked. Do not replace them with stock service binaries. Regenerate and audit both lockfiles when updating.
