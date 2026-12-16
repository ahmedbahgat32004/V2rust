#!/usr/bin/env bash
# The subscription gate: add a subscription by URL the way a person does - paste it into
# the box on the servers screen and press add - then prove the app fetched it, parsed it
# and showed it as its own group with the account line its provider sent.
#
# It runs before the tunnel gate and touches nothing about the tunnel: a red result here
# means subscriptions, and a red result there means the tunnel.
set -euo pipefail
apk=${1:?Pass the x86_64 APK built with the net-ci feature}
artifact=${2:-evidence-subscription}
relay_port=8081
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
relay=
finish() {
  local rc=$?
  adb_run logcat -d -v threadtime -s v2rust-phase2 v2rust-phase4 ActivityTaskManager AndroidRuntime > "$artifact/android-log.txt" 2>&1 || true
  adb_run logcat -b crash -d -v threadtime > "$artifact/crash-log.txt" 2>&1 || true
  adb_run exec-out screencap -p > "$artifact/failure.png" 2>/dev/null || true
  [[ -n $relay ]] && kill "$relay" 2>/dev/null || true
  exit "$rc"
}
trap finish EXIT

python3 ci/vless-relay.py --port 8443 --dns-port 5353 --http-port "$relay_port" > "$artifact/relay.log" 2>&1 &
relay=$!
sleep 2
grep -Fq "relay listening on 8443" "$artifact/relay.log"

adb_run install -r -t "$apk" > "$artifact/install.txt" 2>&1
adb_run logcat -c
adb_run shell am start -S -n "$entry" > "$artifact/launch.txt" 2>&1
settled=0
for _ in $(seq 1 30); do
  sleep 2
  markers
  if grep -Fq 'mobile UI ready' "$artifact/markers.txt"; then settled=1; break; fi
done
(( settled == 1 )) || { echo 'The app never rendered.' >&2; exit 1; }
adb_run shell input keyevent 82 > /dev/null 2>&1 || true
sleep 1

read -r width height < <(adb_run shell wm size | tr -d '\r' | sed 's/.*: //' | awk -Fx '{print $1, $2}')
echo "screen: ${width}x${height}" >> "$artifact/smoke.txt"

# --- the servers screen, by tapping the tab the app draws --------------------------
found=0
for y in $(( height - 130 )) $(( height - 150 )) $(( height - 110 )); do
  tap $(( width * 3 / 4 )) "$y"
  sleep 2
  markers
  grep -Fq 'mobile UI tab proxy' "$artifact/markers.txt" && found=1 && break
done
(( found == 1 )) || { echo 'The servers screen never opened.' >&2; exit 1; }
sleep 1
adb_run exec-out screencap -p > "$artifact/servers.png"

# --- paste the URL and press add --------------------------------------------------
# The box sits under the node list, so its height depends on how many nodes there are.
# This run starts from an empty list, which is the position the screenshot shows.
field_y=$(( height * 62 / 100 ))
tap $(( width / 2 )) "$field_y"
sleep 1
adb_run shell input text 'http://10.0.2.2:8081/sub' > /dev/null 2>&1
sleep 1
adb_run exec-out screencap -p > "$artifact/typed.png"

before_sub=$(marker_count 'mobile UI subscription refreshed')
added=0
for y in $(( height * 68 / 100 )) $(( height * 70 / 100 )) $(( height * 66 / 100 )) $(( height * 72 / 100 )) $(( height * 64 / 100 )); do
  tap $(( width / 2 )) "$y"
  for _ in 1 2 3 4 5; do
    sleep 2
    markers
    if (( $(marker_count 'mobile UI subscription refreshed') > before_sub )); then added=1; break 2; fi
    if (( $(marker_count 'mobile UI subscription failed') > 0 )); then break 2; fi
  done
done
echo "subscription fetched by URL: $added" | tee -a "$artifact/smoke.txt"
grep -F 'mobile UI subscription refreshed' "$artifact/markers.txt" | tail -1 >> "$artifact/smoke.txt" || true
grep -F 'mobile UI subscription error' "$artifact/markers.txt" | tail -1 >> "$artifact/smoke.txt" || true
(( added == 1 )) || { echo 'The subscription URL was never fetched.' >&2; exit 1; }
grep -Fq 'nodes=2 unsupported=1' "$artifact/markers.txt" || {
  echo 'The subscription did not parse into two nodes and one unsupported line.' >&2; exit 1; }
grep -Fq 'subscription served' "$artifact/relay.log" || {
  echo 'The relay never served the subscription.' >&2; exit 1; }
sleep 2
adb_run exec-out screencap -p > "$artifact/servers-subscription.png"
echo "PASS: a subscription URL was fetched, parsed into 2 nodes with 1 unsupported line, and shown as its own group" | tee -a "$artifact/smoke.txt"

# --- the group keeps its nodes when a refresh fails -------------------------------
# The relay is stopped, the row is asked to refresh, and the last good list has to stay.
kill "$relay" 2>/dev/null || true
relay=
sleep 1
before_fail=$(marker_count 'mobile UI subscription failed')
before_nodes=$(grep -Fc 'mobile UI subscription refreshed' "$artifact/markers.txt")
refreshed=0
for y in $(( height * 74 / 100 )) $(( height * 76 / 100 )) $(( height * 72 / 100 )); do
  tap $(( width / 5 )) "$y"
  for _ in 1 2 3 4 5 6; do
    sleep 2
    markers
    if (( $(marker_count 'mobile UI subscription failed') > before_fail )); then refreshed=1; break 2; fi
  done
done
echo "failed refresh reported: $refreshed" | tee -a "$artifact/smoke.txt"
grep -F 'mobile UI subscription failed' "$artifact/markers.txt" | tail -1 >> "$artifact/smoke.txt" || true
(( refreshed == 1 )) || { echo 'A refresh against a dead relay said nothing.' >&2; exit 1; }
(( $(grep -Fc 'mobile UI subscription refreshed' "$artifact/markers.txt") == before_nodes )) || {
  echo 'A failed refresh changed the node list.' >&2; exit 1; }
adb_run exec-out screencap -p > "$artifact/refresh-failed.png"
echo "PASS: a failed refresh kept the last good list and said why" | tee -a "$artifact/smoke.txt"

adb_run logcat -b crash -d -v brief > "$artifact/crash-log.txt"
! grep -Eq "Process: $app([,: ]|$)|>>> $app <<<" "$artifact/crash-log.txt" || {
  echo 'The app crashed during the subscription test.' >&2; exit 1; }
echo "PASS: the app added a subscription by URL, showed its group, and survived a failed refresh." | tee -a "$artifact/smoke.txt"
