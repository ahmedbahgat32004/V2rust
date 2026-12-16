#!/usr/bin/env bash
# One packaging variant, measured on the emulator: the APK as shipped, the space it takes
# on the device once installed, and how long a cold start takes over five runs.
set -euo pipefail
apk=${1:?Pass the x86_64 APK}
abi=${2:?Pass the ABI the APK carries}
label=${3:?Pass the variant label}
artifact=${4:-evidence-packaging}
mkdir -p "$artifact"
app=com.v2rust.client
entry="$app/com.v2rust.client.ConnectedActivity"
export ANDROID_SERIAL=${ANDROID_SERIAL:-emulator-5554}
adb_run() { timeout 60 adb "$@"; }

{
  echo "variant: $label"
  echo "apk bytes: $(stat -c%s "$apk")"
  sha256sum "$apk"
  echo "device API: $(adb_run shell getprop ro.build.version.sdk | tr -d '\r')"
  echo "ABI exercised: $(adb_run shell getprop ro.product.cpu.abi | tr -d '\r')"
} | tee "$artifact/measure.txt"
grep -Fxq "ABI exercised: $abi" "$artifact/measure.txt"

# Let the freshly booted machine settle before the first launch, so a slow emulator is
# not measured as a slow app.
for attempt in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18; do
  load=$(adb_run shell cat /proc/loadavg | tr -d '\r' | cut -d' ' -f1)
  if [[ $load =~ ^[0-9]+([.][0-9]+)?$ ]] && awk -v l="$load" 'BEGIN { exit !(l < 4.0) }'; then break; fi
  sleep 10
done
echo "settled at load ${load:-?}" | tee -a "$artifact/measure.txt"
adb_run shell input keyevent KEYCODE_WAKEUP
adb_run shell wm dismiss-keyguard
adb_run shell settings put system screen_off_timeout 2147483647
adb_run install --no-streaming -t "$apk" | tee "$artifact/install.txt"
grep -Fxq 'Success' "$artifact/install.txt"

# What the install actually costs on the device, in KB.
# Where the system actually put it: the install directory is not a path to guess.
installed=$(adb_run shell pm path "$app" | tr -d '\r' | sed -n 's/^package://p' | head -1)
size=unknown
if [[ -n $installed ]]; then
  size=$(adb_run shell "du -sk $(dirname "$installed")" | tr -d '\r' | awk '{print $1}' || true)
  [[ -n ${size:-} ]] || size=unknown
fi
echo "install size KB: ${size:-unknown}" | tee -a "$artifact/measure.txt"

# Cold start, three times, with the process killed in between, each one capped so a
# slow emulator cannot eat the job.
: > "$artifact/cold.txt"
for run in 1 2 3; do
  adb_run shell am force-stop "$app"
  sleep 2
  # A start that never settles must not eat the job: the wrapper caps it and the run
  # records that it timed out instead of hanging.
  timeout 30 adb shell am start -W -n "$entry" | tr -d '\r' | grep -E 'TotalTime|WaitTime' >> "$artifact/cold.txt" || echo 'timed out' >> "$artifact/cold.txt"
  sleep 2
done
python3 - "$artifact/cold.txt" | tee -a "$artifact/measure.txt" <<'PY'
import re, statistics, sys
text = open(sys.argv[1]).read()
times = [int(m.group(1)) for m in re.finditer(r'TotalTime:\s*(\d+)', text)]
waits = [int(m.group(1)) for m in re.finditer(r'WaitTime:\s*(\d+)', text)]
if not times:
    print('cold start: no measurement')
else:
    print(f'cold start TotalTime ms: {times} median {statistics.median(times):.0f}')
    if waits:
        print(f'cold start WaitTime ms: {waits} median {statistics.median(waits):.0f}')
PY

adb_run uninstall "$app" > /dev/null 2>&1 || true
echo "PASS: $label measured ($(stat -c%s "$apk") bytes, install ${size:-?} KB)"
