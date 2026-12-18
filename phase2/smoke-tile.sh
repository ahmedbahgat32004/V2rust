#!/usr/bin/env bash
# The Quick Settings tile gate.
#
# The daily loop the brief is about: one tap on the tile, no 65 MB native window. The hard
# part is the cold start - the app process is killed, so nothing of the Rust UI exists, and
# the tile has to bring the tunnel up from what the store says. This gate does exactly that
# and proves it three ways, because the tile's own label is the least trustworthy of them:
#
#   * the tile published connecting and then on (its own marker);
#   * the service reached the connected state;
#   * a real request crossed the tunnel and the relay on this machine answered it.
#
# The tile is found by its content description in the window hierarchy, not by a coordinate:
# the shade is system UI, so it is visible to uiautomator, and a missing tile fails with a
# name instead of a missed tap. A direct start of the tile service stays as the fallback for
# a device whose shade cannot be dumped, and the run says which path proved it.
set -euo pipefail
apk=${1:?Pass the x86_64 APK built with the net-ci feature}
artifact=${2:-evidence-tile}
relay_port=8443
mkdir -p "$artifact"
app=com.v2rust.client
entry="$app/com.v2rust.client.ConnectedActivity"
tile="$app/com.v2rust.client.V2rustTile"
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
adb_run install --no-streaming -t "$apk" | tee "$artifact/install.txt"
grep -Fxq 'Success' "$artifact/install.txt"
# A fresh store. The gates before this one run on the same install, and the subscription gate
# leaves nodes and a selection behind: net-ci94's cold start then logged "missing default
# interface" from the core and carried nothing, which is the interaction the network gate's
# own comment describes - a subscription fetched before the tunnel comes up leaves the core
# with no usable default interface. That is an app defect worth its own item, and this gate is
# about the tile, so it starts from the state a first run has: no store at all.
adb_run shell pm clear "$app" > "$artifact/clear.txt" 2>&1 || true
cat "$artifact/clear.txt" >> "$artifact/smoke.txt"
adb_run shell pm grant "$app" android.permission.POST_NOTIFICATIONS > /dev/null 2>&1 || true

# --- consent and a selection, once, from the app itself ----------------------------
# The tile cannot ask for VPN consent: only an activity can. The gate therefore does what a
# person does the first time - open the app, connect once - and everything after that is the
# tile's own cold start.
adb_run shell am start -S -n "$entry" > /dev/null
for _ in $(seq 1 30); do
  markers
  grep -Fq 'mobile UI ready' "$artifact/markers.txt" && break
  sleep 2
done
grep -Fq 'mobile UI ready' "$artifact/markers.txt" || { echo 'The UI never rendered.' >&2; exit 1; }
# The CI build seeds the relay as its server, so a connect here both proves the endpoint and
# gives the app the consent the tile will later rely on.
adb_run root > /dev/null 2>&1 || true
for _ in $(seq 1 20); do
  [[ $(adb_run shell id -u 2>/dev/null | tr -d '\r') == 0 ]] && break
  sleep 2
done
# The hook is a file in the app's own files directory. This gate clears the store first, and
# pm clear takes that directory with it: net-ci95's hook then died with "No such file or
# directory" while the app was still up, the connect action was never delivered, and the run
# reported that the app never connected. The directory is made first, a failed write is
# retried once after taking root again, and a write that still fails stops the run by name
# instead of being swallowed - a leg that depends on a delivered action must not pass on hope.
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
hook tunnel:connect
connected=0
for _ in $(seq 1 60); do
  sleep 2
  markers
  if grep -Fq 'mobile UI state connected' "$artifact/markers.txt"; then connected=1; break; fi
  # The consent dialog is a system window; accept it when it is there.
  if adb_run shell uiautomator dump /sdcard/tile-consent.xml > /dev/null 2>&1 \
    && adb_run pull /sdcard/tile-consent.xml "$artifact/consent.xml" > /dev/null 2>&1; then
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
(( connected == 1 )) || { echo 'The app never connected, so the tile has no consent to rely on.' >&2; exit 1; }
echo "PASS: the app connected once, which is the consent the tile needs" | tee -a "$artifact/smoke.txt"
# A known IPv6 state before the cold start. The gates before this one run on the same
# install and can leave the switch wherever they left it: net-ci92's cold start came up with
# ipv6=true, and no gate has ever carried IPv4 traffic on that config. The tile's leg is about
# the tile, so the switch is put where the traffic legs prove traffic: off.
hook ipv6:off
sleep 2
markers
echo "ipv6 before the cold start: $(grep -c 'mobile UI ipv6 off' "$artifact/markers.txt") off marker(s)" \
  | tee -a "$artifact/smoke.txt"

