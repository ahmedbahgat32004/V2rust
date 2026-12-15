#!/usr/bin/env bash
# Safety net for the mobile build: it installs, launches, renders the Rust UI, walks
# Home -> Settings -> the colour editor -> back -> Home -> the server list -> back.
# A tap only counts when the screen it opens writes a marker it had not written
# before, so a tap that lands nowhere fails instead of passing on a stale marker.
set -euo pipefail
apk=${1:?Pass the x86_64 APK built from the same source as the arm64 one}
artifact=${2:-evidence-tabs}
mkdir -p "$artifact"
app=com.v2rust.client
entry="$app/com.v2rust.client.ConnectedActivity"
export ANDROID_SERIAL=${ANDROID_SERIAL:-emulator-5554}
adb_run() { timeout 45 adb "$@"; }
markers() { adb_run logcat -d -v brief -s v2rust-phase2 v2rust-phase4 > "$artifact/markers.txt" 2>&1 || true; }
marker_count() {
  local count
  count=$(grep -Fc "$1" "$artifact/markers.txt" 2>/dev/null) || count=0
  echo "$count"
}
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

# tap_until MARKER X Y...: taps (X, Y) for each candidate Y until the marker has been
# written one more time than before, then screenshots the screen that wrote it.
tap_until() {
  local marker=$1 x=$2 shot=$3
  shift 3
  local before y waited
  markers
  before=$(marker_count "$marker")
  for y in "$@"; do
    adb_run shell input tap "$x" "$y"
    waited=0
    while (( waited < 8 )); do
      markers
      if (( $(marker_count "$marker") > before )); then
        sleep 2
        adb_run exec-out screencap -p > "$artifact/$shot"
        echo "PASS: $marker after tapping x=$x y=$y" | tee -a "$artifact/smoke.txt"
        return 0
      fi
      sleep 1
      waited=$(( waited + 1 ))
    done
  done
  echo "Nothing switched to: $marker" >&2
  return 1
}

# The bar has two items: Home on the right, Settings on the left.
tab_y=("$(( height - 60 ))" "$(( height - 90 ))" "$(( height - 40 ))" "$(( height - 130 ))" "$(( height - 170 ))")
# The server row sits just above the bar.
row_y=("$(( height - 320 ))" "$(( height - 290 ))" "$(( height - 350 ))" "$(( height - 260 ))" "$(( height - 380 ))" "$(( height - 230 ))" "$(( height - 200 ))" "$(( height - 170 ))" "$(( height - 140 ))" "$(( height - 110 ))" "$(( height - 400 ))" "$(( height - 430 ))" "$(( height - 460 ))" "$(( height - 500 ))" "$(( height - 540 ))" "$(( height - 580 ))" "$(( height - 620 ))" "$(( height - 660 ))" "$(( height - 700 ))")
# A sub-screen back control is the pill at the top left, under the status bar.
back_y=(90 120 70 150 180 210 60 240)
# The colours card sits under Appearance in Settings; its button is on the left.
colours_y=(560 590 530 620 500 650 470 680 440 710 410 380 350)

tap_until 'mobile UI tab settings' $(( width / 4 )) tab-settings.png "${tab_y[@]}"
tap_until 'mobile UI colours open' $(( width / 5 )) tab-colours.png "${colours_y[@]}"
tap_until 'mobile UI colours closed' 70 tab-colours-back.png "${back_y[@]}"
tap_until 'mobile UI tab home' $(( width * 3 / 4 )) tab-home-again.png "${tab_y[@]}"
tap_until 'mobile UI tab proxy' $(( width / 2 )) tab-proxy.png "${row_y[@]}"
tap_until 'mobile UI tab home' 70 tab-home-back.png "${back_y[@]}"

sleep 20
[[ $(adb_run shell pidof "$app" | tr -d '\r') == "$pid" ]]
markers
! grep -Eq 'event loop (exited|failed)' "$artifact/markers.txt"
! grep -Fq 'palette key missing' "$artifact/markers.txt"
grep -Fq 'palette keys ready: 20' "$artifact/markers.txt"
adb_run logcat -b crash -d -v brief > "$artifact/crash-log.txt"
! grep -Eq "Process: $app([,: ]|$)|>>> $app <<<" "$artifact/crash-log.txt"
echo "PASS: the build installs, renders the home screen, opens Settings and the colour editor, comes back, opens the server list, comes back, and holds PID $pid." | tee -a "$artifact/smoke.txt"
if [[ -n ${GITHUB_STEP_SUMMARY:-} ]]; then cat "$artifact/smoke.txt" >> "$GITHUB_STEP_SUMMARY"; fi
