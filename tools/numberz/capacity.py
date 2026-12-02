#!/usr/bin/env python3
"""Prepare checked inputs and run the public-only, full-rate NumberZ capacity probe."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import struct
import subprocess
from pins import NUMBERZ, PROGRAM_COUNT

ROOT = Path(__file__).resolve().parents[2]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--probe', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    p.add_argument('--instances', type=int, nargs='+', default=[1, 2, 4, 8])
    a = p.parse_args()
    if any(n < 1 for n in a.instances): p.error('Instance counts must be positive')
    catalog = json.loads((ROOT / 'ui/assets/numberz/catalog.json').read_text())
    images = (ROOT / 'ui/assets/numberz/programs.bin').read_bytes()
    assert catalog['revision'] == NUMBERZ and len(catalog['programs']) == PROGRAM_COUNT
    assert len(images) == PROGRAM_COUNT * 512
    records = []
    for n, entry in enumerate(catalog['programs']):
        image = images[n * 512:(n + 1) * 512]
        assert hashlib.sha256(image).hexdigest() == entry['programSha256']
        records.append(struct.pack('<512s3f', image, *entry['defaults']))
    a.output.parent.mkdir(parents=True, exist_ok=True)
    inputs = a.output.with_suffix('.inputs.bin')
    inputs.write_bytes(b''.join(records))
    run = subprocess.run([str(a.probe.resolve()), str(inputs.resolve()), *map(str, a.instances)],
                         text=True, capture_output=True)
    a.output.with_suffix('.jsonl').write_text(run.stdout)
    if run.returncode:
        raise RuntimeError(f'Probe failed ({run.returncode}): {run.stderr}')
    rows = [json.loads(line) for line in run.stdout.splitlines()]
    summary = rows[-1]
    assert summary['programs'] == PROGRAM_COUNT and not summary['audio_opened']
    result = {'host': platform.platform(), 'numberz_revision': NUMBERZ,
              'scope': 'Public DSP only; this host CPU, not combined GR-1 headroom',
              'programs': [{k: e[k] for k in ['id', 'name', 'bank']} for e in catalog['programs']],
              'measurements': rows}
    a.output.write_text(json.dumps(result, indent=2) + '\n')
    singles = rows[:PROGRAM_COUNT]
    print(f"{PROGRAM_COUNT} full-bridge programs: {min(r['cpu_one_core_percent'] for r in singles):.3f}"
          f"-{max(r['cpu_one_core_percent'] for r in singles):.3f}% of one {platform.machine()} core")
    for row in rows[PROGRAM_COUNT:-1]:
        print(row)
    print('Heaviest measured:', catalog['programs'][summary['selected_heaviest_program']]['name'])
    print('No GR-1 capacity claim; output:', a.output)


if __name__ == '__main__':
    main()
