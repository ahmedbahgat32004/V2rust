#!/usr/bin/env bash
# The per-app gate: which apps the tunnel carries, proven by traffic rather than by reading a
# list back.
#
# The probe is the shell's own uid. A request to 1.2.3.4:80 is answered only by the relay on
# this machine through the tunnel, so "the answer came back" means "this uid's traffic was in
# the tunnel" and "nothing came back" means it was not. Five cases cover the three modes and
# both sides of each filter:
#
#   all                  the shell's request must cross
#   only <other app>     the shell is outside, so it must not
#   only com.android.shell   it must cross
#   exclude com.android.shell  it must not
#   exclude <other app>  it must cross
#
# The app's own package is added to the "only" list by the service, because the app is what
# fetches subscriptions and checks for updates; that is asserted from the service's own line
# and stated in the report as what it is - a line from the code path, not a traffic probe.
set -euo pipefail
apk=${1:?Pass the x86_64 APK built with the net-ci feature}
artifact=${2:-evidence-perapp}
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
  adb_run logcat -d -v threadtime -s v2rust-phase2 v2rust-phase4 ActivityTaskManager AndroidRuntime > "$artifact/android-log.txt" 2>&1 || true
  adb_run logcat -d -v threadtime > "$artifact/full-logcat.txt" 2>&1 || true
  adb_run shell dumpsys connectivity > "$artifact/connectivity.txt" 2>&1 || true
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
adb_run shell pm clear "$app" > "$artifact/clear.txt" 2>&1 || true
adb_run shell pm grant "$app" android.permission.POST_NOTIFICATIONS > /dev/null 2>&1 || true

adb_run shell am start -S -n "$entry" > /dev/null
for _ in $(seq 1 30); do
  markers
  grep -Fq 'mobile UI ready' "$artifact/markers.txt" && break
  sleep 2
done
grep -Fq 'mobile UI ready' "$artifact/markers.txt" || { echo 'The UI never rendered.' >&2; exit 1; }

{
  echo "adbd uid at the start of the gate: $(adb_run shell /system/bin/id -u 2>/dev/null | tr -d '\r')"
  echo "su: $(adb_run shell ls /system/bin/su /system/xbin/su 2>&1 | tr -d '\r')"
} >> "$artifact/adbd.txt"
# The probe has to leave as com.android.shell's own uid: that is the identity the allow list
# can name. `adb root` leaves adbd at uid 0, and root's traffic is not the shell's, so with
# only com.android.shell allowed a root probe sits outside the tunnel and reads as a routing
# defect that is not one (net-ci106). su and setpriv are not on this image (net-ci110), so the
# gate switches adbd itself instead of hoping for a tool: root to deliver a hook into the
# app's private directory, the shell user to make the request. Every switch is verified by
# reading the uid back, and a switch that will not happen stops the run by name.
as_root() {
  adb_run root >> "$artifact/adbd.txt" 2>&1 || true
  for _ in $(seq 1 25); do
    [[ $(adb_run shell /system/bin/id -u 2>/dev/null | tr -d '\r') == 0 ]] && return 0
    sleep 1
  done
  return 1
}
as_shell() {
  adb_run unroot >> "$artifact/adbd.txt" 2>&1 || true
  for _ in $(seq 1 25); do
    [[ $(adb_run shell /system/bin/id -u 2>/dev/null | tr -d '\r') == 2000 ]] && return 0
    sleep 1
  done
  return 1
}
# The hook is a file in the app's own files directory, made first because pm clear takes that
# directory with it; a write that fails stops the run by name instead of being swallowed.
hook() {
  local rc=0
  as_root || { echo "The gate could not take adbd root to deliver its hook: $1" >&2; exit 1; }
  adb_run shell "mkdir -p /data/data/$app/files && printf '%s\n' '$1' > /data/data/$app/files/v2rust-hook.tmp && mv /data/data/$app/files/v2rust-hook.tmp /data/data/$app/files/v2rust-hook" \
    >> "$artifact/hook-log.txt" 2>&1 || rc=$?
  adb_run shell "chmod 644 /data/data/$app/files/v2rust-hook" >> "$artifact/hook-log.txt" 2>&1 || true
  echo "hook $1 rc=$rc" >> "$artifact/hook-log.txt"
  (( rc == 0 )) || { echo "The gate could not deliver its hook action: $1" >&2; exit 1; }
}

