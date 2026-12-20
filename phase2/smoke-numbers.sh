#!/usr/bin/env bash
# The D2 numbers gate: three numbers on an emulator, each in the two states the brief names,
# with the method written down beside them.
#
#   idle CPU, tunnel up, screen off        median of 60 one-second top samples
#   idle CPU, tunnel up, screen on         the same window, app open
#   cold start, tunnel up                  median of five am start -W totals
#   memory, in every state                 PSS total from dumpsys meminfo
#
# Not measured here, and the notes have to say so: battery drain per hour. An emulator's
# battery counter measures a simulated cell, so an hour of batterystats would produce a
# number that looks measured and says nothing about a phone. That one needs a real device.
#
# It runs on a schedule rather than on every push, because the CPU median is an hour of
# sampling and no push-time gate can hold that.
set -euo pipefail
apk=${1:?Pass the x86_64 APK built with the net-ci feature}
artifact=${2:-evidence-numbers}
relay_port=8443
mkdir -p "$artifact"
app=com.v2rust.client
entry="$app/com.v2rust.client.ConnectedActivity"
export ANDROID_SERIAL=${ANDROID_SERIAL:-emulator-5554}
adb_run() { timeout 90 adb "$@"; }
markers() { adb_run logcat -d -v brief -s v2rust-phase2 v2rust-phase4 > "$artifact/markers.txt" 2>&1 || true; }
marker_count() { grep -cF "$1" "$artifact/markers.txt" 2>/dev/null || true; }
as_root() {
  adb_run root >> "$artifact/adbd.txt" 2>&1 || true
  for _ in $(seq 1 25); do
    [[ $(adb_run shell /system/bin/id -u 2>/dev/null | tr -d '\r') == 0 ]] && return 0
    sleep 1
  done
  return 1
}
hook() {
  local rc=0
  as_root || { echo "The gate could not take adbd root to deliver its hook: $1" >&2; exit 1; }
  adb_run shell "mkdir -p /data/data/$app/files && printf '%s\n' '$1' > /data/data/$app/files/v2rust-hook.tmp && mv /data/data/$app/files/v2rust-hook.tmp /data/data/$app/files/v2rust-hook" \
    >> "$artifact/hook-log.txt" 2>&1 || rc=$?
  adb_run shell "chmod 644 /data/data/$app/files/v2rust-hook" >> "$artifact/hook-log.txt" 2>&1 || true
  echo "hook $1 rc=$rc" >> "$artifact/hook-log.txt"
  (( rc == 0 )) || { echo "The gate could not deliver its hook action: $1" >&2; exit 1; }
}
median() { python3 -c 'import statistics,sys; xs=[float(x) for x in sys.stdin.read().split()]; print(round(statistics.median(xs),2) if xs else "")'; }

python3 ci/vless-relay.py --port "$relay_port" --dns-port 5353 --http-port 8081 > "$artifact/relay.log" 2>&1 &
relay=$!
trap '[[ -n ${relay:-} ]] && kill "$relay" 2>/dev/null || true' EXIT
sleep 2
grep -Fq "relay listening on $relay_port" "$artifact/relay.log"

adb_run shell input keyevent KEYCODE_WAKEUP > /dev/null 2>&1 || true
adb_run shell wm dismiss-keyguard > /dev/null 2>&1 || true
adb_run install --no-streaming -t "$apk" | tee "$artifact/install.txt"
grep -Fxq 'Success' "$artifact/install.txt"
adb_run shell pm clear "$app" > "$artifact/clear.txt" 2>&1 || true
adb_run shell pm grant "$app" android.permission.POST_NOTIFICATIONS > /dev/null 2>&1 || true
{
  sha256sum "$apk"
  echo "API: $(adb_run shell getprop ro.build.version.sdk | tr -d '\r')"
  echo "ABI exercised: $(adb_run shell getprop ro.product.cpu.abi | tr -d '\r')"
} | tee -a "$artifact/smoke.txt"
adb_run shell am start -S -n "$entry" > /dev/null
for _ in $(seq 1 30); do
  markers
  grep -Fq 'mobile UI ready' "$artifact/markers.txt" && break
  sleep 2
