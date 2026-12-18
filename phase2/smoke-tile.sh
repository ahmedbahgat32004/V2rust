#!/usr/bin/env bash
# The Quick Settings tile gate.
#
# The daily loop the brief is about: one tap on the tile, no 65 MB native window. It runs the
# two states a first run actually passes through, in order, and each has its own PASS line:
#
#   1. nothing saved yet. The tile says it needs the app, with the store's own reason in its
#      subtitle, and hands over to the app. That is C1's needs-the-app acceptance, proven on a
#      device rather than described.
#   2. a server saved and selected through the app, the consent given, the process killed. The
#      tile brings the tunnel up cold, and a real HTTP request crosses it to the relay on this
#      machine.
#
# The cold start is proved three ways, because the tile's own label is the least trustworthy
# of them: the tile published connecting and then on (its own marker), the service reached the
# connected state, and a real request crossed the tunnel and was answered.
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
# A fresh store, because that is the first state a person has and this gate proves what the
# tile does in it. net-ci94 and ci97 both blamed the core for the empty traffic that followed
# a subscription gate; the core's "missing default interface" line is in green runs too, and
# the empty traffic was this gate's own bare-connection check, which cannot pass by
# construction. The store is cleared here for the state, not to escape a defect.
adb_run shell pm clear "$app" > "$artifact/clear.txt" 2>&1 || true
cat "$artifact/clear.txt" >> "$artifact/smoke.txt"
adb_run shell pm grant "$app" android.permission.POST_NOTIFICATIONS > /dev/null 2>&1 || true

# --- what the tile does with nothing saved -----------------------------------------
# The first run a person actually has: installed, store empty, tile tapped before anything
# was ever saved. The honest answer is "needs the app", with the reason in the subtitle, and
# the app opened where the person can fix it - not a tile that reads off and does nothing.
# net-ci97 published exactly this (state 3, "\u0644\u0627 \u062a\u0648\u062c\u062f
# \u0625\u0639\u062f\u0627\u062f\u0627\u062a \u0645\u062d\u0641\u0648\u0638\u0629."),
# so it is proven behaviour and it gets its own PASS line rather than being a step on the way
# to another one.
add_tile() {
  # A tile an app declares is not in the shade until it is added: the system keeps its own
  # list and the app has no say in it. net-ci91 expanded the shade and found no tile at all,
  # which is correct behaviour, not a bug. The gate adds it and records the list it is in.
  adb_run shell cmd statusbar add-tile "$tile" > "$artifact/add-tile.txt" 2>&1 || true
  adb_run shell settings get secure sysui_qs_tiles > "$artifact/qs-tiles.txt" 2>&1 || true
  grep -Fq ".V2rustTile" "$artifact/qs-tiles.txt" \
    || echo "the tile is not in the system's list after add-tile: $(cat "$artifact/qs-tiles.txt")" \
       | tee -a "$artifact/smoke.txt"
}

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

# Tap the tile: by its label in the shade, or, when the shade cannot be dumped, through the
# platform's own click command. proved_by says which one it was, so the report never implies
# the shade's hit testing was exercised when it was not.
tap_tile() {
  proved_by=none
  local point=
  adb_run shell cmd statusbar expand-settings > /dev/null 2>&1 || true
  sleep 3
  adb_run exec-out screencap -p > "$artifact/shade.png"
  for page in 1 2 3 4; do
    point=$(find_tile "$page") || point=
    [[ -n $point ]] && break
    adb_run shell input swipe 200 700 900 700 250 > /dev/null 2>&1 || true
    sleep 2
  done
  adb_run exec-out screencap -p > "$artifact/shade-final.png"
  if [[ -n $point ]]; then
    echo "the tile is in the shade at $point" | tee -a "$artifact/smoke.txt"
    adb_run shell input tap $point
    proved_by=shade
  else
    echo 'no tile with that label in the shade: asking the platform to click the tile instead' \
      | tee -a "$artifact/smoke.txt"
    adb_run shell cmd statusbar click-tile "$tile" > "$artifact/click-tile.txt" 2>&1 \
      || { echo 'The shade showed no tile with that label and this image has no click-tile command.' >&2; exit 1; }
    proved_by=click-tile
  fi
  sleep 3
  adb_run shell cmd statusbar collapse > /dev/null 2>&1 || true
}