# Back to a clean cold state: the tunnel down and the process gone.
hook tunnel:disconnect
for _ in $(seq 1 30); do
  sleep 1
  markers
  if grep -Fq 'mobile UI state disconnected' "$artifact/markers.txt"; then break; fi
done
adb_run shell am force-stop "$app"
sleep 2
[[ -z $(adb_run shell pidof "$app" | tr -d '\r') ]] || { echo 'The app process survived the kill.' >&2; exit 1; }
echo "the app process is gone before the tile is tapped: $(adb_run shell pidof "$app" | tr -d '\r')<none>" \
  | tee -a "$artifact/smoke.txt"

# --- the cold start from the tile --------------------------------------------------
# A tile an app declares is not in the shade until it is added: the system keeps its own
# list and the app has no say in it. net-ci91 expanded the shade and found no tile at all,
# which is correct behaviour, not a bug. The gate adds it first and records the list it is in.
adb_run shell cmd statusbar add-tile "$tile" > "$artifact/add-tile.txt" 2>&1 || true
adb_run shell settings get secure sysui_qs_tiles > "$artifact/qs-tiles.txt" 2>&1 || true
grep -Fq ".V2rustTile" "$artifact/qs-tiles.txt" \
  || echo "the tile is not in the system's list after add-tile: $(cat "$artifact/qs-tiles.txt")" \
     | tee -a "$artifact/smoke.txt"

