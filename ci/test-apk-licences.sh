#!/usr/bin/env bash
# The licence gate is only worth having if it fails when the APK is wrong, so this
# builds four APKs on purpose - one complete, three broken in a named way - and
# requires ci/verify-apk.py to pass the first and fail the other three by name.
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
make_apk() {
  python3 - "$1" "$2" "$3" <<'PY'
import sys, zipfile
out, core_version, digest = sys.argv[1], sys.argv[2], sys.argv[3]
body = f'version=1.0\nversionCode=1\ncore.version={core_version}\ncore.commit=45705f2fd5aaece9b64ee55802b5ec04e658c6a0\ncore.go=go1.26.11\n'
if digest:
    body += f'core.digest={digest}\n'
with zipfile.ZipFile(out, 'w') as z:
    z.writestr('AndroidManifest.xml', b'\x00')
    z.writestr('assets/BUILD.txt', body)
    for name in ('NOTICE.txt', 'LICENSE-singbox.txt', 'LICENSE-GPL-3.0.txt', 'SOURCE-OFFER.txt'):
        if not (name == 'LICENSE-singbox.txt' and core_version == 'missing-licence'):
            z.writestr(f'assets/{name}', 'text\n')
PY
}
ok_digest=sha256:0000000000000000000000000000000000000000000000000000000000000000
make_apk "$work/good.apk" 1.14.9 "$ok_digest"
make_apk "$work/no-licence.apk" missing-licence "$ok_digest"
make_apk "$work/stale.apk" 1.14.8 "$ok_digest"
make_apk "$work/no-digest.apk" 1.14.9 ""

run() { python3 "$root/ci/verify-apk.py" --licences-only --apk "$1" --expect-core 1.14.9 2>&1; }

out=$(run "$work/good.apk") || { echo "FAIL: a complete APK was rejected: $out" >&2; exit 1; }
echo "ok: $out"

expect_fail() {
  local what=$1 apk=$2 want=$3
  if out=$(run "$apk"); then
    echo "FAIL: $what was accepted: $out" >&2
    exit 1
  fi
  case "$out" in
    *"$want"*) echo "ok: $what fails with '$want'" ;;
    *) echo "FAIL: $what failed for the wrong reason: $out" >&2; exit 1 ;;
  esac
}

expect_fail "an APK with no licence" "$work/no-licence.apk" "no licence for what it redistributes"
expect_fail "an APK on the old core" "$work/stale.apk" "the Windows package ships 1.14.9"
expect_fail "an APK that names no digest" "$work/no-digest.apk" "carries no core.digest"
echo "the licence gate fails by name in all three ways"
