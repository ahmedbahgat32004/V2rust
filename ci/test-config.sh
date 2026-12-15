#!/usr/bin/env bash
# Checks the generated config without an emulator: the share-link cases that a
# build cannot catch, above all the TLS server name for a Cloudflare-fronted host.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
jar="$work/json.jar"
# Maven Central rate-limits now and then; try the mirrors before giving up.
for mirror in repo1.maven.org repo.maven.apache.org; do
  for attempt in 1 2 3; do
    if curl -sSfL --retry 3 --retry-delay 2 --max-time 60 -o "$jar" \
      "https://$mirror/maven2/org/json/json/20240303/json-20240303.jar"; then
      break 2
    fi
    echo "org.json from $mirror failed (attempt $attempt), retrying" >&2
    sleep $(( attempt * 3 ))
  done
done
echo '3cf6cd6892e32e2b4c1c39e0f52f5248a2f5b37646fdfbb79a66b46b618414ed  '"$jar" | sha256sum -c -
mkdir -p "$work/classes"
javac --release 8 -classpath "$jar" -d "$work/classes" \
  "$root/app/src/com/v2rust/client/Config.java" \
  "$root/app/src/com/v2rust/client/Builder.java" \
  "$root/tests/ConfigTest.java"
java -cp "$work/classes:$jar" ConfigTest