# --- the screen reads the apps the phone can open -----------------------------------
# Before any traffic case: the screen is opened through the hook, and it has to come up with
# a list read from the package manager. A screen that opens empty would still let every
# traffic case pass, because those set the mode through the hook, so this is its own check.
before_apps=$(marker_count 'mobile UI apps loaded')
hook screen:apps
opened=0
for _ in $(seq 1 15); do
  sleep 1
  markers
  grep -Eq 'mobile UI transition .*->Apps' "$artifact/markers.txt" && { opened=1; break; }
done
(( opened == 1 )) || { echo 'The per-app screen never opened.' >&2; exit 1; }
listed=0
for _ in $(seq 1 15); do
  sleep 1
  markers
  line=$(grep -E 'mobile UI apps loaded [0-9]+' "$artifact/markers.txt" | tail -1 || true)
  if [[ -n $line ]]; then
    count=$(printf '%s' "$line" | sed -n 's/.*apps loaded \([0-9][0-9]*\).*/\1/p')
    if [[ -n $count ]] && (( count > 0 )); then listed=1; break; fi
  fi
done
# The narrower query's own number, so the report can say what it sees rather than that it
# works: launchable apps against every installed package, both counted on this device.
installed=$(adb_run shell pm list packages 2>/dev/null | tr -d '\r' | grep -c '^package:' || true)
echo "the per-app screen listed $count app(s) it can open; the phone has $installed installed package(s)" \
  | tee -a "$artifact/smoke.txt"
(( listed == 1 )) || { echo 'The per-app screen opened without reading a single app.' >&2; exit 1; }
# The mode row's order is a picture-only property - the tests cannot see it and the first
# screenshot did not catch it - so the screen reports where it drew its first and last option
# and the gate asserts the first sits to the right of the last. In a right-to-left layout the
# first choice a person meets is the rightmost one; the reverse offers the narrowest mode
# first (net-ci110's picture read محددة, استثناء, كل التطبيقات from the right).
row=
for _ in $(seq 1 10); do
  markers
  row=$(grep -E 'mobile UI mode row first=-?[0-9]+ last=-?[0-9]+' "$artifact/markers.txt" | tail -1 || true)
  [[ -n $row ]] && break
  sleep 1
done
[[ -n $row ]] || { echo 'The per-app screen never reported where its mode row drew.' >&2; exit 1; }
first=$(printf '%s' "$row" | sed -n 's/.*first=\(-\{0,1\}[0-9][0-9]*\).*/\1/p')
last=$(printf '%s' "$row" | sed -n 's/.*last=\(-\{0,1\}[0-9][0-9]*\).*/\1/p')
echo "mode row: the first option drew at x=$first, the last at x=$last" | tee -a "$artifact/smoke.txt"
if [[ -z $first || -z $last ]] || (( first <= last )); then
  echo "The mode row is drawn left to right: the first option sits at x=$first and the last at x=$last, so a right-to-left reader meets the narrowest choice first." >&2
  exit 1
fi

# The screen is a picture, not a number: keep one so the icons and the Arabic rows can be
# looked at instead of inferred from a count. It is taken in "only" mode, because that is the
# mode that draws the list: the all-apps screen is a mode selector and an empty page, and a
# picture of that would prove nothing about the rows (net-ci110 kept exactly that picture).
before_mode=$(marker_count 'mobile UI per-app mode=2')
hook apps:only:com.android.shell
listed_mode=0
for _ in $(seq 1 15); do
  sleep 1
  markers
  (( $(marker_count 'mobile UI per-app mode=2') > before_mode )) && { listed_mode=1; break; }
