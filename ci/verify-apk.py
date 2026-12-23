#!/usr/bin/env python3
"""Checks that the APK about to be published is the app we think it is.

It describes the artifact that actually ships: the Rust UI activity, the VPN service,
both native libraries for one ABI, the permission set, the debuggable and backup flags,
and the certificate that signs it. Any surprise is a build failure, not a warning.

    ci/verify-apk.py --apk build/v2rust-arm64.apk --build-tools "$ANDROID_HOME/build-tools/34.0.0"
"""
import argparse
import os
import pathlib
import re
import struct
import subprocess
import sys
import tempfile
import zipfile

# The certificate of the app's own key. Rotating the key means changing this line in the
# same commit, on purpose, with the release notes that say so.
EXPECTED_CERT_SHA256 = '81bba93a414901635409adcf50b26dd6fbe36cea15ec92ceae01495a0230c958'
THROWAWAY_CERT_CN = 'v2rust CI'

# Nothing else may be declared. A new permission is a decision, so it fails here until
# it is added on purpose.
ALLOWED_PERMISSIONS = {
    'android.permission.INTERNET',
    'android.permission.ACCESS_NETWORK_STATE',
    'android.permission.FOREGROUND_SERVICE',
    'android.permission.FOREGROUND_SERVICE_SPECIAL_USE',
    'android.permission.POST_NOTIFICATIONS',
}

NATIVE_LIBRARIES = {'libbox.so', 'libv2rust_ui.so'}

# The APK redistributes a GPL-3 sing-box binary, so the licence, the notice and the
# source offer have to be inside it. The 0.1.6 APK had 22 entries and none of these,
# which is why this list is a gate and not a note.
REQUIRED_ASSETS = (
    'NOTICE.txt',
    'LICENSE-singbox.txt',
    'LICENSE-GPL-3.0.txt',
    'SOURCE-OFFER.txt',
)
MACHINES = {'arm64-v8a': 183, 'x86_64': 62}


def fail(message):
    print(f'FAIL: {message}', file=sys.stderr)
    raise SystemExit(1)


def check_licences(apk, expect_core=None):
    """The APK carries the licences of what it redistributes, and says which core it is.

    Called from main() on every build, and on its own by --licences-only so a test
    can hand it an APK built to be wrong and watch it fail by name.
    """
    with zipfile.ZipFile(apk) as archive:
        names = set(archive.namelist())
        missing = [f'assets/{n}' for n in REQUIRED_ASSETS if f'assets/{n}' not in names]
        if missing:
            fail(f'the APK carries no licence for what it redistributes: missing {missing}')
        build = archive.read('assets/BUILD.txt').decode('utf-8', 'replace') \
            if 'assets/BUILD.txt' in names else ''
    if not build:
        fail('assets/BUILD.txt is missing, so the APK does not say which core it carries')
    fields = {}
    for line in build.splitlines():
        if '=' in line:
            key, _, value = line.partition('=')
            fields[key.strip()] = value.strip()
    if not fields.get('core.version'):
        fail('BUILD.txt carries no core.version')
    if not fields.get('core.digest') or fields['core.digest'] == 'unknown':
        fail('BUILD.txt carries no core.digest: the APK does not say which core binary it ships')
    if expect_core and fields['core.version'] != expect_core:
        fail(f"the APK ships core {fields['core.version']}, the Windows package ships {expect_core}")
    print(f"licences: {', '.join(REQUIRED_ASSETS)}; core {fields['core.version']} {fields['core.digest']}")


def tool(build_tools, name):
    path = pathlib.Path(build_tools) / name
    if not path.is_file():
        fail(f'{name} is missing from {build_tools}')
    return str(path)


