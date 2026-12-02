#!/usr/bin/env python3
"""Compile only the pinned public NumberZ audio bridge, locally or for ARM."""
import argparse
import hashlib
from pathlib import Path
import subprocess
import sys

from native_programs import generate

ROOT = Path(__file__).resolve().parents[2]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--inputs', type=Path, default=ROOT / 'device-build/numberz')
    p.add_argument('--output', type=Path, required=True)
    p.add_argument('--cross', action='store_true')
    p.add_argument('--sanitize-probe', action='store_true', help='Build/run the silent ASan/UBSan probe in Linux')
    p.add_argument('--capacity-probe', action='store_true', help='Build full-rate public-only capacity measurement executable')
    p.add_argument('--core-library', action='store_true', help='Build the public core C API for state/debug comparisons')
    p.add_argument('--conformance-probe', action='store_true', help='Build the independent-library core differential executable')
    p.add_argument('--interpreter-only', action='store_true', help='Compile the current interpreter without native programs')
    p.add_argument('--native-trace', action='store_true', help='Instrument core-library builds to verify native dispatch')
    p.add_argument('--reference-core', action='store_true', help='With --core-library, compile verified unmodified upstream')
    p.add_argument('--matrix-probe', action='store_true', help='Build public-only serial/parallel matrix prototype')
    p.add_argument('--lto', action='store_true', default=True, help='Enable link-time optimization (default)')
    p.add_argument('--no-lto', dest='lto', action='store_false', help='Disable LTO for a measured comparison')
    a = p.parse_args()
    if sum([a.capacity_probe, a.matrix_probe, a.sanitize_probe, a.core_library, a.conformance_probe]) > 1:
        p.error('Select one probe')
    if a.reference_core and not a.core_library:
        p.error('--reference-core requires --core-library')
    inputs, output = a.inputs.resolve(), a.output.resolve()
    if a.native_trace and (not a.core_library or a.reference_core or a.interpreter_only):
        p.error('--native-trace requires a candidate --core-library')
    if not (a.reference_core or a.interpreter_only):
        generated = inputs / 'core/src/core/native-programs.inc'
        expected = generate((ROOT / 'ui/assets/numberz/programs.bin').read_bytes())
        if not generated.is_file() or generated.read_bytes() != expected:
            p.error('Native programs differ from the current catalog; rerun prepare.py')
    output.parent.mkdir(parents=True, exist_ok=True)
    if a.sanitize_probe:
        if a.cross:
            p.error('Sanitizer probe uses the native Linux public DSP only')
        command = ['docker', 'run', '--rm', '-v', f'{ROOT}/tools:/tools:ro',
                   '-v', f'{inputs}:/inputs:ro', '-v', f'{output.parent}:/out',
                   'gr1-rust-build:1.90.0', 'g++', '-std=c++20', '-O1', '-g',
                   '-fwrapv', '-pthread', '-fsanitize=address,undefined', '-fno-sanitize-recover=all',
                   *(['-DFV1_INTERPRETER_ONLY'] if a.interpreter_only else []),
                   '-I/inputs/core/include', '-I/inputs', '/tools/numberz/probe.cc',
                   '/inputs/core/src/core/engine.cpp', '-o', '/out/' + output.name]
        subprocess.run(command, check=True)
        subprocess.run(['docker', 'run', '--rm', '-v', f'{output.parent}:/out:ro',
                        'gr1-rust-build:1.90.0', '/out/' + output.name], check=True)
        return
    flags = ['-std=c++20', '-O3', '-fwrapv', '-pthread', '-fno-exceptions', '-fno-rtti',
             '-fno-sized-deallocation', '-fPIC', '-shared', '-fvisibility=hidden']
    source = 'core_conformance.cc' if a.conformance_probe else 'matrix_probe.cc' if a.matrix_probe else 'capacity_probe.cc' if a.capacity_probe else 'processor.cc'
    core = inputs / ('reference-engine.cpp' if a.reference_core else 'core/src/core/engine.cpp')
    if a.interpreter_only:
        flags.append('-DFV1_INTERPRETER_ONLY')
    if a.native_trace:
        flags.append('-DFV1_NATIVE_TRACE')
    if a.core_library:
        flags.remove('-fvisibility=hidden')
    if a.capacity_probe or a.matrix_probe or a.conformance_probe:
        flags.remove('-shared')
    if a.lto:
        flags += ['-flto']
        if a.cross or sys.platform != 'darwin': flags += ['-fno-semantic-interposition']
    if a.cross:
        command = ['docker', 'run', '--rm', '-v', f'{ROOT}/device-build/sysroot:/sysroot:ro',
                   '-v', f'{ROOT}/tools:/tools:ro', '-v', f'{inputs}:/inputs:ro',
                   '-v', f'{output.parent}:/out', 'gr1-rust-build:1.90.0',
                   'arm-linux-gnueabihf-g++', '--sysroot=/sysroot',
                   '-B/sysroot/usr/lib/arm-linux-gnueabihf/',
                   '-L/sysroot/lib/arm-linux-gnueabihf', '-L/sysroot/usr/lib/arm-linux-gnueabihf',
                   '-Wl,-rpath-link,/sysroot/lib/arm-linux-gnueabihf:/sysroot/usr/lib/arm-linux-gnueabihf',
                   '-mcpu=cortex-a53', '-mfpu=neon-fp-armv8', '-mfloat-abi=hard', *flags,
                   '-I/inputs/core/include', '-I/inputs', *([] if a.core_library else ['/tools/numberz/' + source]),
                   *([] if a.conformance_probe else ['/inputs/' + str(core.relative_to(inputs))]),
                   '-nodefaultlibs', '/sysroot/usr/lib/arm-linux-gnueabihf/libstdc++.so.6',
                   '-Wl,--no-as-needed', '-lpthread', *(['-ldl'] if a.conformance_probe else []), '-lc', '-lm', '-lgcc_s', '-lgcc', '-o', '/out/' + output.name]
    else:
        command = ['c++', *flags, '-I' + str(inputs / 'core/include'), '-I' + str(inputs),
                   *([] if a.core_library else [str(ROOT / 'tools/numberz' / source)]), *([] if a.conformance_probe else [str(core)]),
                   *(['-ldl'] if a.conformance_probe and sys.platform!='darwin' else []),
                   '-o', str(output)]
    subprocess.run(command, check=True)
    print(f'{output}: SHA256 {hashlib.sha256(output.read_bytes()).hexdigest()}')


if __name__ == '__main__':
    main()
