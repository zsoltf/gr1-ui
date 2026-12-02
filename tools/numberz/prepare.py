#!/usr/bin/env python3
"""Prepare pinned public core and checked NumberZ assets without a sibling repo."""
import argparse
import hashlib
import json
import subprocess
from pathlib import Path
import tarfile
import urllib.request
from native_programs import generate
from pins import CORE, ARCHIVE_HASH, NUMBERZ, PROGRAM_COUNT

ROOT = Path(__file__).resolve().parents[2]


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    if not path.exists() or path.read_bytes() != data:
        path.write_bytes(data)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--output', type=Path, default=ROOT / 'device-build/numberz')
    p.add_argument('--archive', type=Path)
    a = p.parse_args()
    out = a.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    archive = out / 'upstream.tar.gz'
    if a.archive:
        write(archive, a.archive.read_bytes())
    if not archive.exists():
        with urllib.request.urlopen(f'https://codeload.github.com/Roth-Amplification-Ltd/Spin-FV-1-Emulator/tar.gz/{CORE}', timeout=60) as response:
            archive.write_bytes(response.read())
    if hashlib.sha256(archive.read_bytes()).hexdigest() != ARCHIVE_HASH:
        raise ValueError('FV-1 source archive checksum differs')
    with tarfile.open(archive) as tar:
        for name in ['src/core/engine.cpp', 'include/fv1/fv1.h', 'LICENSE']:
            write(out / 'core' / name, tar.extractfile('Spin-FV-1-Emulator-' + CORE + '/' + name).read())
    # Rebuild from the verified upstream bytes on every preparation. Preserve
    # those bytes for exact-state differential checks; patch only the local copy.
    engine = out / 'core/src/core/engine.cpp'
    write(out / 'reference-engine.cpp', engine.read_bytes())
    subprocess.run(['patch', '--batch', '--fuzz=0', '-p1', '-i',
                    str(ROOT / 'tools/numberz/core-performance.patch')],
                   cwd=out / 'core', check=True)
    assets = ROOT / 'ui/assets/numberz'
    catalog = json.loads((assets / 'catalog.json').read_text())
    images = (assets / 'programs.bin').read_bytes()
    if catalog['core'] != CORE or catalog['revision'] != NUMBERZ or len(catalog['programs']) != PROGRAM_COUNT or len(images) != PROGRAM_COUNT * 512:
        raise ValueError('NumberZ input identity differs')
    for n, entry in enumerate(catalog['programs']):
        data = images[n * 512:(n + 1) * 512]
        source = ROOT / 'tools/numberz' / entry['source']
        if hashlib.sha256(data).hexdigest() != entry['programSha256'] or hashlib.sha256(source.read_bytes()).hexdigest() != entry['sourceSha256']:
            raise ValueError('NumberZ source/image mismatch: ' + entry['id'])
        entry['image'] = list(data)
    # Selection keys and executable instructions come from the same verified bytes.
    write(engine.with_name('native-programs.inc'), generate(images))
    write(out / 'catalog.json', (json.dumps(catalog, indent=2) + '\n').encode())
    rows = ',\n'.join('{' + ','.join(map(str, e['image'])) + '}' for e in catalog['programs'])
    write(out / 'programs.h', ('// Generated from pinned NumberZ library.\n#pragma once\n#include <cstdint>\nnamespace gr1_numberz {\nconstexpr unsigned kProgramCount = ' + str(PROGRAM_COUNT) + ';\nconstexpr uint8_t kPrograms[kProgramCount][512] = {\n' + rows + '\n};\n}\n').encode())
    write(out / 'stereo-through.bin', (ROOT / 'tools/numberz/stereo-through.bin').read_bytes())
    print(f'NumberZ: core archive,{PROGRAM_COUNT} source/image hashes verified; {out}')


if __name__ == '__main__':
    main()
