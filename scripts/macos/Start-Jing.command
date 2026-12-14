#!/bin/bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")" && pwd)
STATE=${JING_STATE_DIR:-"$HOME/Library/Application Support/Jing Preview"}
CONFIG=${JING_BASE_CONFIG:-"$ROOT/examples/base.yaml"}
WEB=${JING_WEB_PORT:-18680}
CONTROL=${JING_CONTROL_PORT:-18681}
MIXED=${JING_MIXED_PORT:-18682}
for port in "$WEB" "$CONTROL" "$MIXED"; do
  if [[ ! "$port" =~ ^[1-9][0-9]{0,4}$ ]] || (( port > 65535 )); then
    echo "Invalid preview port: $port" >&2
    exit 1
  fi
done
if [[ "$WEB" == "$CONTROL" || "$WEB" == "$MIXED" || "$CONTROL" == "$MIXED" ]]; then
  echo 'Workbench, control, and proxy ports must be distinct.' >&2
  exit 1
fi
umask 077
mkdir -p "$STATE"
export JING_WEB_PORT="$WEB" JING_CONTROL_PORT="$CONTROL" JING_MIXED_PORT="$MIXED"
URL="http://127.0.0.1:$WEB"
if [[ ${JING_NO_OPEN:-0} == 1 ]]; then
  exec "$ROOT/bin/jingd" "$ROOT/bin/mihomo" "$CONFIG" "$STATE"
fi
"$ROOT/bin/jingd" "$ROOT/bin/mihomo" "$CONFIG" "$STATE" &
PID=$!
cleanup() {
  if kill -0 "$PID" 2>/dev/null; then
    kill -TERM "$PID" 2>/dev/null || true
  fi
  wait "$PID" 2>/dev/null || true
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP
READY=0
for _ in {1..100}; do
  if ! kill -0 "$PID" 2>/dev/null; then
    echo 'Jing stopped before the Workbench opened. Check the error above.' >&2
    exit 1
  fi
  if /usr/bin/curl --noproxy '*' -fsS --max-time 1 "$URL/api/status" >/dev/null 2>&1; then
    READY=1
    break
  fi
  sleep 0.1
done
if [[ "$READY" != 1 ]]; then
  echo "Workbench startup timed out at $URL" >&2
  exit 1
fi
printf 'Workbench: %s\nExplicit HTTP/SOCKS proxy: 127.0.0.1:%s\nPress Control-C to stop.\n' "$URL" "$MIXED"
/usr/bin/open "$URL" || true
wait "$PID"
