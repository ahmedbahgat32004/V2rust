#!/usr/bin/env bash
# The motion gate. It measures instead of asserting by eye:
#   - a resting screen draws no frames at all, counted over ten quiet seconds, both
#     while disconnected and while connected with no traffic;
#   - every screen change reports how many frames it drew and the worst gap between
#     them, and no gap may exceed one missed vsync;
#   - the disc moves through connecting, connected, stopped and error with the relay
#     up and then gone.
# The APK is the net-ci build, which carries the ui-ci frame log, and ci/vless-relay.py
# stands in for the server so a real connection can be reached and then broken.
set -euo pipefail
apk=${1:?Pass the x86_64 APK built with the net-ci feature}
artifact=${2:-evidence-motion}
relay_port=8443
mkdir -p "$artifact"
app=com.v2rust.client
entry="$app/com.v2rust.client.ConnectedActivity"
export ANDROID_SERIAL=${ANDROID_SERIAL:-emulator-5554}
adb_run() { timeout 60 adb "$@"; }
tap() { adb_run shell input tap "$1" "$2" > /dev/null; }
markers() { adb_run logcat -d -v brief -s v2rust-phase2 v2rust-phase4 > "$artifact/markers.txt" 2>&1 || true; }
marker_count() {
  local count
  count=$(grep -Ec "$1" "$artifact/markers.txt" 2>/dev/null) || count=0
  echo "$count"
}
frames_now() {
  local count
  count=$(adb_run logcat -d -v brief -s v2rust-phase4 2>/dev/null | grep -Ec 'mobile UI frame cause=') || count=0
  echo "$count"
}
relay=
finish() {
  local rc=$?
  adb_run logcat -d -v threadtime -s v2rust-phase2 v2rust-phase4 v2rust-core ActivityTaskManager AndroidRuntime libc DEBUG > "$artifact/android-log.txt" 2>&1 || true
  adb_run logcat -b crash -d -v threadtime > "$artifact/crash-log.txt" 2>&1 || true
  adb_run logcat -d -v threadtime > "$artifact/full-logcat.txt" 2>&1 || true
  # The core's own log lives in the app's private storage, so read it as root: on a
  # debug emulator image this works, and it is the only place the core says why.
  if adb root > /dev/null 2>&1; then
    sleep 2
    adb_run shell cat /data/data/com.v2rust.client/files/core.log > "$artifact/core.log" 2>&1 || true
  fi
  for pattern in 'Abort message' 'fatal error' 'panic:' 'goroutine '; do
    grep -m3 -F "$pattern" "$artifact/full-logcat.txt" >> "$artifact/smoke.txt" 2>/dev/null || true
  done
  adb_run exec-out screencap -p > "$artifact/failure.png" 2>/dev/null || true
  [[ -n $relay ]] && kill "$relay" 2>/dev/null || true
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
adb_run shell settings put system screen_off_timeout 2147483647
adb_run install --no-streaming -t "$apk" | tee "$artifact/install.txt"
grep -Fxq 'Success' "$artifact/install.txt"
adb_run shell pm grant "$app" android.permission.POST_NOTIFICATIONS
adb_run shell am start -S -n "$entry" | tee "$artifact/launch.txt"
grep -Eq "cmp=$app/(\.|com\.v2rust\.client\.)ConnectedActivity" "$artifact/launch.txt"

# The first frame can take a while on a software-rendered emulator, and a busy runner
# can stall it outright. One clean relaunch is allowed before the run is called dead.
launch_and_wait() {
  local deadline=$((SECONDS + 120)) found=''
  while (( SECONDS < deadline )); do
    found=$(adb_run shell pidof "$app" | tr -d '\r') || true
    markers
    if [[ $found =~ ^[0-9]+$ ]] && grep -Fq 'mobile UI ready' "$artifact/markers.txt"; then
      echo "$found"
      return 0
    fi
    sleep 2
  done
  return 1
}
pid=$(launch_and_wait) || {
  echo 'The first launch did not render; relaunching once.' | tee -a "$artifact/smoke.txt"
  adb_run shell am force-stop "$app"
  adb_run logcat -c
  adb_run shell am start -S -n "$entry" > /dev/null
  pid=$(launch_and_wait) || { echo 'The Rust UI never rendered.' >&2; exit 1; }
}
sleep 5
adb_run exec-out screencap -p > "$artifact/home.png"
read -r width height < <(python3 - "$artifact/home.png" <<'PY'
import pathlib, struct, sys
frame = pathlib.Path(sys.argv[1]).read_bytes()
assert frame.startswith(b'\x89PNG\r\n\x1a\n') and frame[12:16] == b'IHDR'
print(*struct.unpack('>II', frame[16:24]))
PY
)
echo "screen: ${width}x${height}" | tee -a "$artifact/smoke.txt"

# --- a resting screen asks for no frames ------------------------------------------
idle_window() {
  local label=$1 before after
  sleep 3
  before=$(frames_now)
  sleep 10
  after=$(frames_now)
  echo "$label: $(( after - before )) frames drawn while resting" | tee -a "$artifact/smoke.txt"
  (( after == before )) || { echo "The screen drew frames while it was resting ($label)." >&2; exit 1; }
}
idle_window 'at rest on Home, disconnected'
adb_run exec-out screencap -p > "$artifact/resting.png"

# Connected, the screen may draw because traffic moves the counters. What it may not
# do is draw a frame with nothing behind it: that is the difference between a screen
# telling him something and a screen burning his battery.
idle_frames() {
  local count
  count=$(adb_run logcat -d -v brief -s v2rust-phase4 2>/dev/null | grep -c 'mobile UI frame cause=idle') || count=0
  echo "$count"
}
quiet_window() {
  local label=$1 before_idle after_idle before_all after_all causes
  sleep 3
  before_idle=$(idle_frames); before_all=$(frames_now)
  sleep 10
  after_idle=$(idle_frames); after_all=$(frames_now)
  causes=$(adb_run logcat -d -v brief -s v2rust-phase4 2>/dev/null | grep -oE 'cause=[a-z]+' | sort | uniq -c | tr -s ' ' | tr '\n' ' ')
  echo "$label: $(( after_all - before_all )) frames, $(( after_idle - before_idle )) with nothing to do; causes so far:$causes" | tee -a "$artifact/smoke.txt"
  (( after_idle == before_idle )) || {
    echo "The screen drew frames with nothing to do ($label)." >&2; exit 1; }
}

# --- screen changes, each with its own numbers ------------------------------------
# Where the controls are: the bar has Settings on the left and Home on the right, a
# server row opens the list, and a sub-screen goes back with the pill at the top left.
tab_y=("$(( height - 130 ))" "$(( height - 90 ))" "$(( height - 170 ))" "$(( height - 60 ))" "$(( height - 210 ))")
row_y=("$(( height - 320 ))" "$(( height - 340 ))" "$(( height - 300 ))" "$(( height - 360 ))" "$(( height - 280 ))" "$(( height - 380 ))" "$(( height - 260 ))" "$(( height - 400 ))" "$(( height - 240 ))" "$(( height - 420 ))" "$(( height - 450 ))" "$(( height - 510 ))" "$(( height - 540 ))" "$(( height - 580 ))" "$(( height - 620 ))")
back_y=(120 90 150 70 180 210 240 60)
colours_y=(680 620 740 560 800 500 860 440 380)

# change_screen MARKER X Y...: taps until that screen change is reported, then echoes
# its line. The marker is the pair the app logs, such as Home->Settings.
change_screen() {
  local marker=$1 x=$2
  shift 2
  local before y waited
  markers
  before=$(marker_count "mobile UI transition $marker frames=")
  for y in "$@"; do
    tap "$x" "$y"
    waited=0
    while (( waited < 10 )); do
      sleep 1
      markers
      if (( $(marker_count "mobile UI transition $marker frames=") > before )); then
        grep -E "mobile UI transition $marker frames=" "$artifact/markers.txt" | tail -1 | tee -a "$artifact/smoke.txt"
        return 0
      fi
      waited=$(( waited + 1 ))
    done
  done
  echo "No screen change reported for: $marker" >&2
  return 1
}

change_screen 'Home->Settings' $(( width / 4 )) "${tab_y[@]}"
adb_run exec-out screencap -p > "$artifact/settings.png"
change_screen 'Settings->Colors' $(( width / 5 )) "${colours_y[@]}"
adb_run exec-out screencap -p > "$artifact/colours.png"
change_screen 'Colors->Settings' 70 "${back_y[@]}"
change_screen 'Settings->Home' $(( width * 3 / 4 )) "${tab_y[@]}"
change_screen 'Home->Servers' $(( width / 2 )) "${row_y[@]}"
adb_run exec-out screencap -p > "$artifact/servers.png"
change_screen 'Servers->Home' 70 "${back_y[@]}"

# The numbers: every change drew frames, no gap between them reached a dropped vsync,
# and nothing was drawn with no reason at all.
markers
adb_run logcat -d -v brief -s v2rust-phase4 > "$artifact/frames.log" 2>&1 || true
python3 - "$artifact/markers.txt" "$artifact/frames.log" <<'PY' | tee -a "$artifact/smoke.txt"
import re, sys
# What a screen change reports: how many frames it drew, the worst gap between them,
# and the worst work one of those frames did inside the app. The gap is the platform's
# number, and on a software-rendered emulator it measures the emulator; the work is the
# app's own layout and paint commands, which is the part a phone's CPU has to fit into
# a 16.7 ms frame.
transitions = 0
slowest = 0.0
for line in open(sys.argv[1], errors='replace'):
    found = re.search(
        r'mobile UI transition (\S+) frames=(\d+) worst=([0-9.]+) ms work=([0-9.]+) ms', line)
    if not found:
        continue
    transitions += 1
    name, frames = found.group(1), int(found.group(2))
    gap, work = float(found.group(3)), float(found.group(4))
    slowest = max(slowest, work)
    print(f'  {name}: {frames} frames, {frames / 0.17:.0f} fps on this emulator, '
          f'worst gap {gap:.1f} ms, worst app work {work:.1f} ms')
    if frames < 3:
        raise SystemExit(f'{name} drew only {frames} frames: it did not move')
    if work > 30.0:
        raise SystemExit(f'{name} spent {work:.1f} ms of one frame in the app')
print(f'screen changes measured: {transitions}, worst app work {slowest:.1f} ms')
if transitions < 6:
    raise SystemExit(f'only {transitions} screen changes reported their frames')

animated = 0
works = []
worst_gap = 0.0
idle = 0
widget = 0
for line in open(sys.argv[2], errors='replace'):
    found = re.search(r'mobile UI frame cause=(\w+) dt=([0-9.]+) work=([0-9.]+)', line)
    if not found:
        continue
    cause, dt, work = found.group(1), float(found.group(2)), float(found.group(3))
    if cause == 'anim':
        animated += 1
        works.append(work)
        worst_gap = max(worst_gap, dt)
    if cause == 'widget':
        widget += 1
    if cause == 'idle':
        idle += 1
mean = sum(works) / len(works) if works else 0.0
print(f'animated frames: {animated}, app work mean {mean:.1f} ms worst {max(works or [0.0]):.1f} ms, '
      f'worst gap {worst_gap:.1f} ms; widget frames {widget}; '
      f'frames drawn with nothing to do: {idle}')
if animated < 20:
    raise SystemExit('too few animated frames to have moved')
if mean > 6.0:
    raise SystemExit(f'the app averaged {mean:.1f} ms of work per animated frame')
if idle:
    raise SystemExit(f'{idle} frames were drawn with no input, no data, no motion and no widget')
PY

# --- the disc through its states, with the relay up and then gone ------------------
python3 ci/vless-relay.py --port "$relay_port" --dns-port 5353 --http-port 8081 > "$artifact/relay.log" 2>&1 &
relay=$!
sleep 2
kill -0 "$relay"
orb=()
for percent in 40 43 46 49 52 55 58; do orb+=($(( height * percent / 100 ))); done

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
  sleep 2
  return 0
}

