#!/usr/bin/env python3
"""Prepare exact public FV-1 core and NumberZ library inputs; never run an engine."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tarfile
import urllib.request
from pins import CORE, ARCHIVE_HASH, NUMBERZ, PROGRAM_COUNT, BANKS

ROOT = Path(__file__).resolve().parents[2]


def digest(data):
    return hashlib.sha256(data).hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--numberz-root', type=Path, default=ROOT.parent / 'numberz')
    p.add_argument('--output', type=Path, default=ROOT / 'device-build/numberz')
    p.add_argument('--archive', type=Path)
    p.add_argument('--update-assets', action='store_true', help='Refresh reviewed product sources, images and metadata')
    a = p.parse_args()
    out = a.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    archive = a.archive or out / 'upstream.tar.gz'
    if not archive.exists():
        with urllib.request.urlopen(f'https://codeload.github.com/Roth-Amplification-Ltd/Spin-FV-1-Emulator/tar.gz/{CORE}', timeout=60) as r:
            archive.write_bytes(r.read())
    if digest(archive.read_bytes()) != ARCHIVE_HASH:
        raise ValueError('FV-1 source archive checksum differs')
    prefix = 'Spin-FV-1-Emulator-' + CORE + '/'
    with tarfile.open(archive) as tar:
        for name in ['src/core/engine.cpp', 'include/fv1/fv1.h', 'LICENSE']:
            target = out / 'core' / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(tar.extractfile(prefix + name).read())
    def read(path):
        return subprocess.check_output(['git', '-C', str(a.numberz_root), 'show', NUMBERZ + ':' + path])
    catalog = json.loads(read('programs/controls.json'))
    provenance = json.loads(read('programs/library-provenance.json'))
    records = []
    for bank in BANKS:
        manifest = json.loads(read(f'banks/library-{bank}.json'))
        for slot, entry in enumerate(manifest['slots']):
            source = entry['source']
            if any(r['source'] == source for r in records):
                if not entry.get('reuse'):
                    raise ValueError('Unexpected duplicate program: ' + source)
                continue
            metadata = dict(catalog[source.removeprefix('programs/')])
            content = read(source)
            if digest(content) != metadata['sourceSha256']:
                raise ValueError('NumberZ source checksum differs: ' + source)
            target = out / source
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(content)
            image = target.with_suffix('.bin')
            subprocess.run([str(a.numberz_root / '.venv/bin/asfv1'), '-s', str(target), str(image)], check=True, capture_output=True)
            binary = image.read_bytes()
            if len(binary) != 512 or digest(binary) != metadata['programSha256']:
                raise ValueError('NumberZ program checksum differs: ' + source)
            metadata.update(bank='character' if bank == 'atmospheres' else bank, slot=slot, source=source, image=list(binary))
            records.append(metadata)
    if len(records) != PROGRAM_COUNT or len({r['id'] for r in records}) != PROGRAM_COUNT:
        raise ValueError(f'Expected exactly the reviewed {PROGRAM_COUNT} programs')
    (out / 'catalog.json').write_text(json.dumps({'revision': NUMBERZ, 'core': CORE, 'programs': records}, indent=2) + '\n')
    (out / 'provenance.json').write_text(json.dumps(provenance, indent=2) + '\n')
    for notice in {p['notice'] for p in provenance}:
        target = out / notice
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(read(notice))
    rows = ',\n'.join('{' + ','.join(map(str, r['image'])) + '}' for r in records)
    (out / 'programs.h').write_text('// Generated from pinned NumberZ library.\n#pragma once\n#include <cstdint>\nnamespace gr1_numberz {\nconstexpr unsigned kProgramCount = ' + str(PROGRAM_COUNT) + ';\nconstexpr uint8_t kPrograms[kProgramCount][512] = {\n' + rows + '\n};\n}\n')
    identity = out / 'stereo-through.spn'
    identity.write_bytes(read('programs/stereo-through.spn'))
    subprocess.run([str(a.numberz_root / '.venv/bin/asfv1'), '-s', str(identity), str(identity.with_suffix('.bin'))], check=True, capture_output=True)
    if a.update_assets:
        assets = ROOT / 'ui/assets/numberz'
        assets.mkdir(parents=True, exist_ok=True)
        (assets / 'programs.bin').write_bytes(bytes(v for record in records for v in record['image']))
        metadata = [{k: v for k, v in record.items() if k != 'image'} for record in records]
        (assets / 'catalog.json').write_text(json.dumps({'revision': NUMBERZ, 'core': CORE, 'programs': metadata}, indent=2) + '\n')
        for record in records:
            target = ROOT / 'tools/numberz' / record['source']
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes((out / record['source']).read_bytes())
        for notice in {p['notice'] for p in provenance}:
            target = ROOT / 'tools/numberz' / notice
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes((out / notice).read_bytes())
        (ROOT / 'tools/numberz/provenance.json').write_bytes((out / 'provenance.json').read_bytes())
        (ROOT / 'tools/numberz/LICENSE.core').write_bytes((out / 'core/LICENSE').read_bytes())
        (ROOT / 'tools/numberz/stereo-through.spn').write_bytes(identity.read_bytes())
        (ROOT / 'tools/numberz/stereo-through.bin').write_bytes(identity.with_suffix('.bin').read_bytes())
    print(f'NumberZ: {len(records)} source/image hashes verified; {out}')


if __name__ == '__main__':
    main()
