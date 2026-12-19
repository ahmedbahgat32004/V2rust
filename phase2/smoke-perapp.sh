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

adb_run root > /dev/null 2>&1 || true
for _ in $(seq 1 20); do
  [[ $(adb_run shell id -u 2>/dev/null | tr -d '\r') == 0 ]] && break
  sleep 2
done
# The hook is a file in the app's own files directory, made first because pm clear takes that
# directory with it; a write that fails stops the run by name instead of being swallowed.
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
# The screen is a picture, not a number: keep one so the icons and the Arabic rows can be
# looked at instead of inferred from a count.
adb_run exec-out screencap -p > "$artifact/apps-screen.png" 2>/dev/null || true
if [[ -s $artifact/apps-screen.png ]]; then
  echo "screenshot: $artifact/apps-screen.png ($(stat -c%s "$artifact/apps-screen.png") bytes)" \
    | tee -a "$artifact/smoke.txt"
fi
echo "PASS: the per-app screen opens and reads the apps this phone can open ($count of $installed packages)" \
  | tee -a "$artifact/smoke.txt"

# One request from the device, through whatever the tunnel currently carries.
#
# It has to leave as an app the allow list can name. `adb root` leaves adbd running as uid 0,
# and root's traffic is not com.android.shell's traffic: with only com.android.shell allowed,
# a root probe sits outside the tunnel and reads as a routing failure that is not one
# (net-ci106, where case 3 blocked while case 2 blocked for the same reason). So the probe
# drops to the shell's own uid 2000 first, and the gate records which way it managed that
# instead of assuming it. Absolute paths because su hands the child a fresh environment.
PROBE_CMD="(printf 'GET /sub HTTP/1.0\r\n\r\n'; /system/bin/sleep 6) | /system/bin/nc 1.2.3.4 80 2>&1"
probe_as=
if [[ $(adb_run shell /system/bin/id -u 2>/dev/null | tr -d '\r') == 2000 ]]; then
  probe_as=direct
elif [[ $(adb_run shell "su 2000 -c '/system/bin/id -u'" 2>/dev/null | tr -d '\r') == 2000 ]]; then
  probe_as=su
elif [[ $(adb_run shell "setpriv --reuid 2000 --regid 2000 --clear-groups /system/bin/id -u" 2>/dev/null | tr -d '\r') == 2000 ]]; then
  probe_as=setpriv
fi
if [[ -z $probe_as ]]; then
  echo "The gate cannot run its probe as com.android.shell (uid 2000): adbd is uid $(adb_run shell /system/bin/id -u 2>/dev/null | tr -d '\r'), and neither su nor setpriv would drop it. Root traffic is not the shell's, so every allowed-side case would read as a false block." >&2
  exit 1
fi
echo "the probe runs as uid 2000 (com.android.shell) via $probe_as" | tee -a "$artifact/smoke.txt"
probe() {
  case $probe_as in
    direct) adb_run shell "$PROBE_CMD" | tr -d '\r' || true;;
    su) adb_run shell "su 2000 -c \"$PROBE_CMD\"" | tr -d '\r' || true;;
    setpriv) adb_run shell "setpriv --reuid 2000 --regid 2000 --clear-groups sh -c \"$PROBE_CMD\"" | tr -d '\r' || true;;
  esac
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

# The app's own package is what fetches subscriptions and checks for updates, so the service
# adds it to an "only" list. This is the service's own line from that code path, not a probe.
markers
grep -Fq 'per-app only: 2 package(s), the app included' "$artifact/markers.txt" \
  || { echo "The service did not add the app's own package to the only list: $(grep -E 'per-app only:' "$artifact/markers.txt" | tail -1)" >&2; exit 1; }
echo "PASS: in only mode the service adds the app's own package, so subscription and update traffic stays inside its own tunnel" \
  | tee -a "$artifact/smoke.txt"
