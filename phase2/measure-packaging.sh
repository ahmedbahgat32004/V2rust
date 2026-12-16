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
  echo "extractNativeLibs: $(unzip -p "$apk" AndroidManifest.xml > /dev/null 2>&1 && echo 'see manifest')"
} | tee "$artifact/measure.txt"
grep -Fxq "ABI exercised: $abi" "$artifact/measure.txt"

adb_run shell input keyevent KEYCODE_WAKEUP
adb_run shell wm dismiss-keyguard
adb_run install --no-streaming -t "$apk" | tee "$artifact/install.txt"
grep -Fxq 'Success' "$artifact/install.txt"

# What the install actually costs on the device, in KB.
size=$(adb_run shell du -s /data/app/*/"$app"-* 2>/dev/null | tr -d '\r' | awk '{print $1}' | sort -n | tail -1)
echo "install size KB: ${size:-unknown}" | tee -a "$artifact/measure.txt"

# Cold start, five times, with the process killed in between.
: > "$artifact/cold.txt"
for run in 1 2 3 4 5; do
  adb_run shell am force-stop "$app"
  sleep 2
  adb_run shell am start -W -n "$entry" | tr -d '\r' | grep -E 'TotalTime|WaitTime' >> "$artifact/cold.txt"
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
