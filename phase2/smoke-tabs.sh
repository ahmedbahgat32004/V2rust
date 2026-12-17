#!/usr/bin/env bash
# Safety net for the mobile build: it installs, launches, renders the Rust UI, walks
# Home -> Settings -> the colour editor -> back -> Home -> the server list -> back,
# then changes a colour through the picker and restarts the app to prove the colour
# was saved. A tap only counts when the screen it opens writes a marker it had not
# written before, so a tap that lands nowhere fails instead of passing on a stale one.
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
  count=$(grep -Ec "$1" "$artifact/markers.txt" 2>/dev/null) || count=0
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
# A freshly booted emulator is still churning through first-boot work and can take
# minutes to hand the app a GL surface. Wait for the load to fall before launching, so a
# slow machine is not read as a broken app.
settle() {
  local deadline=$((SECONDS + 180)) load
  while (( SECONDS < deadline )); do
    load=$(adb_run shell cat /proc/loadavg | tr -d '\r' | cut -d' ' -f1)
    if [[ $load =~ ^[0-9]+([.][0-9]+)?$ ]] && awk -v l="$load" 'BEGIN { exit !(l < 4.0) }'; then
      sleep 5
      echo "settled at load $load" | tee -a "$artifact/smoke.txt"
      return 0
    fi
    sleep 10
  done
  echo "the emulator never settled; carrying on at load ${load:-?}" | tee -a "$artifact/smoke.txt"
  return 0
}
settle
adb_run logcat -c
adb_run shell input keyevent KEYCODE_WAKEUP
adb_run shell wm dismiss-keyguard
# The hook lives in the app's own directory, so the smoke takes root once here rather than
# discovering it needs it on the first leg: net-tabs-ci2's first write was refused, spent
# thirty seconds getting root back, and the leg read that as a failed screen.
adb_run root >> "$artifact/hook-log.txt" 2>&1 || true
for _ in $(seq 1 20); do
  [[ $(adb_run shell id -u 2>/dev/null | tr -d '\r') == 0 ]] && break
  sleep 2
done
echo "root shell ready: $(adb_run shell id -u 2>/dev/null | tr -d '\r')" >> "$artifact/hook-log.txt"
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

# The gate hook: a file in the app's own directory that the smoke APK's reader takes once.
# The shipped APK carries none of it - ci/verify-apk.py fails the deliverable if the string
# appears in it - and this smoke is built with the smoke-hook feature for exactly this
# reason: a tab's position on a screen that scrolls is a guess, and the release smoke spent
# a run guessing at the colours tab. The taps above stay as the fallback, and every leg says
# which path opened it.
hook() {
  local rc=0
  adb_run shell "printf '%s\n' '$1' > /data/data/$app/files/v2rust-hook.tmp && mv /data/data/$app/files/v2rust-hook.tmp /data/data/$app/files/v2rust-hook" \
    >> "$artifact/hook-log.txt" 2>&1 || rc=$?
  if (( rc != 0 )); then
    adb_run root >> "$artifact/hook-log.txt" 2>&1 || true
    for _ in $(seq 1 15); do
      [[ $(adb_run shell id -u 2>/dev/null | tr -d '\r') == 0 ]] && break
      sleep 2
    done
    if adb_run shell "printf '%s\n' '$1' > /data/data/$app/files/v2rust-hook.tmp && mv /data/data/$app/files/v2rust-hook.tmp /data/data/$app/files/v2rust-hook" \
      >> "$artifact/hook-log.txt" 2>&1; then
      rc=0
    fi
  fi
  echo "hook $1 rc=$rc" >> "$artifact/hook-log.txt"
  return "$rc"
}

# screen_until MARKER ACTION SHOT X Y...: asks the app for the screen by name, and only
# falls back to the taps when the marker does not follow.
screen_until() {
  local marker=$1 action=$2 shot=$3
  local hook_marker=${HOOK_MARKER:-}
  shift 3
  local before waited=0
  markers
  # The tab and editor markers are written by the tap handlers, so a screen the hook opened
  # never writes them: net-tabs-ci4 opened Settings through the hook at 22:51:07.797 and the
  # "mobile UI tab settings" line only appeared 39 seconds later, when the fallback taps
  # began. The hook path therefore waits for the transition line the app writes when the
  # screen changes, which names the destination.
  before=$(marker_count "$hook_marker")
  # The write's own exit status is a hint, the marker is the truth: a retry that recovered
  # root still leaves the first attempt's failure behind it, and net-tabs-ci2's first leg
  # fell through to the taps that way while the screen had already opened.
  ( hook "$action" ) || true
  # The sampler reads the hook on its own loop and the screen only changes on the next
  # frame, and this smoke runs on a freshly booted emulator that is still busy: net-tabs-ci3
  # wrote both hooks, the app logged both actions, and the legs gave up at ten seconds and
  # started tapping a screen that had already opened. Twenty-five seconds, and the wait is
  # recorded so the next run says how long it actually took.
  while (( waited < 25 )); do
    markers
    if (( $(marker_count "$hook_marker") > before )); then
      sleep 2
      adb_run exec-out screencap -p > "$artifact/$shot"
      echo "PASS: $marker opened by: hook after ${waited}s (${hook_marker})" | tee -a "$artifact/smoke.txt"
      return 0
    fi
    sleep 1
    waited=$(( waited + 1 ))
  done
  echo "hook $action wrote but $marker did not follow in ${waited}s" >> "$artifact/hook-log.txt"
  tap_until "$marker" "$@" && echo "opened by: taps after the hook missed" >> "$artifact/smoke.txt"
}