done
grep -Fq 'mobile UI ready' "$artifact/markers.txt" || { echo 'The UI never rendered.' >&2; exit 1; }
# A configuration change in the first seconds of an emulator run recreates the activity, and a
# hook delivered to the instance that died goes with it: one run sat on "the tunnel never
# reached the connected state" with the destroy marker sitting right after the ready line, and
# measured nothing. So the screen is given a moment to settle, and if it was recreated the
# activity is started again before anything is delivered.
sleep 8
markers
ready_line=$(grep -nE 'mobile UI ready' "$artifact/markers.txt" | tail -1 | cut -d: -f1 || true)
destroy_line=$(grep -nE 'activity destroy entered' "$artifact/markers.txt" | tail -1 | cut -d: -f1 || true)
if [[ -n $ready_line && -n $destroy_line && $destroy_line -gt $ready_line ]]; then
  echo "the activity was recreated after it first drew; starting it again" | tee -a "$artifact/smoke.txt"
  adb_run shell am start -S -n "$entry" > /dev/null
  for _ in $(seq 1 30); do
    markers
    grep -Fq 'mobile UI ready' "$artifact/markers.txt" && break
    sleep 2
  done
  sleep 5
fi

# The tunnel up, from the gate's own hook rather than by tapping a disc whose position
# depends on what the home screen is showing. Android asks for the VPN consent the first time
# after a clear, and the app cannot dismiss that itself: the dialog is the system's, so the
# gate finds its button by name and taps its centre, and the numbers run would otherwise sit
# on a dialog until the wait expired (which is exactly what the first run did).
consent_tap() {
  adb_run shell uiautomator dump /sdcard/numbers-consent.xml > /dev/null 2>&1 || return 1
  adb_run pull /sdcard/numbers-consent.xml "$artifact/consent.xml" > /dev/null 2>&1 || return 1
  local point
  point=$(python3 - "$artifact/consent.xml" <<'PY2'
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
PY2
  ) || return 1
  [[ -n $point ]] || return 1
  adb_run shell input tap $point >> "$artifact/consent.txt" 2>&1 || true
  echo "tapped $point" >> "$artifact/consent.txt"
  return 0
}
hook tunnel:connect
connected=0
consent_done=0
redelivered=0
for tick in $(seq 1 60); do
  sleep 2
  markers
  if grep -Fq 'mobile UI state connected' "$artifact/markers.txt"; then connected=1; break; fi
  if (( consent_done == 0 )) && grep -Fq 'mobile UI connect requested' "$artifact/markers.txt"; then
    consent_tap && consent_done=1 || true
  fi
  # A hook is read once by whichever instance of the app sees it. If the request never landed -
  # a recreated activity took the file with it - ask again rather than waiting out the window
  # and reporting a tunnel that never came up.
  if (( tick % 15 == 0 )) && (( redelivered < 3 )) && ! grep -Fq 'mobile UI connect requested' "$artifact/markers.txt"; then
    redelivered=$((redelivered + 1))
    echo "no connect request after $((tick * 2))s; asking again ($redelivered)" | tee -a "$artifact/smoke.txt"
    hook tunnel:connect
  fi
done
(( connected == 1 )) || { echo 'The tunnel never reached the connected state.' >&2; exit 1; }
echo "tunnel up (consent tapped: $consent_done)" | tee -a "$artifact/smoke.txt"

# Memory, tunnel up and the app open on the home screen.
pss_open=$(adb_run shell dumpsys meminfo "$app" 2>/dev/null | tr -d '\r' | awk '/TOTAL PSS:/ {print $3; exit}')
echo "PSS with the app open: ${pss_open:-<empty>} kB" | tee -a "$artifact/smoke.txt"

# Cold start, five times, with the tunnel up: the process is killed between runs so each
# number is a real start rather than a warm resume.
: > "$artifact/cold-start.txt"
for i in 1 2 3 4 5; do
  adb_run shell am force-stop "$app" > /dev/null 2>&1 || true
  sleep 2
  total=$(adb_run shell am start -W -n "$entry" 2>/dev/null | tr -d '\r' | awk '/TotalTime:/ {print $2; exit}')
  echo "run $i: ${total:-}" | tee -a "$artifact/cold-start.txt"
  sleep 2
