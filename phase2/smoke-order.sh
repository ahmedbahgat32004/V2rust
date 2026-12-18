#!/usr/bin/env bash
# The order a person actually uses, as a gate of its own.
#
# Fetch a subscription, then connect. That is the ordinary sequence - a link arrives, it is
# pasted, the tunnel goes up - and it is the order in which the store first holds nodes, so
# it is the order worth proving carries traffic.
#
# This gate runs it in order and requires a real HTTP round trip at the end. It is the last
# gate in the workflow so a failure here never hides the others.
#
# One correction, because it cost a night: this gate used to say it was expected to be red
# until "the core's default-interface problem" was fixed, on the strength of a core.log line.
# That line - "ERROR network: missing default interface" - is in the network gate's core.log
# on green runs too, including the 28-PASS run 0.1.3 was released on. It is a startup-order
# message the core writes before the platform's first interface report lands, not a verdict
# on the tunnel. The line is reported verbatim as a diagnostic when this gate fails, and it
# is never the reason by itself.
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
adb_run shell am start -S -n "$entry" > /dev/null
for _ in $(seq 1 30); do
  markers
  grep -Fq 'mobile UI ready' "$artifact/markers.txt" && break
  sleep 2
done
grep -Fq 'mobile UI ready' "$artifact/markers.txt" || { echo 'The UI never rendered.' >&2; exit 1; }
# Root after the app has run, not before it: pm clear takes the app's files directory with
# it, and net-ci99's first hook write died on "No such file or directory" while the gate
# reported that the subscription was never fetched. The directory is made first, a failed
# write is retried once after taking root again, and a write that still fails stops the run
# by name instead of being swallowed.
adb_run root > /dev/null 2>&1 || true
for _ in $(seq 1 20); do
  [[ $(adb_run shell id -u 2>/dev/null | tr -d '\r') == 0 ]] && break
  sleep 2
done
hook() {
  local rc=0
  adb_run shell "mkdir -p /data/data/$app/files && printf '%s\n' '$1' > /data/data/$app/files/v2rust-hook.tmp && mv /data/data/$app/files/v2rust-hook.tmp /data/data/$app/files/v2rust-hook" \
    >> "$artifact/hook-log.txt" 2>&1 || rc=$?
  if (( rc != 0 )); then
    adb_run root >> "$artifact/hook-log.txt" 2>&1 || true
    for _ in $(seq 1 15); do
      [[ $(adb_run shell id -u 2>/dev/null | tr -d '\r') == 0 ]] && break
      sleep 2
    done
    adb_run shell "mkdir -p /data/data/$app/files && printf '%s\n' '$1' > /data/data/$app/files/v2rust-hook.tmp && mv /data/data/$app/files/v2rust-hook.tmp /data/data/$app/files/v2rust-hook" \
      >> "$artifact/hook-log.txt" 2>&1 || rc=$?
  fi
  adb_run shell "chmod 644 /data/data/$app/files/v2rust-hook" >> "$artifact/hook-log.txt" 2>&1 || true
  echo "hook $1 rc=$rc" >> "$artifact/hook-log.txt"
  (( rc == 0 )) || { echo "The gate could not deliver its hook action: $1" >&2; exit 1; }
}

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
# An HTTP round trip, because that is what a tunnel carrying looks like: a bare connection
# sends no request line, the relay answers only after the client half-closes, and nc is gone
# by then. net-ci97 ran both through one tunnel - bare empty, HTTP whole - and the earlier
# reading of the bare one is what put this gate red against a tunnel that was working.
http=
for attempt in 1 2 3 4; do
  http=$(adb_run shell "(printf 'GET /sub HTTP/1.0\r\n\r\n'; sleep 6) | nc 1.2.3.4 80 2>&1" | tr -d '\r' || true)
  echo "http attempt $attempt after a subscription: $(printf '%s' "${http:-<empty>}" | head -c 160)" \
    | tee -a "$artifact/smoke.txt"
  [[ $http == *"200 OK"* && $http == *subscription-userinfo* ]] && break
  sleep 4
done
if [[ $http != *"200 OK"* || $http != *"subscription-userinfo"* ]]; then
  echo 'A tunnel started after a subscription carried no traffic.' >&2
  exit 1
fi
echo "PASS: a tunnel started after a subscription carried a real request" | tee -a "$artifact/smoke.txt"
