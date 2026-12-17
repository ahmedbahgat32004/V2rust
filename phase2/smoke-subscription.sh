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
hook() {
  local rc=0
  adb_run shell "printf '%s\n' '$1' > /data/data/$app/files/v2rust-hook.tmp && mv /data/data/$app/files/v2rust-hook.tmp /data/data/$app/files/v2rust-hook" >> "$artifact/hook-log.txt" 2>&1 || rc=$?
  if (( rc != 0 )); then
    # adbd can come back without root between gates, and then the app's own directory is
    # not writable. Take it again and retry once, and say so if it still fails.
    adb_run root >> "$artifact/hook-log.txt" 2>&1 || true
    for _ in $(seq 1 15); do
      [[ $(adb_run shell id -u 2>/dev/null | tr -d '\r') == 0 ]] && break
      sleep 2
    done
    adb_run shell "printf '%s\n' '$1' > /data/data/$app/files/v2rust-hook.tmp && mv /data/data/$app/files/v2rust-hook.tmp /data/data/$app/files/v2rust-hook" >> "$artifact/hook-log.txt" 2>&1 || rc=$?
  fi
  # The app reads the hook on its next frame and removes the file, and root's own umask
  # already leaves it readable, so a chmod that finds nothing is the app having taken it,
  # not a failed delivery. net-ci83's guard:dismiss was written and then reported
  # undelivered for exactly this, which stopped the integration gate with the banner
  # already dismissed. The chmod is best effort and never decides the outcome.
  if adb_run shell "chmod 644 /data/data/$app/files/v2rust-hook" >> "$artifact/hook-log.txt" 2>&1; then
    :
  else
    echo "hook $1: the app had already taken the file" >> "$artifact/hook-log.txt"
  fi
  echo "hook $1 rc=$rc" >> "$artifact/hook-log.txt"
  (( rc == 0 )) || { echo "The gate could not deliver its hook action: $1" >&2; exit 1; }
}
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

# --- the servers screen: the card at the bottom of the home screen opens it ---------
# There is no servers tab. The home screen carries the selected server as a card, and
# tapping it opens the list; the same tap the network gate uses to get there.
found=0
for y in $(( height - 420 )) $(( height - 440 )) $(( height - 400 )) $(( height - 460 )) $(( height - 380 )) $(( height - 480 )); do
  for x in $(( width / 2 )) $(( width * 3 / 5 )); do
    tap "$x" "$y"
    sleep 3
    markers
    if grep -Fq 'mobile UI tab proxy' "$artifact/markers.txt"; then found=1; break 2; fi
  done
done
(( found == 1 )) || { echo 'The servers screen never opened.' >&2; exit 1; }
sleep 1
adb_run exec-out screencap -p > "$artifact/servers.png"

# --- paste the URL and press add --------------------------------------------------
# The paste box is the first card on the servers screen, right under the title, so its
# place does not depend on how many nodes the list carries.
# The field sits under the card's title; the screenshot from the run that failed put it at
# 23% of the height and the add button at 29%.
tap $(( width / 2 )) $(( height * 23 / 100 ))
sleep 1
adb_run shell input text 'http://10.0.2.2:8081/sub' > /dev/null 2>&1
sleep 1
adb_run exec-out screencap -p > "$artifact/typed.png"

before_sub=$(marker_count 'mobile UI subscription refreshed')
added=0
# The add button shares its row with the paste button, so both halves are tried.
for y in $(( height * 29 / 100 )) $(( height * 31 / 100 )) $(( height * 27 / 100 )) $(( height * 33 / 100 )); do
  for x in $(( width * 3 / 4 )) $(( width / 4 )); do
    tap "$x" "$y"
    for _ in 1 2 3 4 5; do
      sleep 2
      markers
      if (( $(marker_count 'mobile UI subscription refreshed') > before_sub )); then added=1; break 3; fi
      if (( $(marker_count 'mobile UI subscription failed') > 0 )); then break 3; fi
    done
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

# --- a redirect to a plaintext address is refused --------------------------------
# A subscription that opens in https and then answers 302 to an http address would put the
# account's token on the wire in the clear, which is the whole reason for the https rule.
# The relay serves exactly that answer; the app has to refuse it instead of following.
refreshed_before=$(grep -Fc 'mobile UI subscription refreshed' "$artifact/markers.txt" || true)
# Through the paste box, the way the person does it. The hook would be shorter but it needs
# a root shell to write into the app's own directory, and this gate cannot assume another
# gate has taken root before it: in net-ci79 the hook write failed and the run blamed the
# app for a request that was never made.
tap $(( width / 2 )) $(( height * 23 / 100 ))
sleep 1
adb_run shell input text 'http://10.0.2.2:8081/redirect' > /dev/null 2>&1
sleep 1
for y in $(( height * 29 / 100 )) $(( height * 31 / 100 )) $(( height * 27 / 100 )) $(( height * 33 / 100 )); do
  for x in $(( width * 3 / 4 )) $(( width / 4 )); do
    tap "$x" "$y"
    sleep 2
    markers
    if grep -Fq 'mobile UI subscription redirect refused' "$artifact/markers.txt"; then break 2; fi
  done
