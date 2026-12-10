#!/usr/bin/env python3
import pathlib
import re
import struct
import subprocess
import sys
import tempfile
import zipfile

_, dexdump, apk, abi = sys.argv
required = {
    'Lcom/v2rust/client/MainActivity;', 'Lcom/v2rust/client/CoreService;',
    'Lio/nekohasekai/libbox/Libbox;', 'Lio/nekohasekai/libbox/CommandServerHandler;',
    'Lio/nekohasekai/libbox/PlatformInterface;', 'Lgo/Seq;',
}
with zipfile.ZipFile(apk) as z, tempfile.TemporaryDirectory() as tmp:
    classes = set()
    for name in z.namelist():
        if re.fullmatch(r'classes\d*\.dex', name):
            p = pathlib.Path(tmp) / name
            p.write_bytes(z.read(name))
            dump = subprocess.check_output([dexdump, str(p)], text=True)
            classes.update(re.findall(r"Class descriptor\s*:\s*'([^']+)'", dump))
    missing = required - classes
    if missing:
        sys.exit('Missing DEX class definitions: ' + ', '.join(sorted(missing)))
    expected = [f'lib/{abi}/libbox.so']
    found = sorted(n for n in z.namelist() if n.startswith('lib/') and n.endswith('.so'))
    if expected != found:
        sys.exit(f'Unexpected native libraries: {found}; expected {expected}')
    with z.open(expected[0]) as lib:
        header = lib.read(20)
    if not (header[:6] == b'\x7fELF\x02\x01' and struct.unpack_from('<H', header, 18)[0] == {'arm64-v8a': 183, 'x86_64': 62}[abi]):
        sys.exit(f'Native library ELF machine mismatch: {abi}')
print(f'DEX definitions and native ELF verified: {len(classes)} classes, {abi}')