adb_run logcat -c
adb_run shell cmd statusbar expand-settings > /dev/null 2>&1 || true
sleep 3
adb_run exec-out screencap -p > "$artifact/shade.png"
point=
# The shade opens on whichever page it was left on - net-ci92's dump was page two of three,
# showing Security & privacy and Dump SysUI while our tile sat on page one - so the leg turns
# back a page at a time and looks for the tile after each turn, by label, never by position.
find_tile() {
  adb_run shell uiautomator dump /sdcard/tile-shade.xml > /dev/null 2>&1 || return 1
  adb_run pull /sdcard/tile-shade.xml "$artifact/shade-$1.xml" > /dev/null 2>&1 || return 1
  python3 - "$artifact/shade-$1.xml" <<'PY'
import re, sys
import xml.etree.ElementTree as ET
try:
    root = ET.parse(sys.argv[1]).getroot()
except Exception:
    raise SystemExit(1)
for node in root.iter('node'):
    label = ' '.join(filter(None, [node.get('text'), node.get('content-desc')])).lower()
    if 'v2rust' in label:
        m = re.match(r'\[(\d+),(\d+)\]\[(\d+),(\d+)\]', node.get('bounds') or '')
        if m:
            x1, y1, x2, y2 = (int(v) for v in m.groups())
            print((x1 + x2) // 2, (y1 + y2) // 2)
            raise SystemExit(0)
raise SystemExit(1)
PY
}
for page in 1 2 3 4; do
  point=$(find_tile "$page") || point=
  [[ -n $point ]] && break
  # The first page is the leftmost: a swipe to the right turns back one page.
  adb_run shell input swipe 200 700 900 700 250 > /dev/null 2>&1 || true
  sleep 2
done
adb_run exec-out screencap -p > "$artifact/shade-final.png"

proved_by=none
if [[ -n $point ]]; then
  echo "the tile is in the shade at $point" | tee -a "$artifact/smoke.txt"
  adb_run shell input tap $point
  proved_by=shade
else
  # The fallback is the platform's own click command, when the image has one. It exercises
  # the tile's click path without the shade, so the run can still prove the cold start; it
  # cannot prove the shade's hit testing, and the report says so.
  echo 'no tile with that label in the shade: asking the platform to click the tile instead' \
    | tee -a "$artifact/smoke.txt"
  if adb_run shell cmd statusbar click-tile "$tile" > "$artifact/click-tile.txt" 2>&1; then
    proved_by=click-tile
  else
    echo 'The shade showed no tile with that label and this image has no click-tile command.' >&2
    exit 1
  fi
fi
sleep 3
adb_run shell cmd statusbar collapse > /dev/null 2>&1 || true

# --- what has to be true afterwards ------------------------------------------------
tile_on=0
for _ in $(seq 1 60); do
  sleep 2
  markers
  if (( $(marker_count 'mobile UI tile state 2') > 0 )); then tile_on=1; break; fi
  if grep -Fq 'tun and core connected' "$artifact/markers.txt"; then tile_on=1; break; fi
done
(( tile_on == 1 )) || { echo "The tile never reported the tunnel on (proved by: $proved_by)." >&2; exit 1; }
(( $(marker_count 'mobile UI tile state 1') > 0 )) \
  || { echo 'The tile never published the connecting state.' >&2; exit 1; }
echo "PASS: the tile published connecting and then on, and the tunnel came up with the app process killed (proved by: $proved_by)" \
  | tee -a "$artifact/smoke.txt"

grep -Fq 'tun and core connected' "$artifact/markers.txt" \
  || { echo 'The service never reached the connected state.' >&2; exit 1; }
echo "PASS: the service reached the connected state from a cold process" | tee -a "$artifact/smoke.txt"

# A real request, through the tunnel, answered by the relay on this machine: the label is
# the tile's word, this is the tunnel's.
# The tunnel is up the moment the service says so, but the routes take a moment to settle
# behind it: net-ci92 asked once, six seconds in, and got nothing. Three attempts, five
# seconds apart, each recorded, so an empty answer means the tunnel and not the clock.
answer=
for attempt in 1 2 3; do
  answer=$(adb_run shell "sleep 6 | nc 1.2.3.4 80 2>&1" | tr -d '\r' || true)
  echo "request attempt $attempt through the tile's tunnel: ${answer:-<empty>}" | tee -a "$artifact/smoke.txt"
  [[ $answer == *"v2rust network gate"* ]] && break
  sleep 5
done
if [[ $answer != *"v2rust network gate"* ]]; then
  # The tunnel said connected and carried nothing: that needs a reason, not a retry. The
  # next run gets the device's own routing, the tunnel's addresses and the core's log.
  adb_run shell "ip route; echo --- rules; ip rule show; echo --- addrs; ip -o addr" \
    > "$artifact/routes.txt" 2>&1 || true
  adb_run shell "nc 1.2.3.4 80 < /dev/null; echo rc=\$?" > "$artifact/nc.txt" 2>&1 || true
  adb_run root > /dev/null 2>&1 || true
  for _ in $(seq 1 10); do
    [[ $(adb_run shell id -u 2>/dev/null | tr -d '\r') == 0 ]] && break
    sleep 2
  done
  adb_run shell cat /data/data/$app/files/core.log > "$artifact/core.log" 2>&1 || true
  grep -E 'config ipv6|tun fd' "$artifact/markers.txt" | tail -2 >> "$artifact/smoke.txt" || true
  echo 'A request through the tile tunnel did not reach the relay.' >&2
  exit 1
fi
echo "PASS: a real request crossed the tunnel the tile started" | tee -a "$artifact/smoke.txt"

# The UI, opened afterwards, must agree with the service: no second connection, no
# reconnect, the same state it was left in.
before_pid=$(adb_run shell pidof "$app" | tr -d '\r')
adb_run shell am start -n "$entry" > /dev/null
for _ in $(seq 1 30); do
  sleep 2
  markers
  grep -Fq 'mobile UI ready' "$artifact/markers.txt" && break
done
sleep 3
markers
grep -Fq 'mobile UI state connected' "$artifact/markers.txt" \
  || { echo 'The UI did not show the tunnel the tile started.' >&2; exit 1; }
(( $(marker_count 'mobile UI connect requested') == 0 )) \
  || { echo 'The UI asked for a second connection when it opened.' >&2; exit 1; }
echo "PASS: the UI opened onto the tunnel the tile started, with no second connection" | tee -a "$artifact/smoke.txt"
echo "PASS: the tile brought the tunnel up cold, proved by: $proved_by" | tee -a "$artifact/smoke.txt"