done
cold=$(grep -oE 'run [0-9]+: [0-9]+' "$artifact/cold-start.txt" | awk '{print $3}' | median)
echo "cold start median: ${cold:-<empty>} ms" | tee -a "$artifact/smoke.txt"

# The five force-stops above took the service with them, so the tunnel is brought back before
# anything is sampled: an idle number taken with no tunnel measures an idle app, not an idle
# tunnel, and that is the number the brief asks for.
markers
was_requested=$(marker_count 'mobile UI connect requested')
hook tunnel:connect
reconnected=0
for _ in $(seq 1 45); do
  sleep 2
  markers
  if (( $(marker_count 'mobile UI state connected') > 0 )) && \
     [[ $(grep -E 'mobile UI state (connected|disconnected)' "$artifact/markers.txt" | tail -1) == *connected* ]]; then
    reconnected=1
    break
  fi
  if (( consent_done == 0 )) && (( $(marker_count 'mobile UI connect requested') > was_requested )); then
    consent_tap && consent_done=1 || true
  fi
done
(( reconnected == 1 )) || { echo 'The tunnel did not come back after the cold-start runs, so the idle sample has nothing to measure.' >&2; exit 1; }
echo "tunnel back up after the cold-start runs" | tee -a "$artifact/smoke.txt"

# A settle before anything is sampled. The reconnect above carries the app's own startup work -
# the first numbers off this gate were a 0.0% median against a 5.86% mean, which is a window
# that began while the app was still starting rather than an idle one.
sleep 20

# Idle CPU with the tunnel up and the screen off. The screen is put to sleep and the
# wakefulness read back, because a sampling window on a lit screen measures the screen.
markers
was_disconnected=$(marker_count 'mobile UI state disconnected')
adb_run shell input keyevent KEYCODE_SLEEP > /dev/null 2>&1 || true
sleep 3
wakefulness=$(adb_run shell dumpsys power 2>/dev/null | tr -d '\r' | grep -m1 'mWakefulness=' || true)
echo "power: ${wakefulness:-<empty>}" | tee -a "$artifact/smoke.txt"
echo "$wakefulness" | grep -q 'Asleep' || { echo 'The screen did not go to sleep, so an idle CPU sample would measure the screen.' >&2; exit 1; }
# The screen going off is itself work: the surface is destroyed and the activity pauses. A
# window that begins in that second measures the transition, not the idle state, and the first
# run of this gate showed exactly that - six samples at 55-64% and then 0-1% for the rest, a
# 0.0% median against a 6% mean. Ten seconds of settle, then the window.
sleep 10
# Frames drawn while nothing can see them are a defect the brief names outright, and this is
# the only window where the app is invisible with the tunnel up, so it is counted here rather
# than trusted: logcat is cleared, the window runs, and any frame marker inside it fails.
adb_run logcat -c > /dev/null 2>&1 || true
# One sample a second for a minute, and the percentage comes from ci/top-cpu.py, which is
# tested on the host against both shapes of top's header rather than in a comment.
adb_run shell top -b -d 1 -n 60 > "$artifact/top-screen-off.txt" 2>&1 || true
python3 ci/top-cpu.py "$artifact/top-screen-off.txt" "$app" > "$artifact/cpu-screen-off.txt" \
  || { echo "The CPU sample could not be read out of top's output: $(python3 ci/top-cpu.py "$artifact/top-screen-off.txt" "$app" 2>&1 >/dev/null)" >&2; exit 1; }