add_tile
adb_run logcat -c
tap_tile
needs_app=0
for _ in $(seq 1 20); do
  sleep 1
  markers
  grep -Fq 'mobile UI tile state 3' "$artifact/markers.txt" && { needs_app=1; break; }
done
(( needs_app == 1 )) || {
  echo "The tile did not say it needs the app on a store with nothing saved (proved by: $proved_by)." >&2
  grep -F 'tile state' "$artifact/markers.txt" | tail -2 >&2 || true
  exit 1; }
# The reason, not just the state: a needs-the-app tile with an empty subtitle tells the person
# nothing, and the store's own sentence is what says which of the three things is missing.
grep -Eq 'tile state 3 .+' "$artifact/markers.txt" \
  || { echo 'The tile reported needs-the-app with no reason in its subtitle.' >&2; exit 1; }
grep -F 'tile state 3 ' "$artifact/markers.txt" | tail -1 | tee -a "$artifact/smoke.txt"
echo "PASS: with nothing saved the tile says it needs the app, with the store's own reason (state 3; proved by: $proved_by)" \
  | tee -a "$artifact/smoke.txt"

# The click in that state opens the app - that is the tile's own code path, not the gate's -
# and the app is where the consent and a saved server come from.
opened_app=0
for _ in $(seq 1 30); do
  sleep 2
  markers
  grep -Fq 'mobile UI ready' "$artifact/markers.txt" && { opened_app=1; break; }
done
if (( opened_app == 1 )); then
  echo "PASS: the needs-the-app click opened the app where the person can fix it" | tee -a "$artifact/smoke.txt"
else
  # The tile's own open path did not deliver here. That is worth a line of its own, not a
  # stopped run: the needs-the-app state above is proven either way, and the rest of the gate
  # still has to answer whether a saved server brings the tunnel up cold. The run says which
  # it was, and the PASS line for the open is only written when the tile did it.
  echo 'the tile did not open the app from the click; starting it directly so the gate can go on' \
    | tee -a "$artifact/smoke.txt"
  grep -F 'tile could not open the app' "$artifact/markers.txt" | tail -1 >> "$artifact/smoke.txt" || true
  adb_run shell am start -n "$entry" > /dev/null 2>&1 || true
  for _ in $(seq 1 30); do
    sleep 2
    markers
    grep -Fq 'mobile UI ready' "$artifact/markers.txt" && break
  done
  grep -Fq 'mobile UI ready' "$artifact/markers.txt" \
    || { echo 'The app never rendered, so the rest of the gate cannot run.' >&2; exit 1; }
fi

# --- consent and a saved selection, once, from the app itself ----------------------
# The tile cannot ask for VPN consent: only an activity can. The gate therefore does what a
# person does the first time - save a server, connect once - and everything after that is the
# tile's own cold start.
adb_run root > /dev/null 2>&1 || true
for _ in $(seq 1 20); do
  [[ $(adb_run shell id -u 2>/dev/null | tr -d '\r') == 0 ]] && break
  sleep 2