done
(( listed_mode == 1 )) || { echo 'The per-app screen never switched into a mode that draws the list.' >&2; exit 1; }
# The clause under the list is a wrapped Arabic sentence. Drawn through one label it breaks
# inside the reversed text and its opening words land on the last line, which is what
# net-ci112's picture showed (it ended at "يبقى تطبيق"). The screen reports what it drew - the
# line count, the widest line against the width it had, and whether the first line carries the
# sentence's first word - and the gate requires all three.
clause=
for _ in $(seq 1 10); do
  markers
  clause=$(grep -E 'mobile UI clause lines=[0-9]+ widest=[0-9]+ width=[0-9]+ head_ok=[01]' "$artifact/markers.txt" | tail -1 || true)
  [[ -n $clause ]] && break
  sleep 1
done
[[ -n $clause ]] || { echo 'The per-app screen never reported the clause it drew under the list.' >&2; exit 1; }
cl_lines=$(printf '%s' "$clause" | sed -n 's/.*lines=\([0-9][0-9]*\).*/\1/p')
cl_widest=$(printf '%s' "$clause" | sed -n 's/.*widest=\([0-9][0-9]*\).*/\1/p')
cl_width=$(printf '%s' "$clause" | sed -n 's/.*width=\([0-9][0-9]*\).*/\1/p')
cl_head=$(printf '%s' "$clause" | sed -n 's/.*head_ok=\([01]\).*/\1/p')
echo "clause: $cl_lines line(s), widest $cl_widest of $cl_width, first line carries the sentence's first word: $cl_head" \
  | tee -a "$artifact/smoke.txt"
(( cl_lines >= 1 )) || { echo 'The clause under the list drew no line at all.' >&2; exit 1; }
(( cl_widest <= cl_width )) || { echo "The clause's widest line ($cl_widest) is wider than the space it had ($cl_width), so the line is clipped." >&2; exit 1; }
(( cl_head == 1 )) || { echo "The clause's first line does not carry the sentence's first word, so the paragraph wrapped inside the reversed text." >&2; exit 1; }
sleep 2
adb_run exec-out screencap -p > "$artifact/apps-screen.png" 2>/dev/null || true
[[ -s $artifact/apps-screen.png ]] || { echo 'The per-app screen could not be photographed.' >&2; exit 1; }
echo "screenshot: $artifact/apps-screen.png ($(stat -c%s "$artifact/apps-screen.png") bytes), taken in only mode with $count row(s) available" \
  | tee -a "$artifact/smoke.txt"
hook apps:all
sleep 1
echo "PASS: the per-app screen opens and reads the apps this phone can open ($count of $installed packages)" \
  | tee -a "$artifact/smoke.txt"

# One request through whatever the tunnel currently carries, as the shell user.
PROBE_CMD="(printf 'GET /sub HTTP/1.0\r\n\r\n'; /system/bin/sleep 6) | /system/bin/nc 1.2.3.4 80 2>&1"
probe() {
  if ! as_shell; then
    echo "The gate cannot make its probe as com.android.shell: adbd is uid $(adb_run shell /system/bin/id -u 2>/dev/null | tr -d '\r') after unroot. Root traffic is not the shell's, so an allowed-side case would read as a false block." >&2
    exit 1
  fi
  adb_run shell "$PROBE_CMD" | tr -d '\r' || true
}

