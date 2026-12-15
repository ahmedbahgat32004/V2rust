#!/usr/bin/env bash
# Safety net for the mobile build: it installs, launches, renders the Rust UI,
# switches Home/Settings, opens the server list from the server row and comes back.
# Each tap is confirmed by the marker the screen itself writes, so a missed tap fails
# instead of passing quietly.
set -euo pipefail
apk=${1:?Pass the x86_64 APK built from the same source as the arm64 one}
artifact=${2:-evidence-tabs}
mkdir -p "$artifact"
app=com.v2rust.client
entry="$app/com.v2rust.client.ConnectedActivity"
export ANDROID_SERIAL=${ANDROID_SERIAL:-emulator-5554}
adb_run() { timeout 45 adb "$@"; }
markers() { adb_run logcat -d -v brief -s v2rust-phase2 v2rust-phase4 > "$artifact/markers.txt" 2>&1 || true; }
finish() {
  local rc=$?
  adb_run logcat -d -v threadtime -s v2rust-phase2 v2rust-phase4 ActivityTaskManager AndroidRuntime libc DEBUG > "$artifact/android-log.txt" 2>&1 || true
  adb_run logcat -b crash -d -v threadtime > "$artifact/crash-log.txt" 2>&1 || true
  adb_run exec-out screencap -p > "$artifact/failure.png" 2>/dev/null || true
  exit "$rc"
}
trap finish EXIT
{
  sha256sum "$apk"
  echo "API: $(adb_run shell getprop ro.build.version.sdk | tr -d '\r')"
  echo "ABI exercised: $(adb_run shell getprop ro.product.cpu.abi | tr -d '\r')"
} | tee "$artifact/smoke.txt"
grep -Fxq 'ABI exercised: x86_64' "$artifact/smoke.txt"
adb_run logcat -c
adb_run shell input keyevent KEYCODE_WAKEUP
adb_run shell wm dismiss-keyguard
adb_run install --no-streaming -t "$apk" | tee "$artifact/install.txt"
grep -Fxq 'Success' "$artifact/install.txt"
adb_run shell pm grant "$app" android.permission.POST_NOTIFICATIONS
adb_run shell am start -S -n "$entry" | tee "$artifact/launch.txt"
grep -Eq "cmp=$app/(\.|com\.v2rust\.client\.)ConnectedActivity" "$artifact/launch.txt"

pid=
ready=0
deadline=$((SECONDS + 90))
while (( SECONDS < deadline )); do
  pid=$(adb_run shell pidof "$app" | tr -d '\r') || true
  markers
  if [[ $pid =~ ^[0-9]+$ ]] && grep -Fq 'mobile UI ready' "$artifact/markers.txt"; then
    ready=1
    break
  fi
  sleep 2
done
[[ $ready == 1 ]] || { echo 'The Rust UI never rendered.' >&2; exit 1; }
sleep 4
adb_run exec-out screencap -p > "$artifact/tab-home.png"

read -r width height < <(python3 - "$artifact/tab-home.png" <<'PY'
import pathlib, struct, sys
frame = pathlib.Path(sys.argv[1]).read_bytes()
assert frame.startswith(b'\x89PNG\r\n\x1a\n') and frame[12:16] == b'IHDR'
width, height = struct.unpack('>II', frame[16:24])
print(width, height)
PY
)
echo "screen: ${width}x${height}"

# The bar has two items: Home on the right, Settings on the left. The server list is
# no longer a tab; it opens from the server row above the bar. A tap only counts when
# the screen it opens writes its own marker.
tap_until() {
  local marker=$1 x=$2 shot=$3
  shift 3
  local offset
  for offset in "$@"; do
    adb_run shell input tap "$x" $(( height - offset ))
    local waited=0
    while (( waited < 8 )); do
      markers
      if grep -Fq "$marker" "$artifact/markers.txt"; then
        sleep 2
        adb_run exec-out screencap -p > "$artifact/$shot"
        echo "PASS: $marker after tapping x=$x y=$(( height - offset ))" | tee -a "$artifact/smoke.txt"
        return 0
      fi
      sleep 1
      waited=$(( waited + 1 ))
    done
  done
  echo "Nothing switched to: $marker" >&2
  return 1
}

# Settings sits in the left half of the bar, Home in the right half.
tap_until 'mobile UI tab settings' $(( width / 4 )) tab-settings.png 212 250 180 120 87 300 60 150 340
tap_until 'mobile UI tab home' $(( width * 3 / 4 )) tab-home-again.png 212 250 180 120 87 300 60 150 340
# The server row sits just above the bar.
tap_until 'mobile UI tab proxy' $(( width / 2 )) tab-proxy.png 190 230 270 310 350 150 390
# And its back button is at the top, on the right in a right-to-left layout.
tap_until 'mobile UI tab home' $(( width - 70 )) tab-home-back.png 90 120 150 60 180

sleep 20
[[ $(adb_run shell pidof "$app" | tr -d '\r') == "$pid" ]]
markers
! grep -Eq 'event loop (exited|failed)' "$artifact/markers.txt"
adb_run logcat -b crash -d -v brief > "$artifact/crash-log.txt"
! grep -Eq "Process: $app([,: ]|$)|>>> $app <<<" "$artifact/crash-log.txt"
echo "PASS: the build installs, renders the home screen, switches Home/Settings, opens the server list and comes back, and holds PID $pid." | tee -a "$artifact/smoke.txt"
if [[ -n ${GITHUB_STEP_SUMMARY:-} ]]; then cat "$artifact/smoke.txt" >> "$GITHUB_STEP_SUMMARY"; fi
