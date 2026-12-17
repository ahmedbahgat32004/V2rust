#!/usr/bin/env bash
# The OS-integration gate: Android's own always-on VPN and Block-connections-without-VPN
# switches. No app can set them, so what the app owes the owner is a plain statement of
# where they stand, an honest line about what lockdown costs, and a way into the screen
# that holds them. This gate proves that statement is real: it comes from the running
# service, it is read again when the screen comes back, it can be put away for a week,
# and it returns when the week is up.
set -euo pipefail
apk=${1:?Pass the x86_64 APK built with the net-ci feature}
artifact=${2:-evidence-integration}
mkdir -p "$artifact"
app=com.v2rust.client
entry="$app/com.v2rust.client.ConnectedActivity"
export ANDROID_SERIAL=${ANDROID_SERIAL:-emulator-5554}
adb_run() { timeout 60 adb "$@"; }
tap() {
  local out rc=0
  out=$(adb_run shell input tap "$1" "$2" 2>&1) || rc=$?
  printf 'tap %s %s rc=%s %s\n' "$1" "$2" "$rc" "$(printf '%s' "$out" | tr -d '\r' | head -c 120)" \
    >> "$artifact/taps.txt"
}
hook() {
  local rc=0
  adb_run shell "printf '%s\n' '$1' > /data/data/$app/files/v2rust-hook.tmp && mv /data/data/$app/files/v2rust-hook.tmp /data/data/$app/files/v2rust-hook" >> "$artifact/hook-log.txt" 2>&1 || rc=$?
  if (( rc != 0 )); then
    # adbd can come back without root between gates, and then the app's own directory is
    # not writable. Take it again and retry once; net-ci79 and net-ci81 both failed a leg
    # this way and the run blamed the app for a request that was never delivered.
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

# The banner needs a running VpnService to read anything, so the gate connects once. The
# relay is what the net-ci build's seeded server points at: without it the connect stage
# that checks the server is reachable would fail for a reason that is not this block.
python3 ci/vless-relay.py --port 8443 --dns-port 5353 --http-port 8081 > "$artifact/relay.log" 2>&1 &
relay=$!
sleep 2
grep -Fq "relay listening on 8443" "$artifact/relay.log"

adb_run root >> "$artifact/hook-log.txt" 2>&1 || true
adb_run wait-for-device > /dev/null 2>&1 || true
rooted=0
for _ in $(seq 1 30); do
  if [[ $(adb_run shell id -u 2>/dev/null | tr -d '\r') == 0 ]]; then rooted=1; break; fi
  sleep 2
done
echo "root shell ready: $rooted" >> "$artifact/hook-log.txt"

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
read -r width height < <(adb_run shell wm size | tr -d '\r' | sed 's/.*: //' | awk -Fx '{print $1, $2}')
echo "screen: ${width}x${height}" >> "$artifact/smoke.txt"
pid=$(adb_run shell pidof "$app" | tr -d '\r')
echo "pid: $pid" >> "$artifact/smoke.txt"

# --- the statement has to come from the running service --------------------------
# Nothing can be read until a VpnService has run in this process, so the gate connects
# first: after that the banner speaks in certainties rather than saying it does not know.
before=$(marker_count 'mobile UI state connected')
hook tunnel:connect
connected=0
for _ in $(seq 1 45); do
  sleep 2
  markers
  if (( $(marker_count 'mobile UI state connected') > before )); then connected=1; break; fi
done
(( connected == 1 )) || { echo 'The tunnel never connected, so nothing could be read.' >&2; exit 1; }
known=0
for _ in $(seq 1 10); do
  sleep 1
  markers
  if grep -Eq 'mobile UI guard state ([4567])$' "$artifact/markers.txt"; then known=1; break; fi
done
(( known == 1 )) || { echo 'The always-on state was never read from the running service.' >&2; exit 1; }
grep -E 'mobile UI guard state' "$artifact/markers.txt" | tail -1 | tee -a "$artifact/smoke.txt"
echo "PASS: the always-on and lockdown state was read from the running VPN service" | tee -a "$artifact/smoke.txt"

# --- the banner, on the screen it belongs to --------------------------------------
# This gate owns the banner, so it starts from a known state: the network gate runs first on
# the same install and puts the banner away so its own coordinate taps cannot land on it,
# and that dismissal is stored for seven days. Moving the dismissal back eight days is the
# app's own way of making the banner due again, and the dismissal leg below then proves the
# whole cycle from a banner that is up.
( hook guard:dismiss-old ) || true
sleep 2
hook screen:settings
shown=0
for _ in $(seq 1 10); do
  sleep 1
  markers
  if grep -Fq 'mobile UI guard banner shown' "$artifact/markers.txt"; then shown=1; break; fi
done
(( shown == 1 )) || { echo 'The always-on banner never appeared in Settings.' >&2; exit 1; }
adb_run exec-out screencap -p > "$artifact/banner.png"
echo "PASS: Settings shows the always-on banner while the two switches are off" | tee -a "$artifact/smoke.txt"

# --- the way in: the same call the button makes -----------------------------------
# The hook drives the identical path a tap on the button takes, so this proves the call;
# the tap below is the secondary check that the button is where a person would press.
hook guard:open
attempted=0
for _ in $(seq 1 10); do
  sleep 1
  markers
  if grep -Fq 'mobile UI guard open settings' "$artifact/markers.txt"; then attempted=1; break; fi
done
(( attempted == 1 )) || { echo 'The app never asked for the system VPN screen.' >&2; exit 1; }
# The evidence is the system's own record that it accepted the intent, not a guess at the
# window name: on this image the VPN screen is hosted inside SubSettings, so looking for a
# window called VpnSettingsActivity found nothing even while the screen was open.
vpn_intents() {
  local count
  adb_run logcat -d -v brief -s ActivityTaskManager > "$artifact/activity-manager.txt" 2>&1 || true
  count=$(grep -cF 'act=android.settings.VPN_SETTINGS' "$artifact/activity-manager.txt" 2>/dev/null) || count=0
  echo "${count:-0}"
}
opened=0
for _ in $(seq 1 10); do
  sleep 1
  if (( $(vpn_intents) > 0 )); then opened=1; break; fi
done
(( opened == 1 )) || { echo 'The system never received a request for its VPN settings screen.' >&2; exit 1; }
adb_run shell dumpsys window > "$artifact/window.txt" 2>&1 || true
adb_run exec-out screencap -p > "$artifact/system-vpn-settings.png"
echo "PASS: the banner's action opens Android's own VPN settings screen" | tee -a "$artifact/smoke.txt"
# Secondary: press the button itself. A miss is recorded, not fatal, because the call is
# already proven above and a coordinate is not the feature.
before_taps=$(vpn_intents)
for y in 560 600 640 520 680; do
  tap $(( width / 2 - 220 )) "$y"
  sleep 2
  if (( $(vpn_intents) > before_taps )); then
    echo "PASS: pressing the banner's button opened the system VPN screen (y=$y)" | tee -a "$artifact/smoke.txt"
    break
  fi
done

# --- back in the app, the state is read again ------------------------------------
# Android's VPN screen was opened from this app, so it sits on top of this app's own task:
# bringing the task to the front raises that screen again, not the app. The way back is
# Back, which is also what a person presses, and coming back to the app is the moment the
# two switches can be read again. The marker is the app's own record that it did.
markers
before_resume=$(marker_count 'guard re-read on resume')
reread=0
presses=0
for _ in $(seq 1 4); do
  adb_run shell input keyevent 4 >> "$artifact/relaunch.txt" 2>&1 || true
  presses=$(( presses + 1 ))
  sleep 2
  markers
  if (( $(marker_count 'guard re-read on resume') > before_resume )); then reread=1; break; fi
done
echo "back presses to reach the app: $presses" >> "$artifact/smoke.txt"
(( reread == 1 )) || { echo 'The state was not read again when the screen came back.' >&2; exit 1; }
echo "PASS: the state is read again when the screen comes back" | tee -a "$artifact/smoke.txt"

# --- putting it away for a week, and it coming back ------------------------------
hook screen:settings
sleep 2
hidden_before=$(marker_count 'mobile UI guard banner hidden')
hook guard:dismiss
dismissed=0
for _ in $(seq 1 10); do
  sleep 1
  markers
  if (( $(marker_count 'mobile UI guard banner hidden') > hidden_before )); then dismissed=1; break; fi
done
(( dismissed == 1 )) || { echo 'The banner did not go away when it was dismissed.' >&2; exit 1; }
adb_run exec-out screencap -p > "$artifact/banner-dismissed.png"
echo "PASS: the banner can be put away" | tee -a "$artifact/smoke.txt"

# A restart must not bring it back inside the week.
adb_run shell am force-stop "$app"
sleep 2
adb_run shell am start -S -n "$entry" > /dev/null 2>&1
sleep 6
# The restart was the gate's own doing, so the process it produced is the one the rest of
# the run is about. Comparing against the first PID called a deliberate restart a crash.
pid=$(adb_run shell pidof "$app" | tr -d '\r')
[[ -n $pid ]] || { echo 'The app did not come back after the restart.' >&2; exit 1; }
shown_before_restart=$(marker_count 'mobile UI guard banner shown')
hook screen:settings
sleep 4
markers
(( $(marker_count 'mobile UI guard banner shown') == shown_before_restart )) || {
  echo 'The banner came back before its week was up.' >&2; exit 1; }
echo "PASS: it stays away across a restart inside the seven days" | tee -a "$artifact/smoke.txt"

# And it returns once the week is up. The gate cannot wait seven days, so it moves the
# dismissal back instead, which is the same arithmetic the screen does.
hook guard:dismiss-old
back=0
for _ in $(seq 1 10); do
  sleep 1
  markers
  if (( $(marker_count 'mobile UI guard banner shown') > shown_before_restart )); then back=1; break; fi
done
(( back == 1 )) || { echo 'The banner did not return after its week was up.' >&2; exit 1; }
adb_run exec-out screencap -p > "$artifact/banner-returned.png"
echo "PASS: the banner returns after seven days" | tee -a "$artifact/smoke.txt"

# --- the app is still the app ------------------------------------------------------
adb_run logcat -d -v brief -s ActivityTaskManager > "$artifact/activity-manager.txt" 2>&1 || true
adb_run logcat -d -v brief | grep -E 'ANR in |not responding' > "$artifact/anr.txt" 2>&1 || true
! grep -q 'ANR in ' "$artifact/anr.txt" || { echo 'The app stopped answering while the test ran.' >&2; exit 1; }
[[ $(adb_run shell pidof "$app" | tr -d '\r') == "$pid" ]]
echo "PASS: the always-on banner states what Android says, offers the way in, and can be put away and comes back (PID $pid)." | tee -a "$artifact/smoke.txt"
