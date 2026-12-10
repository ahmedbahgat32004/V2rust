#!/usr/bin/env bash
set -euo pipefail
apk=${1:?Pass x86_64 APK}
artifact=${2:-evidence-phase4}
mkdir -p "$artifact"
app=com.v2rust.client.phase4
entry="$app/com.v2rust.client.ConnectedActivity"
export ANDROID_SERIAL=${ANDROID_SERIAL:-emulator-5554}
adb_run() { timeout 45 adb "$@"; }
tap() { adb_run shell input tap "$1" "$2" > /dev/null; }
log_marker() { adb_run logcat -d -v brief -s v2rust-phase2 v2rust-phase4; }
finish() {
  local rc=$?
  adb_run logcat -d -v threadtime -s v2rust-phase2 v2rust-phase4 ActivityTaskManager AndroidRuntime libc DEBUG > "$artifact/android-log.txt" 2>&1 || true
  adb_run logcat -b crash -d -v threadtime > "$artifact/crash-log.txt" 2>&1 || true
  exit "$rc"
}
trap finish EXIT
{
  sha256sum "$apk"
  echo "API: $(adb_run shell getprop ro.build.version.sdk | tr -d '\r')"
  echo "ABI exercised: $(adb_run shell getprop ro.product.cpu.abi | tr -d '\r')"
  echo 'ARM64 build verified for packaging only, not executed.'
} | tee "$artifact/smoke.txt"
grep -Fxq 'ABI exercised: x86_64' "$artifact/smoke.txt"
adb_run logcat -c
adb_run shell input keyevent KEYCODE_WAKEUP
adb_run shell wm dismiss-keyguard
adb_run install --no-streaming -t "$apk" | tee "$artifact/install.txt"
grep -Fxq 'Success' "$artifact/install.txt"
adb_run shell pm grant "$app" android.permission.POST_NOTIFICATIONS
adb_run shell am start -S -n "$entry" | tee "$artifact/launch.txt"
grep -Fq "cmp=$entry" "$artifact/launch.txt"

pid=
ready=0
deadline=$((SECONDS + 90))
while (( SECONDS < deadline )); do
  pid=$(adb_run shell pidof "$app" | tr -d '\r') || true
  if [[ $pid =~ ^[0-9]+$ ]] && log_marker | grep -Fq 'mobile UI ready'; then
    ready=1
    break
  fi
  sleep 2
done
[[ $ready == 1 ]] || { echo 'The Rust UI never rendered.' >&2; exit 1; }
sleep 4
adb_run exec-out screencap -p > "$artifact/idle.png"
read -r width height < <(python3 - "$artifact/idle.png" <<'PY'
import pathlib, struct, sys
frame = pathlib.Path(sys.argv[1]).read_bytes()
print(*struct.unpack('>II', frame[16:24]))
PY
)
x=$((width / 2))
# The connect control sits in the connection card. Tap candidates cover it even
# if the card grows or the status line wraps; a tap off the control is harmless.
candidates=()
for percent in 27 29 31 33; do candidates+=($((height * percent / 100))); done

# A consent dialog is a system window; tap its accept button by its own bounds.
consent_tap() {
  adb_run shell uiautomator dump /sdcard/v2rust-consent.xml > /dev/null 2>&1 || return 1
  adb_run pull /sdcard/v2rust-consent.xml "$artifact/consent.xml" > /dev/null 2>&1 || return 1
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
        found = re.match(r'\[(\d+),(\d+)\]\[(\d+),(\d+)\]', node.get('bounds') or '')
        if found:
            x1, y1, x2, y2 = (int(v) for v in found.groups())
            print((x1 + x2) // 2, (y1 + y2) // 2)
            raise SystemExit(0)
raise SystemExit(1)
PY
  ) || return 1
  [[ -n $point ]] || return 1
  tap $point
  echo "accepted consent at $point" >> "$artifact/consent-taps.txt"
  sleep 2
  return 0
}