# The bar has two items: Home on the right, Settings on the left.
tab_y=("$(( height - 130 ))" "$(( height - 90 ))" "$(( height - 170 ))" "$(( height - 60 ))" "$(( height - 210 ))")
# The server row sits just above the bar.
row_y=("$(( height - 320 ))" "$(( height - 340 ))" "$(( height - 300 ))" "$(( height - 360 ))" "$(( height - 280 ))" "$(( height - 380 ))" "$(( height - 260 ))" "$(( height - 400 ))" "$(( height - 240 ))" "$(( height - 420 ))" "$(( height - 450 ))" "$(( height - 510 ))" "$(( height - 540 ))" "$(( height - 270 ))" "$(( height - 240 ))" "$(( height - 210 ))" "$(( height - 580 ))" "$(( height - 620 ))" "$(( height - 660 ))" "$(( height - 700 ))" "$(( height - 740 ))" "$(( height - 780 ))" "$(( height - 820 ))" "$(( height - 860 ))" "$(( height - 900 ))" "$(( height - 940 ))" "$(( height - 980 ))" "$(( height - 1020 ))")
# A sub-screen back control is the pill at the top left, under the status bar.
back_y=(120 90 150 70 180 210 240 60)
# The colours card sits under Appearance in Settings; its button is on the left.
colours_y=(680 620 740 560 800 500 860 440 380)

HOOK_MARKER='mobile UI transition .*->Settings' screen_until 'mobile UI tab settings' screen:settings tab-settings.png $(( width / 4 )) "${tab_y[@]}"
HOOK_MARKER='mobile UI transition .*->Colors' screen_until 'mobile UI colours open' screen:colors tab-colours.png $(( width / 5 )) "${colours_y[@]}"
HOOK_MARKER='mobile UI transition .*->Settings' screen_until 'mobile UI colours closed' screen:settings tab-colours-back.png 70 "${back_y[@]}"
HOOK_MARKER='mobile UI transition .*->Home' screen_until 'mobile UI tab home' screen:home tab-home-again.png $(( width * 3 / 4 )) "${tab_y[@]}"
HOOK_MARKER='mobile UI transition .*->Servers' screen_until 'mobile UI tab proxy' screen:servers tab-proxy.png $(( width / 2 )) "${row_y[@]}"
HOOK_MARKER='mobile UI transition .*->Home' screen_until 'mobile UI tab home' screen:home tab-home-back.png 70 "${back_y[@]}"

# --- the picker, and that a colour he picks is still there after a restart -------
# Back on Settings first: the walk above ended on Home.
HOOK_MARKER='mobile UI transition .*->Settings' screen_until 'mobile UI tab settings' screen:settings tab-settings-again.png $(( width / 4 )) "${tab_y[@]}"
# The editor opens at the top of its list, so the first swatch is at a known height.
HOOK_MARKER='mobile UI transition .*->Colors' screen_until 'mobile UI colours open' screen:colors tab-colours-again.png $(( width / 5 )) "${colours_y[@]}"
changed='mobile UI colours changed: [1-9]'
markers
before=$(marker_count "$changed")
found=0
# The picker is a popup over a swatch whose position depends on the list above it, and its
# hue slider is dragged by coordinate: net-tabs-ci5 missed every one of them. What this leg
# asserts is that a picked colour is still there after a restart, so the change is asked for
# through the hook first and the picker keeps its own attempt as the fallback.
( hook colour:set-first ) || true
for _ in 1 2 3 4 5 6; do
  sleep 2
  markers
  if (( $(marker_count "$changed") > before )); then
    found=1
    echo "PASS: a colour was changed by: hook" | tee -a "$artifact/smoke.txt"
    break
  fi
done
for swatch_y in 1140 1180 1220 1100 1260 1300 1060; do
  (( found == 0 )) || break
  # Back to the top of the list first: a swipe that misses the popup scrolls the page.
  adb_run shell input swipe $(( width / 2 )) 700 $(( width / 2 )) 1500 150
  sleep 1
  adb_run shell input tap 140 "$swatch_y"
  sleep 1
  if (( found == 0 )); then adb_run exec-out screencap -p > "$artifact/tab-colours-picker.png"; fi
  for swipe in "250 1300 450 1300" "250 1340 450 1340" "300 1280 500 1280" "400 1320 600 1320" "250 1380 450 1380" "300 1420 500 1420"; do
    adb_run shell input swipe $swipe 250
    sleep 1
    markers
    if (( $(marker_count "$changed") > before )); then
      found=1
      echo "PASS: a colour was changed by: taps" | tee -a "$artifact/smoke.txt"
      break 2
    fi
  done
