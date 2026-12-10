#!/usr/bin/env bash
set -euo pipefail
apk=${1:?Specify x86_64 APK}
artifact=${2:-evidence}
mkdir -p "$artifact"
app=com.v2rust.client
entry="$app/.MainActivity"
export ANDROID_SERIAL=${ANDROID_SERIAL:-emulator-5554}
adb_bounded() { timeout 45 adb "$@"; }
finish() {
  local rc=$?
  adb_bounded logcat -d -v threadtime -s AndroidRuntime ActivityTaskManager libc DEBUG v2rust-smoke > "$artifact/android-log.txt" 2>&1 || true
  adb_bounded logcat -b crash -d -v threadtime > "$artifact/crash-log.txt" 2>&1 || true
  exit "$rc"
}
trap finish EXIT
{
  echo "APK: $(basename -- "$apk")"
  echo "SHA256: $(sha256sum "$apk" | cut -d ' ' -f 1)"
  echo "Device: $ANDROID_SERIAL"
  echo "API: $(adb_bounded shell getprop ro.build.version.sdk | tr -d '\r')"
  echo "ABI exercised: $(adb_bounded shell getprop ro.product.cpu.abi | tr -d '\r')"
  echo 'ARM64 APK is built and checked for packaging only, not executed here.'
} | tee "$artifact/smoke.txt"
grep -qx 'ABI exercised: x86_64' "$artifact/smoke.txt"
adb_bounded logcat -c
adb_bounded shell input keyevent KEYCODE_WAKEUP
adb_bounded shell wm dismiss-keyguard
adb_bounded install --no-streaming -t "$apk" | tee "$artifact/install.txt"
grep -qx 'Success' "$artifact/install.txt"
# Start an explicit cold launch; am -W waits for activity launch completion.
adb_bounded shell am start -S -W -n "$entry" | tee "$artifact/launch.txt"
grep -Eq '^Status: ok\s*$' "$artifact/launch.txt"
grep -Eq '^Activity: com\.v2rust\.client/([.]?MainActivity|com\.v2rust\.client\.MainActivity)\s*$' "$artifact/launch.txt"
assert_foreground() {
  local file=$1
  adb_bounded shell dumpsys activity activities > "$file"
  grep -Eq '(topResumedActivity|mResumedActivity|ResumedActivity).*com\.v2rust\.client/([.]?MainActivity|com\.v2rust\.client\.MainActivity)' "$file"
}
# Wait for an app-specific UI marker. This rules out passing on the Android splash screen.
# Android's view tree is available for the Phase 1 Java baseline. Phase 2 adds its own GL marker.
ready=0
for _ in {1..8}; do
  if adb_bounded shell uiautomator dump /sdcard/v2rust-smoke.xml >/dev/null && \
     adb_bounded pull /sdcard/v2rust-smoke.xml "$artifact/ui.xml" >/dev/null && \
     python3 - "$artifact/ui.xml" <<'PY'
import sys
import xml.etree.ElementTree as ET
nodes = [n for n in ET.parse(sys.argv[1]).iter('node') if n.get('package') == 'com.v2rust.client']
assert any(n.get('text') == 'No servers yet. Paste a link below.' for n in nodes), 'App content not visible yet'
assert any(n.get('text', '').lower() == 'connect' for n in nodes), 'Startup status tick has not set Connect yet'
PY
  then
    ready=1
    break
  fi
  sleep 1
done
[[ $ready == 1 ]]
assert_foreground "$artifact/activity-first.txt"
first_pid=$(adb_bounded shell pidof "$app" | tr -d '\r')
[[ $first_pid =~ ^[0-9]+$ ]]
adb_bounded exec-out screencap -p > "$artifact/first-frame.png"
python3 - "$artifact/first-frame.png" <<'PY'
import struct, sys
with open(sys.argv[1], 'rb') as f:
    header = f.read(24)
assert header.startswith(b'\x89PNG\r\n\x1a\n') and header[12:16] == b'IHDR', 'Invalid screenshot'
w, h = struct.unpack('>II', header[16:24])
assert w > 0 and h > 0
print(f'Screenshot: {w} x {h}')
PY
sleep 30
assert_foreground "$artifact/activity-after-30s.txt"
[[ $(adb_bounded shell pidof "$app" | tr -d '\r') == "$first_pid" ]]
adb_bounded logcat -d -v brief -s v2rust-smoke:I > "$artifact/libbox-startup.txt"
grep -Fq 'libbox JNI ready' "$artifact/libbox-startup.txt"
! grep -Fq 'libbox JNI initialization failed' "$artifact/libbox-startup.txt"
adb_bounded logcat -b crash -d -v brief > "$artifact/crash-log.txt"
! grep -Eq 'Process: com\.v2rust\.client([,: ]|$)|>>> com\.v2rust\.client <<<' "$artifact/crash-log.txt"
echo 'PASS: x86_64 installed, drew app content, and remained foreground 30 seconds with the same PID.' | tee -a "$artifact/smoke.txt"
if [[ -n ${GITHUB_STEP_SUMMARY:-} ]]; then
  cat "$artifact/smoke.txt" >> "$GITHUB_STEP_SUMMARY"
fi
