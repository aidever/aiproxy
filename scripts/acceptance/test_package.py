"""Stage only the selected test binary, its versioned source, hashes and build notes."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess


def command(*args):
    return subprocess.check_output(args, text=True).strip()


def sha256(path):
    with path.open('rb') as data:
        digest = hashlib.sha256()
        for chunk in iter(lambda: data.read(1024 * 1024), b''):
            digest.update(chunk)
        return digest.hexdigest()


def main():
    notes = {
        'windows-amd64': 'Unsigned NSIS installer. Windows x64, requires x86-64-v2 for bundled Mihomo.',
        'macos-arm64': 'Ad hoc signature only. Not Developer ID signed or notarized. Apple Silicon only.',
        'linux-amd64': 'Linux amd64 ELF. Local Web console and explicit proxy only. Debug build, unsigned.',
        'linux-arm64': 'Linux arm64 ELF. Local Web console and explicit proxy only. Debug build, unsigned.',
        'android-arm64-v8a': 'Debug-signed APK built on Linux for ARM64. No physical device test is implied.',
        'android-x86_64': 'Debug-signed APK for the Android emulator. Not an ARM64 device test.',
    }
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('platform', choices=list(notes))
    parser.add_argument('payload', type=Path)
    parser.add_argument('directory', type=Path)
    parser.add_argument('--sidecars', nargs=2, type=Path)
    args = parser.parse_args()
    sha = command('git', 'rev-parse', 'HEAD')
    root = Path(command('git', 'rev-parse', '--show-toplevel'))
    if sha != os.environ['GITHUB_SHA'] or not re.fullmatch(r'[a-f0-9]{40}',sha):
        raise SystemExit('Candidate source revision differs from checkout')
    if not args.payload.is_file() or args.payload.stat().st_size == 0:
        raise SystemExit('Missing test binary')
    out = args.directory.resolve()
    out.mkdir(parents=True, exist_ok=False)
    shutil.copyfile(args.payload, out / args.payload.name)
    shutil.copyfile(root / 'LICENSE', out / 'LICENSE')
    src = f'Jing-source-{sha}'
    subprocess.run(['git', '-C', str(root), 'archive', '--format=tar.gz', f'--prefix={src}/',
                    f'--output={out.resolve() / (src + ".tar.gz")}', sha], check=True)
    text = [
        'Jing · internal test candidate, not a release', notes[args.platform], '',
        f'Git revision: {sha}',
        f'Source: https://github.com/aidever/aiproxy/tree/{sha}',
        f'CI: https://github.com/aidever/aiproxy/actions/runs/{os.environ["GITHUB_RUN_ID"]}',
        'GPLv3 application source, build scripts, dependency locks and modified Jing service:',
        f'{src}.tar.gz (only files tracked at this exact revision, no generated installers).',
        'Upstream: https://github.com/clash-verge-rev/clash-verge-rev/tree/ed1ec332e16afa6fbae03cda5cd821afe263abaa',
        'Pinned dependencies: Cargo.lock, pnpm-lock.yaml, vendor/jing-service/Cargo.lock,',
        'src-tauri/android-vpn/native/go.mod and go.sum. Build recipes are under .github/workflows.',
    ]
    if args.platform.startswith(('windows-', 'macos-')):
        if not args.sidecars:
            raise SystemExit('Desktop packages require both Mihomo sources')
        for exe in args.sidecars:
            # Inspect binary metadata; never run an external binary to discover its source.
            info = command('go', 'version', '-m', str(exe))
            revision = re.search(r'vcs\.revision=([a-f0-9]{40})', info)
            if not revision:
                raise SystemExit(f'No embedded Mihomo revision in {exe.name}')
            text += [f'{exe.name} SHA256: {sha256(exe)}',
                     f'Mihomo source: https://github.com/MetaCubeX/mihomo/tree/{revision[1]}']
            if 'vcs.modified=true' in info:
                text.append('The upstream Go binary reports a modified build tree; not a reproducibility claim.')
    else:
        if args.platform.startswith('linux-'):
            version = os.environ['MIHOMO_VERSION']
            text += ['Run ./start.sh after unpacking the test tarball.',
                     'Web UI: http://127.0.0.1:18680/ ; HTTP/SOCKS: 127.0.0.1:18682.',
                     'See docs/HEADLESS-LINUX.md for configuration, AI access and limits.']
        else:
            go_mod = Path('src-tauri/android-vpn/native/go.mod').read_text()
            version = re.search(r'github\.com/metacubex/mihomo (v[.0-9]+)', go_mod)[1]
        text.append(f'Mihomo source: https://github.com/MetaCubeX/mihomo/tree/{version}')
    (out / 'BUILD.txt').write_text('\n'.join(text) + '\n', encoding='utf-8')
    lines = [f'{sha256(path)}  {path.name}' for path in sorted(out.iterdir())]
    (out / 'SHA256SUMS').write_bytes(('\n'.join(lines) + '\n').encode())
    print('\n'.join(lines))


if __name__ == '__main__':
    main()