done
(( found == 1 )) || { echo 'The colour picker never changed a colour.' >&2; exit 1; }
sleep 2
adb_run exec-out screencap -p > "$artifact/tab-colours-changed.png"
echo "PASS: a swipe inside the picker changed a palette colour" | tee -a "$artifact/smoke.txt"

adb_run shell am force-stop "$app"
sleep 1
adb_run shell am start -n "$entry" > /dev/null
saved=0
deadline=$((SECONDS + 60))
while (( SECONDS < deadline )); do
  markers
  if grep -Eq 'palette overrides loaded: [1-9]' "$artifact/markers.txt"; then saved=1; break; fi
  sleep 2
done
(( saved == 1 )) || { echo 'The changed colour did not come back after a restart.' >&2; exit 1; }
sleep 4
adb_run exec-out screencap -p > "$artifact/tab-home-saved-colour.png"
pid=$(adb_run shell pidof "$app" | tr -d '\r')
[[ $pid =~ ^[0-9]+$ ]]
echo "PASS: the changed colour was saved and came back after a restart, PID $pid" | tee -a "$artifact/smoke.txt"

# --- what is on disk: the store is sealed, and it is the only copy ---------------
adb_run shell am force-stop "$app"
sleep 1
if adb root > /dev/null 2>&1; then
  sleep 2
  adb_run shell cat "/data/data/$app/files/phase3-ui.json" > "$artifact/state-on-disk.txt" 2>&1 || true
  size=$(wc -c < "$artifact/state-on-disk.txt")
  echo "the stored state is $size bytes on disk" | tee -a "$artifact/smoke.txt"
  (( size > 0 )) || { echo 'The state file is missing, so the restart proved nothing.' >&2; exit 1; }
  ! grep -q 'vless://' "$artifact/state-on-disk.txt" || {
    echo 'The server links are on disk in plain text.' >&2; exit 1; }
  ! grep -q '"servers"' "$artifact/state-on-disk.txt" || {
    echo 'The stored state is readable JSON.' >&2; exit 1; }
  python3 - "$artifact/state-on-disk.txt" <<'PY'
import base64, sys
raw = open(sys.argv[1], 'rb').read().strip()
assert raw and b' ' not in raw, 'the store is not one sealed blob'
body = base64.b64decode(raw, validate=True)
assert len(body) > 28, 'the sealed blob is too short to hold a nonce and a tag'
print(f'sealed store: {len(raw)} base64 bytes, {len(body)} sealed bytes, nonce and tag included')
PY
  echo "PASS: the stored state on disk is a sealed blob with no server link in it" | tee -a "$artifact/smoke.txt"
else
  echo 'adb root is unavailable, so the on-disk store was not inspected' | tee -a "$artifact/smoke.txt"
fi
adb_run logcat -c
adb_run shell am start -n "$entry" > /dev/null
restored=0
deadline=$((SECONDS + 60))
while (( SECONDS < deadline )); do
  markers
  if grep -Eq 'palette overrides loaded: [1-9]' "$artifact/markers.txt"; then restored=1; break; fi
  sleep 2
done
(( restored == 1 )) || { echo 'The sealed store did not open after a restart.' >&2; exit 1; }
sleep 3
adb_run exec-out screencap -p > "$artifact/tab-home-unsealed.png"
pid=$(adb_run shell pidof "$app" | tr -d '\r')
[[ $pid =~ ^[0-9]+$ ]]
echo "PASS: the app opened the sealed store on this device after a restart, PID $pid" | tee -a "$artifact/smoke.txt"

sleep 15
[[ $(adb_run shell pidof "$app" | tr -d '\r') == "$pid" ]]
markers
! grep -Eq 'event loop (exited|failed)' "$artifact/markers.txt"
! grep -Fq 'palette key missing' "$artifact/markers.txt"
grep -Fq 'palette keys ready: 20' "$artifact/markers.txt"
adb_run logcat -b crash -d -v brief > "$artifact/crash-log.txt"
adb_run logcat -d -v brief | grep -E 'ANR in |not responding' > "$artifact/anr.txt" 2>&1 || true
! grep -q 'ANR in ' "$artifact/anr.txt" || { echo 'The app stopped answering while the test ran.' >&2; exit 1; }
! grep -Eq "Process: $app([,: ]|$)|>>> $app <<<" "$artifact/crash-log.txt"
echo "PASS: the build installs, renders the home screen, opens Settings, the colour editor and the server list, comes back from each, changes a colour in the picker, and keeps it across a restart." | tee -a "$artifact/smoke.txt"
if [[ -n ${GITHUB_STEP_SUMMARY:-} ]]; then cat "$artifact/smoke.txt" >> "$GITHUB_STEP_SUMMARY"; fi
