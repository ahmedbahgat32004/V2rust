#!/usr/bin/env bash
set -euo pipefail
apk=${1:?Pass x86_64 APK}
artifact=${2:-evidence-phase3}
mkdir -p "$artifact"
app=com.v2rust.client.phase3
entry="$app/.MobileActivity"
export ANDROID_SERIAL=${ANDROID_SERIAL:-emulator-5554}
adb_run() { timeout 40 adb "$@"; }
finish() {
  local rc=$?
  adb_run logcat -d -v threadtime -s v2rust-phase2 ActivityTaskManager AndroidRuntime libc DEBUG > "$artifact/android-log.txt" 2>&1 || true
  adb_run logcat -b crash -d -v threadtime > "$artifact/crash-log.txt" 2>&1 || true
  exit "$rc"
}
trap finish EXIT
{
  sha256sum "$apk"
  echo "API: $(adb_run shell getprop ro.build.version.sdk | tr -d '\r')"
  echo "ABI exercised: $(adb_run shell getprop ro.product.cpu.abi | tr -d '\r')"
  echo 'ARM64 build verified for packaging only, not executed.'
} | tee "$artifact/smoke.txt"
grep -Fxq 'ABI exercised: x86_64' "$artifact/smoke.txt"
adb_run logcat -c
adb_run shell input keyevent KEYCODE_WAKEUP
adb_run shell wm dismiss-keyguard
adb_run install --no-streaming -t "$apk" | tee "$artifact/install.txt"
grep -Fxq 'Success' "$artifact/install.txt"
adb_run shell am start -S -n "$entry" | tee "$artifact/launch.txt"
grep -Fq "cmp=$entry" "$artifact/launch.txt"
! grep -Eq '^Error|Exception' "$artifact/launch.txt"
foreground() {
  adb_run shell dumpsys activity activities > "$1"
  grep -Eq '(topResumedActivity|mResumedActivity).*com\.v2rust\.client\.phase3/([.]?MobileActivity|com\.v2rust\.client\.phase3\.MobileActivity)' "$1"
}
markers() {
  adb_run logcat -d --pid="$pid" -v brief -s v2rust-phase2 > "$artifact/native-startup.txt"
  grep -Fq 'android_main entered' "$artifact/native-startup.txt" &&
  grep -Fq 'GL surface ready: OpenGL ES' "$artifact/native-startup.txt" &&
  grep -Fq 'mobile UI ready' "$artifact/native-startup.txt" &&
  ! grep -Eq 'event loop (exited|failed)' "$artifact/native-startup.txt"
}
pid=
ready=0
deadline=$((SECONDS + 75))
while (( SECONDS < deadline )); do
  pid=$(adb_run shell pidof "$app" | tr -d '\r') || true
  if [[ $pid =~ ^[0-9]+$ ]] && markers && foreground "$artifact/foreground-first.txt"; then
    ready=1
    break
  fi
  sleep 2
done
[[ $ready == 1 ]] || { echo 'No foreground Rust GL frame within the launch deadline.' >&2; exit 1; }
sleep 3
adb_run exec-out screencap -p > "$artifact/first-frame.png"
# Tap the visible theme control on the pinned Pixel 2 profile. Coordinates are
# normalized from its verified dark screenshot, so saved preview scaling is irrelevant.
read -r theme_x theme_y < <(python3 - "$artifact/first-frame.png" <<'PY'
import pathlib, struct, sys
frame = pathlib.Path(sys.argv[1]).read_bytes()
w, h = struct.unpack('>II', frame[16:24])
print(round(w * 0.391), round(h * 0.053))
PY
)
adb_run shell input tap "$theme_x" "$theme_y"
light=0
for _ in {1..12}; do
  if adb_run logcat -d --pid="$pid" -v brief -s v2rust-phase2 | grep -F 'mobile UI theme light' > "$artifact/theme.txt"; then
    light=1
    break
  fi
  sleep 1
done
[[ $light == 1 ]] || { echo 'Light mode did not activate.' >&2; exit 1; }
sleep 30
foreground "$artifact/foreground-after-30s.txt"
[[ $(adb_run shell pidof "$app" | tr -d '\r') == "$pid" ]]
markers
adb_run exec-out screencap -p > "$artifact/after-30s.png"
python3 - "$artifact/first-frame.png" "$artifact/after-30s.png" <<'PY'
import pathlib,struct,sys
frames=[pathlib.Path(name).read_bytes() for name in sys.argv[1:]]
for frame in frames:
    assert frame.startswith(b'\x89PNG\r\n\x1a\n') and frame[12:16]==b'IHDR'
    assert all(struct.unpack('>II',frame[16:24]))
assert frames[0]!=frames[1], 'Dark and light screenshots are identical'
PY
adb_run logcat -b crash -d -v brief > "$artifact/crash-log.txt"
! grep -Eq 'Process: com\.v2rust\.client\.phase3([,: ]|$)|>>> com\.v2rust\.client\.phase3 <<<' "$artifact/crash-log.txt"
echo "PASS: dark and light UI, android_main, OpenGL ES, and same foreground PID $pid after 30 seconds." | tee -a "$artifact/smoke.txt"
if [[ -n ${GITHUB_STEP_SUMMARY:-} ]]; then cat "$artifact/smoke.txt" >> "$GITHUB_STEP_SUMMARY"; fi