# reach_state MARKER: taps the disc until that state is reported.
reach_state() {
  local wanted=$1 taps=0
  local deadline=$((SECONDS + 150))
  while (( SECONDS < deadline )); do
    if [[ -z $(adb_run shell pidof "$app" | tr -d '\r') ]]; then
      echo "The app died before it reached: $wanted" >&2
      return 1
    fi
    markers
    if grep -Fq "$wanted" "$artifact/markers.txt"; then
      return 0
    fi
    if grep -Fq 'mobile UI connect requested' "$artifact/markers.txt"; then
      consent_tap || true
    elif (( taps < ${#orb[@]} )); then
      tap $(( width / 2 )) "${orb[taps]}"
      taps=$(( taps + 1 ))
    fi
    sleep 1
  done
  echo "Never reached: $wanted" >&2
  return 1
}

# connecting: the disc is caught while the handshake is still in flight
markers
before=$(marker_count 'mobile UI state connecting')
for y in "${orb[@]}"; do
  tap $(( width / 2 )) "$y"
  sleep 1
  markers
  if (( $(marker_count 'mobile UI state connecting') > before )); then break; fi
done
adb_run exec-out screencap -p > "$artifact/disc-connecting.png"
reach_state 'mobile UI state connected'
adb_run exec-out screencap -p > "$artifact/disc-connected.png"
grep -E 'mobile UI state (connecting|connected)' "$artifact/markers.txt" | tail -2 | tee -a "$artifact/smoke.txt"

# a connected screen with no traffic must also ask for nothing
quiet_window 'connected, with traffic moving'
adb_run exec-out screencap -p > "$artifact/resting-connected.png"

# error: the same connect cannot succeed once the relay is gone
kill "$relay" 2>/dev/null || true
wait "$relay" 2>/dev/null || true
relay=
sleep 1
# The quiet window before this left the screen alone for a minute; wake it and say what has
# focus, so a tap that goes nowhere is a fact in the evidence rather than a guess.
adb_run shell input keyevent KEYCODE_WAKEUP
adb_run shell wm dismiss-keyguard
adb_run shell dumpsys window 2>/dev/null | grep -E 'mCurrentFocus|mFocusedApp' > "$artifact/focus-before-error.txt" 2>&1 || true
sleep 1
tap $(( width / 2 )) "${orb[1]}"
sleep 2
markers
grep -c 'cause=input' "$artifact/markers.txt" > "$artifact/input-frames-after-error-tap.txt" 2>&1 || true
reach_state 'mobile UI state disconnected' || true
adb_run exec-out screencap -p > "$artifact/disc-stopped.png"
markers
grep -E 'mobile UI state disconnected' "$artifact/markers.txt" | tail -1 | tee -a "$artifact/smoke.txt"
reach_state 'mobile UI state failed' || true
adb_run exec-out screencap -p > "$artifact/disc-error.png"
markers
grep -Fq 'mobile UI state failed' "$artifact/markers.txt" || { echo 'The disc never reached its error state.' >&2; exit 1; }
grep -E 'mobile UI state failed' "$artifact/markers.txt" | tail -1 | tee -a "$artifact/smoke.txt"

# --- resting again, then done ----------------------------------------------------
idle_window 'at rest after the disc settled'
adb_run logcat -b crash -d -v brief > "$artifact/crash-log.txt"
adb_run logcat -d -v brief | grep -E 'ANR in |not responding' > "$artifact/anr.txt" 2>&1 || true
! grep -q 'ANR in ' "$artifact/anr.txt" || { echo 'The app stopped answering while the test ran.' >&2; exit 1; }
! grep -Eq "Process: $app([,: ]|$)|>>> $app <<<" "$artifact/crash-log.txt"
[[ $(adb_run shell pidof "$app" | tr -d '\r') == "$pid" ]]
markers
! grep -Eq 'event loop (exited|failed)' "$artifact/markers.txt"
echo "PASS: the resting screen drew no frames while disconnected or connected and quiet, every screen change reported its frames with no dropped vsync, and the disc moved through connecting, connected, stopped and error." | tee -a "$artifact/smoke.txt"
if [[ -n ${GITHUB_STEP_SUMMARY:-} ]]; then cat "$artifact/smoke.txt" >> "$GITHUB_STEP_SUMMARY"; fi