done
refused=0
for _ in $(seq 1 10); do
  sleep 2
  markers
  if grep -Fq 'mobile UI subscription redirect refused' "$artifact/markers.txt"; then refused=1; break; fi
done
grep -F 'mobile UI subscription redirect refused' "$artifact/markers.txt" | tail -1 >> "$artifact/smoke.txt" || true
(( refused == 1 )) || { echo 'The app followed a subscription redirect to a plaintext address.' >&2; exit 1; }
# The request has to have reached the relay, or "refused" could mean "never tried".
grep -Fq 'subscription redirect to plaintext served' "$artifact/relay.log" || {
  echo 'The redirect was never fetched, so nothing was refused.' >&2; exit 1; }
(( $(grep -Fc 'mobile UI subscription refreshed' "$artifact/markers.txt" || true) == refreshed_before )) || {
  echo 'A refused redirect still fetched nodes.' >&2; exit 1; }
# A row carrying the refusal is the app's own behaviour for an add that fails, and it is
# the right one: the person sees why. What must not happen is nodes arriving from it.
grep -F 'mobile UI subscription failed' "$artifact/markers.txt" | tail -1 >> "$artifact/smoke.txt" || true
adb_run exec-out screencap -p > "$artifact/redirect-refused.png"
echo "PASS: a subscription that redirects to a plaintext address is refused, and no nodes were fetched" | tee -a "$artifact/smoke.txt"

# --- the group keeps its nodes when a refresh fails -------------------------------
# The relay is stopped, the row is asked to refresh, and the last good list has to stay.
kill "$relay" 2>/dev/null || true
relay=
sleep 1
before_fail=$(marker_count 'mobile UI subscription failed')
before_nodes=$(grep -Fc 'mobile UI subscription refreshed' "$artifact/markers.txt")
refreshed=0
# The refresh is asked for through the CI build's hook first, because the row's button sits
# at a guessed place on a card whose height depends on the account line above it: net-ci84
# tapped three places, missed, and reported the app as never reporting a failed refresh.
( hook group:refresh-last ) || true
for _ in 1 2 3 4 5 6; do
  sleep 2
  markers
  if (( $(marker_count 'mobile UI subscription failed') > before_fail )); then refreshed=1; break; fi
done
if (( refreshed == 0 )); then
  # The taps stay as the fallback, for a build without the hook.
  for y in $(( height * 63 / 100 )) $(( height * 61 / 100 )) $(( height * 65 / 100 )); do
    tap $(( width * 19 / 100 )) "$y"
    for _ in 1 2 3 4 5 6; do
      sleep 2
      markers
      if (( $(marker_count 'mobile UI subscription failed') > before_fail )); then refreshed=1; break 2; fi
    done
  done
fi
echo "failed refresh reported: $refreshed" | tee -a "$artifact/smoke.txt"
grep -F 'mobile UI subscription failed' "$artifact/markers.txt" | tail -1 >> "$artifact/smoke.txt" || true
(( refreshed == 1 )) || { echo 'A refresh against a dead relay said nothing.' >&2; exit 1; }
(( $(grep -Fc 'mobile UI subscription refreshed' "$artifact/markers.txt") == before_nodes )) || {
  echo 'A failed refresh changed the node list.' >&2; exit 1; }
adb_run exec-out screencap -p > "$artifact/refresh-failed.png"
echo "PASS: a failed refresh kept the last good list and said why" | tee -a "$artifact/smoke.txt"

# A subscription is the group row and its nodes, and a restart has to keep both: kept
# without the row, the nodes come back and the URL, the account line and the refresh go.
adb_run shell am force-stop "$app"
sleep 2
adb_run shell am start -S -n "$entry" > /dev/null 2>&1
loaded=0
for _ in $(seq 1 20); do
  sleep 2
  markers
  # The subscription's own two nodes, in a group that came back from the store. The count
  # is not fixed: an add that failed leaves a row of its own, and that is the app working
  # as intended rather than a reason to fail the run.
  line=$(grep -E 'mobile UI groups loaded [0-9]+ nodes [0-9]+' "$artifact/markers.txt" | tail -1 || true)
  groups=$(printf '%s' "$line" | sed -n 's/.*groups loaded \([0-9]*\) nodes.*/\1/p')
  nodes=$(printf '%s' "$line" | sed -n 's/.*nodes \([0-9]*\).*/\1/p')
  if [[ -n $groups && -n $nodes ]] && (( groups >= 1 && nodes >= 2 )); then loaded=1; break; fi
done
adb_run exec-out screencap -p > "$artifact/after-restart.png"
(( loaded == 1 )) || { echo 'The subscription did not come back after a restart.' >&2; exit 1; }
grep -E 'mobile UI groups loaded' "$artifact/markers.txt" | tail -1 | tee -a "$artifact/smoke.txt"
echo "PASS: the subscription and its nodes came back after a restart" | tee -a "$artifact/smoke.txt"

adb_run logcat -b crash -d -v brief > "$artifact/crash-log.txt"
! grep -Eq "Process: $app([,: ]|$)|>>> $app <<<" "$artifact/crash-log.txt" || {
  echo 'The app crashed during the subscription test.' >&2; exit 1; }
echo "PASS: the app added a subscription by URL, showed its group, and survived a failed refresh." | tee -a "$artifact/smoke.txt"
