#!/usr/bin/env bash
# The order a person actually uses, as a gate of its own.
#
# Fetch a subscription, then connect. That is the ordinary sequence - a link arrives, it is
# pasted, the tunnel goes up - and it is the one that has twice left the core saying
# "missing default interface" while the app said connected. net-ci94 caught the second
# sighting from the tile's cold start, after the subscription gate had left nodes behind; the
# network gate's own ordering comment describes the first and calls it isolated.
#
# This gate reproduces it on purpose and in order, and requires traffic at the end. It is the
# last gate in the workflow so a failure here never hides the others, and it is expected to be
# red until the core's default-interface problem is fixed: a test that passes before the fix
# would be testing nothing.
set -euo pipefail
apk=${1:?Pass the x86_64 APK built with the net-ci feature}
artifact=${2:-evidence-order}
relay_port=8443
mkdir -p "$artifact"
app=com.v2rust.client
entry="$app/com.v2rust.client.ConnectedActivity"
export ANDROID_SERIAL=${ANDROID_SERIAL:-emulator-5554}
adb_run() { timeout 60 adb "$@"; }
markers() { adb_run logcat -d -v brief -s v2rust-phase2 v2rust-phase4 > "$artifact/markers.txt" 2>&1 || true; }
marker_count() {
  local count
  count=$(grep -Ec "$1" "$artifact/markers.txt" 2>/dev/null) || count=0
  echo "$count"
}
relay=
finish() {
  local rc=$?
  adb_run logcat -d -v threadtime -s v2rust-phase2 v2rust-phase4 ActivityTaskManager AndroidRuntime libc DEBUG > "$artifact/android-log.txt" 2>&1 || true
  adb_run logcat -b crash -d -v threadtime > "$artifact/crash-log.txt" 2>&1 || true
  adb_run logcat -d -v threadtime > "$artifact/full-logcat.txt" 2>&1 || true
  adb_run root > /dev/null 2>&1 || true
  for _ in $(seq 1 10); do
    [[ $(adb_run shell id -u 2>/dev/null | tr -d '\r') == 0 ]] && break
    sleep 2
  done
  adb_run shell cat /data/data/$app/files/core.log > "$artifact/core.log" 2>&1 || true
  adb_run shell "ip route; echo --- rules; ip rule show" > "$artifact/routes.txt" 2>&1 || true
  adb_run exec-out screencap -p > "$artifact/failure.png" 2>/dev/null || true
  [[ -n $relay ]] && kill "$relay" 2>/dev/null || true
  exit "$rc"
}
trap finish EXIT

python3 ci/vless-relay.py --port "$relay_port" --dns-port 5353 --http-port 8081 > "$artifact/relay.log" 2>&1 &
relay=$!
sleep 2
grep -Fq "relay listening on $relay_port" "$artifact/relay.log"

{
  sha256sum "$apk"
  echo "API: $(adb_run shell getprop ro.build.version.sdk | tr -d '\r')"
  echo "ABI exercised: $(adb_run shell getprop ro.product.cpu.abi | tr -d '\r')"
} | tee -a "$artifact/smoke.txt"

adb_run shell input keyevent KEYCODE_WAKEUP > /dev/null 2>&1 || true
adb_run shell wm dismiss-keyguard > /dev/null 2>&1 || true
# A fresh store, so the only thing that happens between the install and the tunnel is the
# subscription this gate fetches.
adb_run shell pm clear "$app" > "$artifact/clear.txt" 2>&1 || true
cat "$artifact/clear.txt" >> "$artifact/smoke.txt"
adb_run install --no-streaming -t "$apk" | tee "$artifact/install.txt"
grep -Fxq 'Success' "$artifact/install.txt"
adb_run shell pm grant "$app" android.permission.POST_NOTIFICATIONS > /dev/null 2>&1 || true
adb_run root > /dev/null 2>&1 || true
for _ in $(seq 1 20); do
  [[ $(adb_run shell id -u 2>/dev/null | tr -d '\r') == 0 ]] && break
  sleep 2
done
hook() {
  adb_run shell "printf '%s\n' '$1' > /data/data/$app/files/v2rust-hook.tmp && mv /data/data/$app/files/v2rust-hook.tmp /data/data/$app/files/v2rust-hook" \
    >> "$artifact/hook-log.txt" 2>&1 || true
}
adb_run shell am start -S -n "$entry" > /dev/null
for _ in $(seq 1 30); do
  markers
  grep -Fq 'mobile UI ready' "$artifact/markers.txt" && break
  sleep 2
done
grep -Fq 'mobile UI ready' "$artifact/markers.txt" || { echo 'The UI never rendered.' >&2; exit 1; }

# --- 1. a subscription, the way one arrives ---------------------------------------
hook "sub:http://10.0.2.2:8081/sub"
fetched=0
for _ in $(seq 1 20); do
  sleep 2
  markers
  if (( $(marker_count 'mobile UI subscription refreshed') > 0 )); then fetched=1; break; fi
done
(( fetched == 1 )) || { echo 'The subscription was never fetched.' >&2; exit 1; }
grep -E 'mobile UI subscription refreshed' "$artifact/markers.txt" | tail -1 | tee -a "$artifact/smoke.txt"
echo "PASS: a subscription was fetched before the tunnel was asked for" | tee -a "$artifact/smoke.txt"

# --- 2. then the tunnel, through the same path a tap takes ------------------------
hook tunnel:connect
connected=0
for _ in $(seq 1 60); do
  sleep 2
  markers
  if grep -Fq 'mobile UI state connected' "$artifact/markers.txt"; then connected=1; break; fi
  if adb_run shell uiautomator dump /sdcard/order-consent.xml > /dev/null 2>&1 \
    && adb_run pull /sdcard/order-consent.xml "$artifact/consent.xml" > /dev/null 2>&1; then
    point=$(python3 - "$artifact/consent.xml" <<'PY'
import re, sys
import xml.etree.ElementTree as ET
try:
    root = ET.parse(sys.argv[1]).getroot()
except Exception:
    raise SystemExit(1)
for node in root.iter('node'):
    if (node.get('text') or '').strip().upper() in {'OK', 'ALLOW', 'CONNECT', 'ACCEPT'}:
        m = re.match(r'\[(\d+),(\d+)\]\[(\d+),(\d+)\]', node.get('bounds') or '')
        if m:
            x1, y1, x2, y2 = (int(v) for v in m.groups())
            print((x1 + x2) // 2, (y1 + y2) // 2)
            raise SystemExit(0)
raise SystemExit(1)
PY
    ) && [[ -n $point ]] && adb_run shell input tap $point > /dev/null 2>&1 || true
  fi
done
(( connected == 1 )) || { echo 'The tunnel never reached the connected state.' >&2; exit 1; }
echo "PASS: the tunnel came up after the subscription" | tee -a "$artifact/smoke.txt"

# --- 3. and it has to carry something ---------------------------------------------
answer=
for attempt in 1 2 3; do
  answer=$(adb_run shell "sleep 6 | nc 1.2.3.4 80 2>&1" | tr -d '\r' || true)
  echo "request attempt $attempt after a subscription: ${answer:-<empty>}" | tee -a "$artifact/smoke.txt"
  [[ $answer == *"v2rust network gate"* ]] && break
  sleep 5
done
if [[ $answer != *"v2rust network gate"* ]]; then
  grep -E 'missing default interface' "$artifact/core.log" | tail -1 >> "$artifact/smoke.txt" || true
  echo 'A tunnel started after a subscription carried no traffic.' >&2
  exit 1
fi
echo "PASS: a tunnel started after a subscription carried a real request" | tee -a "$artifact/smoke.txt"
