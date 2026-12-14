#!/bin/bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"
ARCH=${JING_PACKAGE_ARCH:-$(uname -m)}
if [[ "$(uname -s)" != Darwin || "$(uname -m)" != "$ARCH" ]]; then
  echo "Expected a native macOS $ARCH runner, got $(uname -sm)." >&2
  exit 1
fi
CORE_VERSION=v1.19.34
CORE_COMMIT=0455d0d28c4526937380505153e65a843d8612e8
case "$ARCH" in
  arm64)
    ASSET="mihomo-darwin-arm64-${CORE_VERSION}.gz"
    DIGEST=1a7a20eca63fbbaec90137717465bfde488d0db2a3a79b8fadebf9b2545b6e4c ;;
  x86_64)
    ASSET="mihomo-darwin-amd64-compatible-${CORE_VERSION}.gz"
    DIGEST=703bceaa494732fa456f47e6ac2f06bf0bc5593d4c927d5f61e10f1a31039c37 ;;
  *) echo "Unsupported macOS architecture: $ARCH" >&2; exit 1 ;;
esac
COMMIT=$(git rev-parse HEAD)
SHORT=$(git rev-parse --short=12 HEAD)
NAME="Jing-Workbench-Preview-macOS-$ARCH-$SHORT"
OUT=${JING_PACKAGE_OUT:-"$ROOT/dist/macos"}
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
WORK=$(mktemp -d "${TMPDIR:-/tmp}/jing-mac.XXXXXXXX")
trap 'rm -rf "$WORK"' EXIT
STAGE="$WORK/stage/$NAME"
ARCHIVE="$OUT/$NAME.zip"
mkdir -p "$STAGE/bin" "$STAGE/examples"
fetch() {
  curl --fail --silent --show-error --location --retry 3 --proto '=https' \
    --tlsv1.2 --connect-timeout 20 --max-time 240 "$1" -o "$2"
}
fetch "https://github.com/MetaCubeX/mihomo/releases/download/$CORE_VERSION/$ASSET" "$WORK/core.gz"
printf '%s  %s\n' "$DIGEST" "$WORK/core.gz" | shasum -a 256 -c -
gzip -dc "$WORK/core.gz" >"$STAGE/bin/mihomo"
chmod 0755 "$STAGE/bin/mihomo"
# rustup shipped by GitHub-hosted macOS images; set no global default toolchain.
rustup toolchain install stable --profile minimal
cargo +stable test --locked --workspace
CARGO_TARGET_DIR="$WORK/cargo" cargo +stable build --release --locked -p jingd
install -m 0755 "$WORK/cargo/release/jingd" "$STAGE/bin/jingd"
/usr/bin/codesign --force --sign - --timestamp=none "$STAGE/bin/jingd"
/usr/bin/codesign --verify --strict "$STAGE/bin/jingd"
test "$(lipo -archs "$STAGE/bin/jingd")" = "$ARCH"
test "$(lipo -archs "$STAGE/bin/mihomo")" = "$ARCH"
"$STAGE/bin/mihomo" -v | grep -F "$CORE_VERSION"
install -m 0755 scripts/macos/Start-Jing.command "$STAGE/Start-Jing.command"
install -m 0644 examples/base.yaml "$STAGE/examples/base.yaml"
install -m 0644 LICENSE "$STAGE/LICENSE-jing.txt"
fetch "https://raw.githubusercontent.com/MetaCubeX/mihomo/$CORE_COMMIT/LICENSE" "$STAGE/LICENSE-mihomo.txt"
{
  printf 'Jing commit: %s\nMihomo: %s (%s)\nOfficial Mihomo gzip SHA-256: %s\n' "$COMMIT" "$CORE_VERSION" "$CORE_COMMIT" "$DIGEST"
  printf 'Source archives are adjacent to this ZIP in the published build artifact.\n'
  printf 'Jing: https://github.com/aidever/aiproxy/tree/%s\n' "$COMMIT"
  printf 'Mihomo: https://github.com/MetaCubeX/mihomo/tree/%s\n' "$CORE_COMMIT"
  rustc +stable --version
  sw_vers
} >"$STAGE/BUILD.txt"
cat >"$STAGE/README.txt" <<'EOF'
径 · macOS 浏览器工作台预览 / Jing Web Workbench Preview

1. 解压后进入文件夹，双击 Start-Jing.command。默认浏览器打开 http://127.0.0.1:18680。
2. 不用登录。输入「让 example.com 走 REJECT」体验预览、应用、撤销。
3. 可选：只给测试客户端设置 HTTP/SOCKS 127.0.0.1:18682。不会修改系统代理、DNS 或 VPN。
4. 要停止服务，在打开它的终端按 Control-C。只关闭网页不会停止。
5. 这个 ZIP 不是 .app，不含 Tauri、TUN、系统代理接管、OpenAI OAuth 或 Apple 公证。若 macOS
   提示，在确认来源后按系统提示对该预览单独授权；不需要也不要关闭系统安全功能。
   终端也可以运行：bash ./Start-Jing.command。
6. 数据默认保存在 ~/Library/Application Support/Jing Preview。可按需用环境变量 JING_STATE_DIR
   切换独立状态目录；JING_BASE_CONFIG 指定自己的已审核 Clash YAML。不要导入不可信配置。
   端口冲突时可显式设置 JING_WEB_PORT、JING_CONTROL_PORT、JING_MIXED_PORT 为互不相同的空闲端口。

默认使用无模型的规则句式。若自行配置 Responses 接口，只能用应用支持的 API Key 方式。
已打包此构建的 jingd 和该架构的 Mihomo，无需另外安装 Rust 或 Mihomo。
EOF
ditto -c -k --keepParent "$STAGE" "$WORK/preview.zip"
ditto -x -k "$WORK/preview.zip" "$WORK/extracted"
UNPACKED="$WORK/extracted/$NAME"
# Smoke the exact binaries as extracted by the user, not the temporary build products.
env -u DISPLAY -u WAYLAND_DISPLAY python3 tests/headless.py "$UNPACKED/bin/jingd" "$UNPACKED/bin/mihomo"
python3 scripts/macos/smoke-launcher.py "$UNPACKED/Start-Jing.command"
git archive --format=tar.gz --prefix="jing-$SHORT/" -o "$WORK/jing-source.tar.gz" HEAD
fetch "https://codeload.github.com/MetaCubeX/mihomo/tar.gz/$CORE_COMMIT" "$WORK/mihomo-source.tar.gz"
tar -tzf "$WORK/mihomo-source.tar.gz" >"$WORK/mihomo-source-members"
grep -qE '/LICENSE$' "$WORK/mihomo-source-members"
install -m 0644 "$WORK/preview.zip" "$ARCHIVE"
install -m 0644 "$WORK/jing-source.tar.gz" "$OUT/jing-$SHORT-source.tar.gz"
install -m 0644 "$WORK/mihomo-source.tar.gz" "$OUT/mihomo-$CORE_VERSION-source.tar.gz"
(cd "$OUT" && shasum -a 256 "$NAME.zip" "jing-$SHORT-source.tar.gz" "mihomo-$CORE_VERSION-source.tar.gz" >"$NAME.sha256")
printf 'Package validated: %s\n' "$ARCHIVE"