taps=0
connected=0
y_good=${candidates[1]}
deadline=$((SECONDS + 180))
while (( SECONDS < deadline )); do
  markers=$(log_marker)
  if grep -Fq 'mobile UI state connected' <<< "$markers"; then
    connected=1
    break
  fi
  if grep -Fq 'mobile UI state failed' <<< "$markers"; then
    break
  fi
  if grep -Fq 'mobile UI connect requested' <<< "$markers"; then
    consent_tap || true
  elif (( taps < ${#candidates[@]} )); then
    y_good=${candidates[taps]}
    tap "$x" "$y_good"
    taps=$((taps + 1))
  fi
  sleep 2
done
log_marker > "$artifact/service-log-connect.txt"
[[ $connected == 1 ]] || { echo 'Connect never reached the connected state.' >&2; exit 1; }
grep -Fq 'mobile UI connect requested' "$artifact/service-log-connect.txt"
grep -Fq 'tun and core connected' "$artifact/service-log-connect.txt"
grep -Fq 'session notification fed by core totals' "$artifact/service-log-connect.txt"

adb_run shell dumpsys activity services "$app" > "$artifact/services-connected.txt"
grep -F 'com.v2rust.client.MobileVpn' "$artifact/services-connected.txt"
grep -F 'isForeground=true' "$artifact/services-connected.txt"
adb_run shell dumpsys notification --noredact > "$artifact/notification-connected.txt"
grep -F 'Session data:' "$artifact/notification-connected.txt"
grep -F "$app" "$artifact/notification-connected.txt"
session_line=$(grep -F 'Session data:' "$artifact/notification-connected.txt" | head -1 | sed 's/^ *//')
echo "Notification after connect: $session_line" | tee -a "$artifact/smoke.txt"
adb_run exec-out screencap -p > "$artifact/connected.png"
adb_run shell cmd statusbar expand-notifications > /dev/null 2>&1 || true
sleep 2
adb_run exec-out screencap -p > "$artifact/shade.png" || true
adb_run shell cmd statusbar collapse > /dev/null 2>&1 || true

# The service must own the session with the UI gone.
sleep 15
adb_run shell input keyevent KEYCODE_HOME
sleep 3
adb_run shell dumpsys activity activities > "$artifact/foreground-home.txt"
! grep -Eq "(topResumedActivity|mResumedActivity).*$app" "$artifact/foreground-home.txt"
adb_run shell dumpsys activity services "$app" > "$artifact/services-background.txt"
grep -F 'com.v2rust.client.MobileVpn' "$artifact/services-background.txt"
grep -F 'isForeground=true' "$artifact/services-background.txt"
adb_run shell dumpsys notification --noredact > "$artifact/notification-background.txt"
grep -F 'Session data:' "$artifact/notification-background.txt"
[[ $(adb_run shell pidof "$app" | tr -d '\r') == "$pid" ]]
! log_marker | grep -Fq 'VPN disconnected'
later_line=$(grep -F 'Session data:' "$artifact/notification-background.txt" | head -1 | sed 's/^ *//')
echo "Notification with the UI closed: $later_line" | tee -a "$artifact/smoke.txt"

# The UI must read the live session back from the service, then stop it.
adb_run shell am start -n "$entry" > /dev/null
sleep 5
adb_run exec-out screencap -p > "$artifact/returned.png"
tap "$x" "$y_good"
disconnected=0
attempt=0
deadline=$((SECONDS + 90))
while (( SECONDS < deadline )); do
  if log_marker | grep -Fq 'mobile UI state disconnected'; then
    disconnected=1
    break
  fi
  if (( attempt < ${#candidates[@]} )); then
    tap "$x" "${candidates[attempt]}"
    attempt=$((attempt + 1))
  fi
  sleep 2
done
log_marker > "$artifact/service-log-disconnect.txt"
[[ $disconnected == 1 ]] || { echo 'Disconnect never reached the disconnected state.' >&2; exit 1; }
grep -Fq 'VPN disconnected' "$artifact/service-log-disconnect.txt"
sleep 3
adb_run shell dumpsys activity services "$app" > "$artifact/services-after.txt"
! grep -F 'com.v2rust.client.MobileVpn' "$artifact/services-after.txt"
adb_run shell dumpsys notification --noredact > "$artifact/notification-after.txt"
! grep -F 'Session data:' "$artifact/notification-after.txt"
adb_run exec-out screencap -p > "$artifact/disconnected.png"

adb_run logcat -b crash -d -v brief > "$artifact/crash-log.txt"
! grep -Eq "Process: $app([,: ]|$)|>>> $app <<<" "$artifact/crash-log.txt"
! grep -Fq 'event loop failed' "$artifact/android-log.txt"
[[ $(adb_run shell pidof "$app" | tr -d '\r') == "$pid" ]]
echo "PASS: Connect reached connected through a foreground VpnService that owned the session notification, survived closing the UI, and disconnected cleanly (PID $pid)." | tee -a "$artifact/smoke.txt"
if [[ -n ${GITHUB_STEP_SUMMARY:-} ]]; then cat "$artifact/smoke.txt" >> "$GITHUB_STEP_SUMMARY"; fi