def dump_classes(dexdump, apk, workdir):
    """Every class in the dex, with its superclass."""
    classes = {}
    with zipfile.ZipFile(apk) as archive:
        names = [n for n in archive.namelist() if re.fullmatch(r'classes\d*\.dex', n)]
        if not names:
            fail('the APK has no dex')
        for name in names:
            path = pathlib.Path(workdir) / name
            path.write_bytes(archive.read(name))
            dump = subprocess.check_output([dexdump, str(path)], text=True)
            for block in dump.split('Class #')[1:]:
                descriptor = re.search(r"Class descriptor\s*:\s*'([^']+)'", block)
                superclass = re.search(r"Superclass\s*:\s*'([^']+)'", block)
                if descriptor:
                    classes[descriptor.group(1)] = superclass.group(1) if superclass else None
    return classes


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--apk', required=True)
    parser.add_argument('--abi', default='arm64-v8a')
    parser.add_argument('--build-tools')
    parser.add_argument('--expect-cert', default=os.environ.get('EXPECTED_CERT_SHA256', EXPECTED_CERT_SHA256))
    # The core version Windows ships. One core, one version: a mismatch is a failure.
    parser.add_argument('--expect-core', default=os.environ.get('EXPECT_CORE_VERSION'))
    # Run only the licence and core checks: what the gate's own test drives.
    parser.add_argument('--licences-only', action='store_true')
    args = parser.parse_args()

    if args.licences_only:
        check_licences(args.apk, args.expect_core)
        return
    if not args.build_tools:
        fail('--build-tools is required for a full check')
    check_licences(args.apk, args.expect_core)

    aapt2 = tool(args.build_tools, 'aapt2')
    apksigner = tool(args.build_tools, 'apksigner')
    dexdump = tool(args.build_tools, 'dexdump')

    if not pathlib.Path(args.apk).is_file():
        fail(f'{args.apk} does not exist')

    with tempfile.TemporaryDirectory() as workdir:
        classes = dump_classes(dexdump, args.apk, workdir)

    activity = 'Lcom/v2rust/client/ConnectedActivity;'
    service = 'Lcom/v2rust/client/MobileVpn;'
    # The activity is the Rust UI: it reaches NativeActivity through MobileActivity, which
    # is where the activity-side platform calls live. Walk the chain instead of demanding
    # the direct parent, so the check says what it means and does not fail a correct APK.
    parent = classes.get(activity)
    chain = [activity]
    while parent and parent != 'Ljava/lang/Object;' and len(chain) < 8:
        chain.append(parent)
        parent = classes.get(parent)
    if 'Landroid/app/NativeActivity;' not in chain:
        fail(f'{activity} does not reach NativeActivity: {" -> ".join(chain)}')
    if classes.get(service) != 'Landroid/net/VpnService;':
        fail(f'{service} must extend android.net.VpnService, found {classes.get(service)}')

    badging = subprocess.check_output([aapt2, 'dump', 'badging', args.apk], text=True)
    if "launchable-activity: name='com.v2rust.client.ConnectedActivity'" not in badging:
        fail('the launcher activity is not ConnectedActivity')
    if 'application-debuggable' in badging:
        fail('the APK is debuggable')
    if "application-label:'v2rust'" not in badging:
        fail('the app label is not v2rust')
    if 'application-icon-480' not in badging:
        fail('the APK carries no launcher icon')

    permissions = set(re.findall(r"uses-permission: name='([^']+)'", badging))
    unexpected = permissions - ALLOWED_PERMISSIONS
    missing = ALLOWED_PERMISSIONS - permissions
    if unexpected:
        fail(f'permissions outside the allowlist: {sorted(unexpected)}')
    if missing:
        fail(f'permissions missing from the manifest: {sorted(missing)}')

    manifest = subprocess.check_output(
        [aapt2, 'dump', 'xmltree', '--file', 'AndroidManifest.xml', args.apk], text=True)
    # aapt2 prints a boolean as `=false`, and older builds print `(type 0x12)0x0`: both
    # mean the same thing, and this check has to read whichever one it is given.
    if not re.search(r'allowBackup\(0x[0-9a-f]+\)=(false|\(type 0x12\)0x0)', manifest):
        fail('allowBackup is not false')
    # A VPN is a foreground service, and from targetSdk 34 the system refuses a foreground
    # start that names no type. The type has to be in the shipped manifest, not only in the
    # source one, so it is read here from the APK itself.
    if not re.search(r'foregroundServiceType\(0x[0-9a-f]+\)=0x40000000', manifest):
        fail('MobileVpn does not declare foregroundServiceType specialUse')
    # The gate's build allows cleartext so it can fetch from the relay on the host. A
    # shipped app never does: a subscription URL that is plain http would be readable by
    # anyone on the network.
    if 'usesCleartextTraffic' in manifest:
        fail('the shipped APK allows cleartext traffic')
    if 'PROPERTY_SPECIAL_USE_FGS_SUBTYPE' not in manifest:
        fail('MobileVpn does not declare the specialUse subtype property')

    # The CI gates drive the app through a test hook that build.sh removes from a release
    # build. Absence of the flag is not the check: the strings and the method that handle
    # it must not be in the shipped dex at all.
    with zipfile.ZipFile(args.apk) as archive:
        dex = b''.join(
            archive.read(name) for name in archive.namelist() if name.endswith('.dex'))
    for needle in (b'v2rust.screen', b'v2rust.probe', b'takeTestAction', b'readTestAction'):
        if needle in dex:
            fail(f'the shipped APK carries the CI test hook ({needle.decode()})')

    with zipfile.ZipFile(args.apk) as archive:
        native = sorted(n for n in archive.namelist() if n.startswith('lib/') and n.endswith('.so'))
    expected = sorted(f'lib/{args.abi}/{name}' for name in NATIVE_LIBRARIES)
    if native != expected:
        fail(f'native libraries are {native}, expected {expected}')
    with zipfile.ZipFile(args.apk) as archive:
        for name in expected:
            body = archive.read(name)
            header = body[:20]
            machine = struct.unpack_from('<H', header, 18)[0]
            if header[:6] != b'\x7fELF\x02\x01' or machine != MACHINES[args.abi]:
                fail(f'{name} is not a 64-bit {args.abi} library')
            # The gate's file hook is compiled out of a release build; the name it polls
            # must not survive into the shipped library either.
            if b'v2rust-hook' in body:
                fail(f'{name} carries the CI gate hook (v2rust-hook)')
            # A subscription URL is a token, so a shipped build refuses plain http
            # outright; the emulator-host exception exists only in a gate build.
            if b'http://10.0.2.2:' in body:
                fail(f'{name} carries the gate-only plain-http subscription exception')
        if 'assets/BUILD.txt' not in archive.namelist():
            fail('assets/BUILD.txt is missing')

    # A signature that does not verify is a refusal, not a traceback: apksigner exits
    # non-zero on a tampered or unsigned APK, and a verifier that crashes has told the
    # reader nothing about why the file was rejected.
    def apksigner_verify(*extra):
        try:
            return subprocess.check_output(
                [apksigner, 'verify', *extra, args.apk], text=True, stderr=subprocess.STDOUT)
        except subprocess.CalledProcessError as failed:
            fail(f'the signature does not verify: {failed.output.strip().splitlines()[-1:]}')

    certs = apksigner_verify('--print-certs')
    digest = re.search(r'Signer #1 certificate SHA-256 digest: ([0-9a-f]+)', certs)
    if not digest:
        fail('no signing certificate in the APK')
    if digest.group(1) != args.expect_cert:
        fail(f'signed by {digest.group(1)}, expected {args.expect_cert}')
    if THROWAWAY_CERT_CN in certs:
        fail('signed with the throwaway CI key')
    # apksigner reports v1 as unused once the APK's minSdk is 24 or higher, even when the
    # JAR signature is there and valid, so the scheme table is asked twice: once for the
    # range where v1 counts, and once for the APK's own range, which is what a phone at
    # minSdk actually verifies. The success line names the schemes each check proved, so it
    # cannot claim a scheme the device does not use.
    old_range = apksigner_verify('--verbose', '--min-sdk-version', '21')
    for scheme in ('v1 scheme (JAR signing)', 'v2 scheme (APK Signature Scheme v2)'):
        if f'Verified using {scheme}: true' not in old_range:
            fail(f'not signed with {scheme}')
    own_range = apksigner_verify('--verbose')
    used = [
        name
        for name, label in (
            ('v1', 'v1 scheme (JAR signing)'),
            ('v2', 'v2 scheme (APK Signature Scheme v2)'),
            ('v3', 'v3 scheme (APK Signature Scheme v3)'),
        )
        if f'Verified using {label}: true' in own_range
    ]
    if 'v2' not in used:
        fail('the APK does not verify with v2 at its own minSdk')

    print(f'PASS: {args.apk} is the shipped app: {len(classes)} classes, {args.abi} only, '
          f'{len(permissions)} permissions, allowBackup false, signed by {args.expect_cert[:16]}… '
          f'with {" and ".join(used)} at its own minSdk (v1 also verifies over the 21+ range)')


if __name__ == '__main__':
    main()
