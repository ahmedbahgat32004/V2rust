#!/usr/bin/env bash
# Checks the generated config without an emulator: the share-link cases a build
# cannot catch, above all the TLS server name for a Cloudflare-fronted host.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
jar="$work/json.jar"
# Maven Central rate-limits CI runners now and then; the Google mirror of the same
# artifact is tried first, and every mirror is retried before the step fails.
for mirror in \
  maven-central.storage-download.googleapis.com/maven2 \
  repo1.maven.org/maven2 \
  repo.maven.apache.org/maven2; do
  for attempt in 1 2 3; do
    if curl -sSfL --retry 2 --retry-delay 2 --max-time 60 -o "$jar" \
      "https://$mirror/org/json/json/20240303/json-20240303.jar"; then
      break 2
    fi
    echo "org.json from $mirror failed (attempt $attempt)" >&2
    sleep $(( attempt * 4 ))
  done
done
echo '3cf6cd6892e32e2b4c1c39e0f52f5248a2f5b37646fdfbb79a66b46b618414ed  '"$jar" | sha256sum -c -
mkdir -p "$work/classes"
javac -classpath "$jar" -d "$work/classes" \
  "$root/app/src/com/v2rust/client/Config.java" \
  "$root/app/src/com/v2rust/client/Builder.java" \
  "$root/tests/ConfigTest.java"
java -cp "$work/classes:$jar" ConfigTest
java -cp "$work/classes:$jar" ConfigTest --emit "$work"

# The core's own checker, at the version the app embeds: a field the core does not
# know is rejected here instead of on a phone.
core=1.14.8
curl -sSfL --retry 2 --max-time 120 -o "$work/sing-box.tgz" \
  "https://github.com/SagerNet/sing-box/releases/download/v$core/sing-box-$core-linux-amd64.tar.gz"
tar xzf "$work/sing-box.tgz" -C "$work"
for config in builder log; do
  "$work/sing-box-$core-linux-amd64/sing-box" check -c "$work/$config.json"
done
echo 'PASS: the core accepts the config the app builds, with and without its log block'