cpu_off=$(median < "$artifact/cpu-screen-off.txt")
samples_off=$(wc -l < "$artifact/cpu-screen-off.txt")
# The median is the brief's figure; the mean and the peak go beside it because the first
# samples after a reconnect carry the app's own settling, and a reader deserves to see that
# rather than a suspiciously round median.
cpu_mean=$(python3 -c 'import statistics,sys; xs=[float(x) for x in sys.stdin.read().split()]; print(round(statistics.mean(xs),2) if xs else "")' < "$artifact/cpu-screen-off.txt")
cpu_peak=$(python3 -c 'import sys; xs=[float(x) for x in sys.stdin.read().split()]; print(round(max(xs),2) if xs else "")' < "$artifact/cpu-screen-off.txt")
echo "idle CPU, screen off: median ${cpu_off:-<empty>}% of one core over $samples_off sample(s), mean ${cpu_mean:-}%, peak ${cpu_peak:-}%" | tee -a "$artifact/smoke.txt"
(( samples_off > 0 )) || { echo 'The CPU sample produced no line for the app; the number cannot be reported.' >&2; exit 1; }
# Memory with the screen off, for the same state.
pss_off=$(adb_run shell dumpsys meminfo "$app" 2>/dev/null | tr -d '\r' | awk '/TOTAL PSS:/ {print $3; exit}')
echo "PSS with the screen off: ${pss_off:-<empty>} kB" | tee -a "$artifact/smoke.txt"
markers
(( $(marker_count 'mobile UI state disconnected') == was_disconnected )) \
  || { echo 'The tunnel dropped during the screen-off window, so the idle CPU number is not the tunnel idle.' >&2; exit 1; }

# The brief's own rule: anything above about 2% of one core while the screen is off is a bug,
# not a note. It fails by name rather than being reported and shrugged at.
python3 - "$cpu_off" <<'PY'
import sys
try:
    value = float(sys.argv[1])
except ValueError:
    raise SystemExit("no CPU median to judge")
if value > 2.0:
    raise SystemExit(f"idle CPU with the screen off is {value}% of one core, above the 2% the brief calls a bug")
print(f"PASS: idle CPU with the screen off is {value}% of one core, inside the 2% the brief allows")
PY

# What drew while the screen was off. The markers file was cleared above, so anything in it
# now happened inside the invisible window.
markers
frames_hidden=$(grep -cE 'mobile UI frame cause=' "$artifact/markers.txt" 2>/dev/null || true)
echo "frames drawn while the screen was off: ${frames_hidden:-0}" | tee -a "$artifact/smoke.txt"
(( frames_hidden == 0 )) || { echo "The app drew $frames_hidden frame(s) while the screen was off and the tunnel was up." >&2; exit 1; }

# The other state the brief names: app open, tunnel up, screen on. Same method, same window,
# with the same settle after the app comes to the foreground.
adb_run shell input keyevent KEYCODE_WAKEUP > /dev/null 2>&1 || true
sleep 2
adb_run shell am start -n "$entry" > /dev/null 2>&1 || true
sleep 20
markers
disconnected_before_on=$(marker_count 'mobile UI state disconnected')
# Frames and figure retargets during the visible window, so the CPU number can be read for what
# it is: the app redraws while the tunnel carries traffic, and how much traffic is the
# device's own, not the app's.
adb_run logcat -c > /dev/null 2>&1 || true
adb_run shell top -b -d 1 -n 60 > "$artifact/top-screen-on.txt" 2>&1 || true
python3 ci/top-cpu.py "$artifact/top-screen-on.txt" "$app" > "$artifact/cpu-screen-on.txt" \
  || { echo "The CPU sample with the screen on could not be read out of top's output." >&2; exit 1; }
cpu_on=$(median < "$artifact/cpu-screen-on.txt")
samples_on=$(wc -l < "$artifact/cpu-screen-on.txt")
cpu_on_mean=$(python3 -c 'import statistics,sys; xs=[float(x) for x in sys.stdin.read().split()]; print(round(statistics.mean(xs),2) if xs else "")' < "$artifact/cpu-screen-on.txt")
cpu_on_peak=$(python3 -c 'import sys; xs=[float(x) for x in sys.stdin.read().split()]; print(round(max(xs),2) if xs else "")' < "$artifact/cpu-screen-on.txt")
markers
frames_on=$(grep -cE 'mobile UI frame cause=' "$artifact/markers.txt" 2>/dev/null || true)
retargets_on=$(grep -cE 'mobile UI figure [0-9] retargeted' "$artifact/markers.txt" 2>/dev/null || true)
echo "idle CPU, screen on: median ${cpu_on:-<empty>}% of one core over $samples_on sample(s), mean ${cpu_on_mean:-}%, peak ${cpu_on_peak:-}%" | tee -a "$artifact/smoke.txt"
echo "frames drawn while the screen was on: ${frames_on:-0}, of which figure retargets: ${retargets_on:-0}" | tee -a "$artifact/smoke.txt"
# What the budget judges is the rule, not the traffic. A count per minute depends on how many
# bytes the emulator happened to carry - the same build measured 44 and then 91 retargets in two
# runs - so a count cannot be a gate. The gap between two rolls of the same figure is a property
# of the code: with the cap it cannot be under a second.
gaps=$(grep -oE 'mobile UI figure [01] retargeted to [^ ]+ after [0-9.]+s' "$artifact/markers.txt" 2>/dev/null | sed 's/.*after //; s/s$//' || true)
gap_count=$(printf '%s\n' "$gaps" | grep -c . || true)
if (( gap_count > 0 )); then
  min_gap=$(printf '%s\n' "$gaps" | sort -n | head -1)
  echo "rate rolls: ${retargets_on:-0} in the window, closest two ${min_gap}s apart over ${gap_count} measured gap(s)" | tee -a "$artifact/smoke.txt"
  python3 - "$min_gap" <<'PY2'
