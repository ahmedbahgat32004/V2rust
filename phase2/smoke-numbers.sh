#!/usr/bin/env bash
# The D2 numbers gate: three numbers on an emulator, each in the two states the brief names,
# with the method written down beside them.
#
#   idle CPU, tunnel up and screen off     median of 60 one-second top samples
#   cold start, tunnel up                  median of five am start -W totals
#   memory, in both states                 PSS total from dumpsys meminfo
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
adb_run shell am start -S -n "$entry" > /dev/null
for _ in $(seq 1 30); do
  markers
  grep -Fq 'mobile UI ready' "$artifact/markers.txt" && break
  sleep 2
done
grep -Fq 'mobile UI ready' "$artifact/markers.txt" || { echo 'The UI never rendered.' >&2; exit 1; }

# The tunnel up, from the gate's own hook rather than by tapping a disc whose position
# depends on what the home screen is showing.
hook tunnel:connect
connected=0
for _ in $(seq 1 60); do
  sleep 2
  markers
  if grep -Fq 'mobile UI state connected' "$artifact/markers.txt"; then connected=1; break; fi
done
(( connected == 1 )) || { echo 'The tunnel never reached the connected state.' >&2; exit 1; }
echo "tunnel up" | tee -a "$artifact/smoke.txt"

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

# Idle CPU with the tunnel up and the screen off. The screen is put to sleep and the
# wakefulness read back, because a sampling window on a lit screen measures the screen.
markers
was_connected=$(marker_count 'mobile UI state connected')
adb_run shell input keyevent KEYCODE_SLEEP > /dev/null 2>&1 || true
sleep 3
wakefulness=$(adb_run shell dumpsys power 2>/dev/null | tr -d '\r' | grep -m1 'mWakefulness=' || true)
echo "power: ${wakefulness:-<empty>}" | tee -a "$artifact/smoke.txt"
echo "$wakefulness" | grep -q 'Asleep' || { echo 'The screen did not go to sleep, so an idle CPU sample would measure the screen.' >&2; exit 1; }
# One sample a second for a minute; the app's own lines carry the uid and the percentage.
adb_run shell top -b -d 1 -n 60 -o PID,USER,%CPU,ARGS > "$artifact/top-screen-off.txt" 2>&1 || true
grep -E "$app|v2rust" "$artifact/top-screen-off.txt" | awk '{print $3}' | grep -E '^[0-9.]+$' > "$artifact/cpu-screen-off.txt" || true
cpu_off=$(median < "$artifact/cpu-screen-off.txt")
samples_off=$(wc -l < "$artifact/cpu-screen-off.txt")
echo "idle CPU, screen off: median ${cpu_off:-<empty>}% of one core over $samples_off sample(s)" | tee -a "$artifact/smoke.txt"
(( samples_off > 0 )) || { echo 'The CPU sample produced no line for the app; the number cannot be reported.' >&2; exit 1; }
# Memory with the screen off, for the same state.
pss_off=$(adb_run shell dumpsys meminfo "$app" 2>/dev/null | tr -d '\r' | awk '/TOTAL PSS:/ {print $3; exit}')
echo "PSS with the screen off: ${pss_off:-<empty>} kB" | tee -a "$artifact/smoke.txt"
markers
(( $(marker_count 'mobile UI state connected') == was_connected )) \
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

cat > "$artifact/numbers.md" <<EOF
# D2 numbers, measured on an API-34 emulator

| number | state | value |
| --- | --- | --- |
| idle CPU | tunnel up, screen off | ${cpu_off}% of one core (median of $samples_off one-second samples) |
| cold start | tunnel up | ${cold} ms (median of five \`am start -W\` totals) |
| memory (PSS) | tunnel up, app open | ${pss_open} kB |
| memory (PSS) | tunnel up, screen off | ${pss_off} kB |

Method: \`phase2/smoke-numbers.sh\`, run on an x86_64 API-34 emulator by the numbers workflow.
The tunnel is brought up through the gate hook, the screen is put to sleep with KEYCODE_SLEEP
and its wakefulness read back before any CPU sample, and the CPU figure is the median of the
app's own lines from \`top -n 60 -d 1\`.

Not measured here: battery drain per hour with the screen off. An emulator's battery counter
measures a simulated cell, so the number would look measured and say nothing about a phone.
That one needs a real device.
EOF
cat "$artifact/numbers.md" | tee -a "$artifact/smoke.txt"
echo "PASS: the three emulator numbers are measured, and the fourth is named as one this device cannot give" | tee -a "$artifact/smoke.txt"
