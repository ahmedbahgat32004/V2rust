#!/usr/bin/env bash
# Safety net for the three-tab build: it installs, launches, renders the Rust UI,
# switches all three tabs by touch, and keeps running. Each tap is confirmed by the
# log marker the tab itself writes, so a missed tap fails instead of passing quietly.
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

# The tab bar spans the full width above the system gesture area in three equal
# columns. The candidate heights cover the bar across densities and insets; a tap
# only counts when the tab reports itself selected.
tap_tab() {
  local marker=$1 column=$2 shot=$3
  local x=$(( width * column / 6 ))
  local offset
  for offset in 212 250 180 120 87 300 60 150 340; do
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
  echo "The tab did not switch to: $marker" >&2
  return 1
}

tap_tab 'mobile UI tab proxy' 3 tab-proxy.png
tap_tab 'mobile UI tab settings' 5 tab-settings.png
tap_tab 'mobile UI tab home' 1 tab-home-again.png

sleep 20
[[ $(adb_run shell pidof "$app" | tr -d '\r') == "$pid" ]]
markers
! grep -Eq 'event loop (exited|failed)' "$artifact/markers.txt"
adb_run logcat -b crash -d -v brief > "$artifact/crash-log.txt"
! grep -Eq "Process: $app([,: ]|$)|>>> $app <<<" "$artifact/crash-log.txt"
echo "PASS: the three tabs build installs, renders, switches Home/Proxy/Settings on touch, and holds PID $pid." | tee -a "$artifact/smoke.txt"
if [[ -n ${GITHUB_STEP_SUMMARY:-} ]]; then cat "$artifact/smoke.txt" >> "$GITHUB_STEP_SUMMARY"; fi