import sys
gap = float(sys.argv[1])
if gap < 0.95:
    raise SystemExit(f"the rate figures rolled {gap}s apart, and the rule is at most once a second")
print(f"PASS: the rate figures rolled at least {gap}s apart, inside the once-a-second rule")
PY2
else
  echo "rate rolls: ${retargets_on:-0} in the window, no gap measured (a roll with no previous one)" | tee -a "$artifact/smoke.txt"
fi
pss_on=$(adb_run shell dumpsys meminfo "$app" 2>/dev/null | tr -d '\r' | awk '/TOTAL PSS:/ {print $3; exit}')
echo "PSS with the screen on: ${pss_on:-<empty>} kB" | tee -a "$artifact/smoke.txt"
markers
(( $(marker_count 'mobile UI state disconnected') == disconnected_before_on )) \
  || { echo 'The tunnel dropped during the screen-on window, so that CPU number is not the tunnel idle.' >&2; exit 1; }

cat > "$artifact/numbers.md" <<EOF
# D2 numbers, measured on an API-34 emulator

| number | state | value |
| --- | --- | --- |
| idle CPU | tunnel up, screen off | ${cpu_off}% of one core (median of $samples_off one-second samples; mean ${cpu_mean}%, peak ${cpu_peak}%) |
| idle CPU | tunnel up, screen on, app open | ${cpu_on}% of one core (median of $samples_on one-second samples; mean ${cpu_on_mean}%, peak ${cpu_on_peak}%) |
| cold start | tunnel up | ${cold} ms (median of five \`am start -W\` totals) |
| memory (PSS) | tunnel up, app open | ${pss_open} kB |
| memory (PSS) | tunnel up, screen off | ${pss_off} kB |
| memory (PSS) | tunnel up, screen on | ${pss_on} kB |

Method: \`phase2/smoke-numbers.sh\`, run on an x86_64 API-34 emulator by the numbers workflow.
The tunnel is brought up through the gate hook and given 20 seconds to settle before any
sample. The screen is put to sleep with KEYCODE_SLEEP and its wakefulness read back before the
screen-off window, and the CPU figure is the median of the app's own lines from
\`top -n 60 -d 1\`, with the mean and the peak beside it. Each window is checked for a
disconnected marker, so a sample taken while the tunnel had dropped fails instead of being
reported.

The CPU figures are the emulator's, inflated by SwiftShader software rendering, and they are
not a phone's numbers: they show the shape of the work, not its cost to a battery.

The screen-on figure is the app redrawing while the tunnel carries traffic. On the emulator
that traffic is the device's own background traffic, because the tunnel carries every app; the
frames column beside the number says how much of the window was spent drawing, and the app
draws nothing once the counters stop - the markers end at moving= and the idle tail.

Not measured here: battery drain per hour with the screen off. An emulator's battery counter
measures a simulated cell, so the number would look measured and say nothing about a phone.
That one needs a real device.
EOF
cat "$artifact/numbers.md" | tee -a "$artifact/smoke.txt"
echo "PASS: the numbers are measured in both states the brief names, and battery is named as the one this device cannot give" | tee -a "$artifact/smoke.txt"