connect_and_probe() {
  local spec=$1 label=$2 want=$3
  hook "apps:$spec"
  sleep 1
  markers
  grep -E 'mobile UI per-app mode=' "$artifact/markers.txt" | tail -1 | tee -a "$artifact/smoke.txt"
  local before_connected before_iface
  before_connected=$(marker_count 'mobile UI state connected')
  before_iface=$(marker_count 'default interface')
  hook tunnel:connect
  local up=0
  for _ in $(seq 1 45); do
    sleep 2
    markers
    if (( $(marker_count 'mobile UI state connected') > before_connected )); then up=1; break; fi
    if adb_run shell uiautomator dump /sdcard/perapp-consent.xml > /dev/null 2>&1 \
      && adb_run pull /sdcard/perapp-consent.xml "$artifact/consent.xml" > /dev/null 2>&1; then
      local point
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
  (( up == 1 )) || { echo "The tunnel never came up with per-app mode $spec." >&2; return 1; }
  for _ in $(seq 1 20); do
    markers
    (( $(marker_count 'default interface') > before_iface )) && break
    sleep 1
  done
  sleep 1
  local answer= crossed=0
  for _ in 1 2; do
    answer=$(probe)
    [[ $answer == *"200 OK"* ]] && { crossed=1; break; }
    sleep 3
  done
  echo "per-app $spec ($label): request $([[ $crossed == 1 ]] && echo crossed || echo blocked)" | tee -a "$artifact/smoke.txt"
  grep -E "per-app (only|exclude|all):" "$artifact/markers.txt" | tail -1 | tee -a "$artifact/smoke.txt" || true
  if [[ $want == cross && $crossed != 1 ]]; then
    echo "With per-app mode $spec the shell's request should have crossed the tunnel and did not." >&2
    return 1
  fi
  if [[ $want == block && $crossed == 1 ]]; then
    echo "With per-app mode $spec the shell's request crossed the tunnel and should not have." >&2
    return 1
  fi
  hook tunnel:disconnect
  for _ in $(seq 1 20); do
    sleep 1
    markers
    grep -Fq 'mobile UI state disconnected' "$artifact/markers.txt" && break
  done
  return 0
}

connect_and_probe all "every app" cross
echo "PASS: with every app routed, the shell's request crossed the tunnel" | tee -a "$artifact/smoke.txt"
connect_and_probe only:com.android.settings "the shell is outside the list" block
echo "PASS: with only another app routed, the shell's request did not cross the tunnel" | tee -a "$artifact/smoke.txt"
connect_and_probe only:com.android.shell "the shell is the list" cross
echo "PASS: with only the shell routed, its request crossed the tunnel" | tee -a "$artifact/smoke.txt"
connect_and_probe exclude:com.android.shell "the shell is excluded" block
echo "PASS: with the shell excluded, its request did not cross the tunnel" | tee -a "$artifact/smoke.txt"
connect_and_probe exclude:com.android.settings "another app is excluded" cross
echo "PASS: with another app excluded, the shell's request crossed the tunnel" | tee -a "$artifact/smoke.txt"

# "Only the chosen apps" with nothing chosen. 0.1.5 shipped with this state routing everything
# while the screen said the opposite, because the empty list fell through to the branch that
# routes every app. It has its own case now: the shell must not cross, and the service must say
# it allowed the app alone.
connect_and_probe only: "only mode with nothing chosen" block
echo "PASS: with only mode and nothing chosen, only the app itself is inside the tunnel" | tee -a "$artifact/smoke.txt"
grep -Fq 'per-app only: 1 package(s), the app included' "$artifact/markers.txt" \
  || { echo "The service did not reduce an empty only list to the app itself: $(grep -E 'per-app (only|all):' "$artifact/markers.txt" | tail -1)" >&2; exit 1; }
echo "PASS: the service says an empty only list is the app itself, one package" | tee -a "$artifact/smoke.txt"

# The app's own package is what fetches subscriptions and checks for updates, so the service
# adds it to an "only" list. This is the service's own line from that code path, not a probe.
markers
grep -Fq 'per-app only: 2 package(s), the app included' "$artifact/markers.txt" \
  || { echo "The service did not add the app's own package to the only list: $(grep -E 'per-app only:' "$artifact/markers.txt" | tail -1)" >&2; exit 1; }
echo "PASS: in only mode the service adds the app's own package, so subscription and update traffic stays inside its own tunnel" \
  | tee -a "$artifact/smoke.txt"