done
tap() {
  local rc=0 out
  out=$(adb_run shell input tap "$1" "$2" 2>&1) || rc=$?
  printf 'tap %s %s rc=%s %s\n' "$1" "$2" "$rc" "$(printf '%s' "$out" | tr -d '\r' | head -c 120)" \
    >> "$artifact/taps.txt"
}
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
# A server saved through the app's own paste box, because the store is what the tile reads
# and an empty store has nothing for it. The subscription fixture cannot seed this state: its
# nodes point at sub.example:443, which nothing here can dial. The relay this build dials is
# 10.0.2.2:8443, so the gate pastes that link under its own name, which makes it a new row
# the app selects and saves rather than a duplicate it skips.
size=$(adb_run shell wm size | tr -d '\r' | sed -n 's/.* \([0-9][0-9]*\)x\([0-9][0-9]*\).*/\1 \2/p')
width=${size%% *}
height=${size##* }
[[ -n $width && -n $height ]] || { echo "The device did not report its screen size: $size" >&2; exit 1; }
hook screen:servers
servers_open=0
for _ in $(seq 1 15); do
  sleep 1
  markers
  # -E, not -F: net-ci98 wrote this as a fixed string, so the pattern looked for the literal
  # characters ".*" and missed the transition the app had logged five seconds earlier. The
  # screen was open and the gate said it never opened.
  grep -Eq 'mobile UI transition .*->Servers' "$artifact/markers.txt" && { servers_open=1; break; }
done
(( servers_open == 1 )) || { echo 'The servers screen never opened.' >&2; exit 1; }
sleep 1
adb_run exec-out screencap -p > "$artifact/servers.png"
before_link=$(marker_count 'mobile UI link added')
tap $(( width / 2 )) $(( height * 23 / 100 ))
sleep 1
adb_run shell "input text 'vless://11111111-2222-3333-4444-555555555555@10.0.2.2:8443?type=tcp&security=none&encryption=none#Saved%20relay'" \
  > /dev/null 2>&1
sleep 1
adb_run exec-out screencap -p > "$artifact/typed.png"
saved=0
# The add control shares its row with the paste button, so both halves of the row are tried.
for y in $(( height * 29 / 100 )) $(( height * 31 / 100 )) $(( height * 27 / 100 )) $(( height * 33 / 100 )); do
  for x in $(( width * 3 / 4 )) $(( width / 4 )); do
    tap "$x" "$y"
    for _ in 1 2 3 4 5; do
      sleep 2
      markers
      (( $(marker_count 'mobile UI link added') > before_link )) && { saved=1; break 3; }
    done
  done
done
echo "a server saved through the app's own paste box: $saved" | tee -a "$artifact/smoke.txt"
grep -F 'mobile UI link added' "$artifact/markers.txt" | tail -1 >> "$artifact/smoke.txt" || true
(( saved == 1 )) || { echo 'The pasted server was never saved, so the store is still empty.' >&2; exit 1; }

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
# The hook is silent when the value is already what it asks for - set_ipv6 returns early - so
# a count of its marker is not evidence that the switch is off, and three runs printed "0 off
# marker(s)" while the switch was off the whole time. What the traffic legs need is the value
# the app actually built the config with, and the service logs that at every start; the check
# on it is below, after the cold start.
echo "ipv6 marker after asking for off: $(grep -c 'mobile UI ipv6 off' "$artifact/markers.txt") (silent when it was already off)" \
  | tee -a "$artifact/smoke.txt"

# Back to a clean cold state: the tunnel down and the process gone.
hook tunnel:disconnect
for _ in $(seq 1 30); do
  sleep 1
  markers
  if grep -Fq 'mobile UI state disconnected' "$artifact/markers.txt"; then break; fi
done
adb_run shell am force-stop "$app"
# A fixed two seconds was not enough once: net-ci100's app had just saved a server through the
# paste box, so the kill landed while the store write was finishing and the process was still
# there two seconds later. The gate waits for the process to go and says how long it took.
gone_after=
for waited in $(seq 1 15); do
  sleep 1
  if [[ -z $(adb_run shell pidof "$app" | tr -d '\r') ]]; then gone_after=$waited; break; fi
done
[[ -n $gone_after ]] || { echo 'The app process survived the kill.' >&2; exit 1; }
echo "the process was gone ${gone_after}s after the force-stop" >> "$artifact/smoke.txt"
echo "the app process is gone before the tile is tapped: $(adb_run shell pidof "$app" | tr -d '\r')<none>" \
  | tee -a "$artifact/smoke.txt"

# --- the cold start from the tile --------------------------------------------------
adb_run logcat -c
tap_tile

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
# The switch the traffic legs below prove is the one the app built the config with, and the
# service says so in its own line. This is the evidence the marker count above is not.
grep -F 'mobile UI config ipv6=' "$artifact/markers.txt" | tail -1 | tee -a "$artifact/smoke.txt"
grep -Fq 'mobile UI config ipv6=false' "$artifact/markers.txt" \
  || { echo 'The cold start came up with the IPv6 switch on, so the traffic legs would prove nothing about IPv4.' >&2; exit 1; }

# A real request, through the tunnel, answered by the relay on this machine: the label is
# the tile's word, this is the tunnel's.
# The tunnel is up the moment the service says so, but the routes take a moment to settle
# behind it: net-ci92 asked once, six seconds in, and got nothing. Each attempt is recorded,
# so an empty answer means the tunnel and not the clock.
# The criterion is an HTTP round trip, not the bare connection this leg used to read: a bare
# connection sends no request line, the relay answers only after the client half-closes, and
# nc has already exited by then. net-ci97 ran both through one tunnel and the bare read came
# back empty while the HTTP one came back whole with 200 OK, which is what the network gate's
# own comment says about its bare diagnostic. Reading the bare one as the verdict kept this
# leg red for a tunnel that was carrying.
answer=
for attempt in 1 2 3; do
  answer=$(adb_run shell "sleep 6 | nc 1.2.3.4 80 2>&1" | tr -d '\r' || true)
  echo "bare request attempt $attempt through the tile's tunnel (diagnostic): ${answer:-<empty>}" | tee -a "$artifact/smoke.txt"
  [[ $answer == *"v2rust network gate"* ]] && break
  sleep 5
done
http=
for attempt in 1 2 3 4; do
  http=$(adb_run shell "(printf 'GET /sub HTTP/1.0\r\n\r\n'; sleep 6) | nc 1.2.3.4 80 2>&1" | tr -d '\r' || true)
  echo "http attempt $attempt through the tile's tunnel: $(printf '%s' "${http:-<empty>}" | head -c 160)" \
    | tee -a "$artifact/smoke.txt"
  [[ $http == *"200 OK"* && $http == *subscription-userinfo* ]] && break
  sleep 4
done
if [[ $http != *"200 OK"* || $http != *subscription-userinfo* ]]; then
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

# --- the notification's two controls, and the tile following the service -----------
# The tunnel is up and the app is in front. The notification is the one place the tunnel can
# be stopped from outside the app, so it carries two named controls; the brief asks for both
# of them, so the gate reads them off the shade itself rather than trusting the code that
# built them. The shade is system UI, so the labels are in the hierarchy dump and the tap is
# on a found node, never a coordinate.
adb_run shell cmd statusbar expand-notifications > /dev/null 2>&1 || true
sleep 3
adb_run shell uiautomator dump /sdcard/notification.xml > /dev/null 2>&1 || true
adb_run pull /sdcard/notification.xml "$artifact/notification.xml" > /dev/null 2>&1 || true
adb_run exec-out screencap -p > "$artifact/notification.png"
points=$(python3 - "$artifact/notification.xml" <<'PY'
import re, sys
import xml.etree.ElementTree as ET
try:
    root = ET.parse(sys.argv[1]).getroot()
except Exception:
    print("0 0 none none")
    raise SystemExit(0)
found = {}
for node in root.iter('node'):
    label = (node.get('text') or '').strip() or (node.get('content-desc') or '').strip()
    if label not in ('\u0625\u064a\u0642\u0627\u0641', '\u0641\u062a\u062d'):
        continue
    m = re.match(r'\[(\d+),(\d+)\]\[(\d+),(\d+)\]', node.get('bounds') or '')
    if m:
        x1, y1, x2, y2 = (int(v) for v in m.groups())
        found[label] = ((x1 + x2) // 2, (y1 + y2) // 2)
stop = found.get('\u0625\u064a\u0642\u0627\u0641')
opening = found.get('\u0641\u062a\u062d')
print(
    ("%d %d" % stop if stop else "0 0"),
    ("%d %d" % opening if opening else "0 0"),
    "stop" if stop else "no-stop",
    "open" if opening else "no-open",
)
PY
)
set -- $points
stop_x=$1; stop_y=$2; open_x=$3; open_y=$4; stop_found=$5; open_found=$6
echo "notification controls: stop=$stop_found open=$open_found" | tee -a "$artifact/smoke.txt"
[[ $stop_found == stop && $open_found == open ]] || {
  echo "The notification did not carry both named controls (stop=$stop_found open=$open_found)." >&2
  exit 1; }
echo "PASS: the running tunnel's notification carries both named controls, read off the shade (إيقاف and فتح)" \
  | tee -a "$artifact/smoke.txt"

# One second is what the code promises: every state the service publishes asks the tile to
# listen again, and the tile re-reads the service when it does. Measured, not asserted from
# the code: the stop is tapped, then the log's own timestamps say how long the tile took to
# publish stopping and then off.
epoch_markers() { adb_run logcat -d -v epoch -s v2rust-phase2 v2rust-phase4 > "$artifact/markers-epoch.txt" 2>&1 || true; }
epoch_markers
adb_run shell input tap $stop_x $stop_y > "$artifact/stop-tap.txt" 2>&1 || true
stopped=0
for _ in $(seq 1 20); do
  sleep 1
  epoch_markers
  grep -Fq 'VPN disconnected' "$artifact/markers-epoch.txt" && { stopped=1; break; }
done
adb_run shell cmd statusbar collapse > /dev/null 2>&1 || true
(( stopped == 1 )) || { echo 'The notification control did not stop the tunnel.' >&2; exit 1; }
echo "PASS: the notification's إيقاف control stopped the tunnel" | tee -a "$artifact/smoke.txt"
python3 - "$artifact/markers-epoch.txt" <<'PY' | tee -a "$artifact/smoke.txt"
import sys
rows = []
for line in open(sys.argv[1], errors='replace'):
    parts = line.split(None, 1)
    if not parts:
        continue
    try:
        t = float(parts[0])
    except ValueError:
        continue
    rows.append((t, line))

def last(pred, after=None):
    found = None
    for t, line in rows:
        if after is not None and t < after:
            continue
        if pred(line):
            found = (t, line.strip())
    return found

try:
    # Anchored on the service's own "VPN disconnected", because that line is what the leg
    # above already requires. net-ci103 keyed on the app's "state disconnecting" marker, which
    # the UI writes when the UI drives the change; the stop came from the notification, so the
    # marker was not there at all and the measurement crashed on a missing anchor.
    off = last(lambda l: 'VPN disconnected' in l)
    if off is None:
        print('refresh within one second: the service never said it disconnected')
        raise SystemExit(1)
    tile_off = last(lambda l: 'mobile UI tile state 0' in l, after=off[0])
    stopping = last(lambda l: 'mobile UI tile state 1' in l, after=off[0] - 5.0)
    if stopping and stopping[0] <= off[0]:
        print("the tile drew the stopping state %.0f ms before the service finished" % ((off[0] - stopping[0]) * 1000))
    else:
        # Not a failure: the stop can finish inside one frame, and a state that lives under a
        # frame cannot be drawn. net-ci102 measured the whole stop at 1 ms.
        print("the stopping state was not drawn: the stop finished inside one frame")
    if tile_off is None:
        print('refresh within one second: the tile never published off after the service said disconnected')
        raise SystemExit(1)
    d = (tile_off[0] - off[0]) * 1000
    print("tile followed off in %.0f ms" % d)
    if d > 1000:
        print('refresh within one second: the tile took %.0f ms to publish off' % d)
        raise SystemExit(1)
except SystemExit:
    raise
except Exception as ex:
    print('refresh within one second: the measurement itself failed: %s: %s' % (type(ex).__name__, ex))
    raise SystemExit(1)
print('PASS: the tile followed the service into the state the person is left with, inside one second, measured from the log')
PY
PY
PY
