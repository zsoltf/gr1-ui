#!/usr/bin/env python3
"""Build a silent standalone Rings probe; never load the GR-1 sound engine."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tarfile

ROOT = Path(__file__).resolve().parents[2]
REVISION = 'f4cfa7697095a28d292bff758beb51deb49b5a86'
STMLIB_REVISION = 'e3bd7c9cc00e4364166f9905c0509b6ffd0535ec'
SOURCES = [
    'rings/dsp/part.cc', 'rings/dsp/fm_voice.cc', 'rings/dsp/resonator.cc',
    'rings/dsp/string.cc', 'rings/resources.cc', 'stmlib/dsp/units.cc',
    'stmlib/utils/random.cc',
]
STREAMS_SOURCES = [
    'streams/compressor.cc', 'streams/vactrol.cc', 'streams/follower.cc',
    'streams/svf.cc', 'streams/resources.cc',
]
MOTION_SOURCES = [
    'tides2/poly_slope_generator.cc', 'tides2/resources.cc',
    'marbles/ramp/ramp_extractor.cc',
    'marbles/random/discrete_distribution_quantizer.cc',
    'marbles/random/output_channel.cc',
    'marbles/random/quantizer.cc', 'marbles/random/t_generator.cc',
    'marbles/random/x_y_generator.cc', 'marbles/resources.cc',
]


def git(source, *args):
    return subprocess.check_output(['git', '-C', str(source), *args], text=True).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source-root', type=Path, required=True,
                        help='Pinned eurorack checkout with its stmlib submodule')
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--interpreter-only', action='store_true', help='Build NumberZ with the interpreter for every program')
    parser.add_argument('--symbols', action='store_true', help='Retain optimized diagnostic symbols')
    parser.add_argument('--cross', action='store_true', help='ARM build using the existing Docker image/sysroot')
    parser.add_argument('--library', action='store_true', help='Build private C ABI processor library')
    parser.add_argument('--path', action='store_true', help='Build the complete streaming path probe')
    parser.add_argument('--sanitize', action='store_true', help='Local ASan/UBSan check build')
    parser.add_argument('--lto', action='store_true', default=None, help='Enable link-time optimization')
    parser.add_argument('--no-lto', dest='lto', action='store_false', help='Disable LTO for a measured comparison')
    parser.add_argument('--motion', action='store_true', help='Build original Tides/Marbles source probe')
    parser.add_argument('--streams', action='store_true', help='Build silent original Streams/software VCFA probe')
    parser.add_argument('--postfx', action='store_true', help='Build the fixed post-effects chain probe')
    parser.add_argument('--graph', action='store_true', help='Exercise the production saved audio graph consumer')
    parser.add_argument('--dual', action='store_true', help='Build silent dual Rings/matrix/filter cost probe')
    args = parser.parse_args()
    if sum([args.motion, args.path, args.library, args.dual, args.streams, args.postfx, args.graph]) > 1:
        parser.error('select only one probe or library')
    if args.cross and args.sanitize:
        parser.error('--sanitize is local only')
    harness = 'audio_graph_probe.cc' if args.graph else 'post_fx_probe.cc' if args.postfx else 'streams_probe.cc' if args.streams else 'dual_probe.cc' if args.dual else ('motion_probe.cc' if args.motion else ('processor.cc' if args.library else ('path_probe.cc' if args.path else 'probe.cc')))
    with_motion = args.motion or args.library or args.path or args.dual or args.graph
    sources = STREAMS_SOURCES if args.streams else SOURCES + (MOTION_SOURCES if with_motion else [])
    if args.postfx or args.library or args.path or args.graph:
        sources += STREAMS_SOURCES
    with_numberz = args.postfx or args.library or args.path or args.graph
    numberz = ROOT / 'device-build/numberz'
    if with_numberz:
        subprocess.run([sys.executable, str(ROOT / 'tools/numberz/prepare.py')], check=True)
    source = args.source_root.resolve()
    output = args.output.resolve()
    if git(source, 'rev-parse', 'HEAD') != REVISION:
        raise ValueError('Rings source revision differs')
    if git(source / 'stmlib', 'rev-parse', 'HEAD') != STMLIB_REVISION:
        raise ValueError('stmlib source revision differs')
    for checkout, paths in [(source, ['rings', 'stmlib'] + (['tides2', 'marbles'] if with_motion else []) + (['streams'] if args.streams or args.postfx or args.library or args.path or args.graph else [])), (source / 'stmlib', ['.'])]:
        subprocess.run(['git', '-C', str(checkout), 'diff', '--exit-code', 'HEAD', '--', *paths], check=True)
    if any(not (source / name).is_file() for name in sources):
        raise ValueError('Incomplete source checkout')
    output.parent.mkdir(parents=True, exist_ok=True)
    flags = ['-std=c++11', '-O3', '-fno-math-errno', '-fno-trapping-math', '-DTEST', '-fno-exceptions', '-fno-rtti']
    if args.streams or args.postfx or args.library or args.path or args.graph:
        # Match embedded fixed-point two's-complement arithmetic, including
        # defined C++20 signed shifts. Do not mutate the pinned source checkout.
        flags[0] = '-std=c++20'
        flags += ['-fwrapv', '-fno-threadsafe-statics']
    if with_numberz:
        flags += ['-fno-sized-deallocation', '-pthread']
    use_lto = with_numberz if args.lto is None else args.lto
    if use_lto:
        flags += ['-flto']
        if args.cross or sys.platform != 'darwin': flags += ['-fno-semantic-interposition']
    if args.interpreter_only:
        if not with_numberz:
            parser.error('--interpreter-only requires a NumberZ consumer')
        flags += ['-DFV1_INTERPRETER_ONLY']
    if args.symbols: flags += ['-g']
    if args.library or args.graph:
        # Only preparation allocates; convert allocation failure to a C status.
        flags += ['-fexceptions']
    if args.graph and (args.cross or sys.platform != 'darwin'):
        flags += ['-DGR1_GRAPH_WRAP_ALLOC', *['-Wl,--wrap=' + f for f in ['malloc', 'calloc', 'realloc', 'free', 'pthread_mutex_lock', 'pthread_cond_wait']]]
    if args.library:
        flags += ['-fPIC', '-shared', '-fvisibility=hidden']
    if args.sanitize:
        flags += ['-O1', '-g', '-fsanitize=address,undefined', '-fno-sanitize-recover=all', '-fno-omit-frame-pointer']
    if args.cross:
        sysroot = ROOT / 'device-build/sysroot'
        if not (sysroot / 'lib/arm-linux-gnueabihf/libc.so.6').is_file():
            raise ValueError('Prepare the existing GR-1 sysroot before cross-building')
        command = [
            'docker', 'run', '--rm',
            '-v', f'{sysroot}:/sysroot:ro', '-v', f'{source}:/core:ro',
            '-v', f'{ROOT / "tools"}:/tools:ro',
            *(['-v', f'{numberz}:/numberz:ro'] if with_numberz else []),
            '-v', f'{output.parent}:/out', 'gr1-rust-build:1.90.0',
            'arm-linux-gnueabihf-g++', '--sysroot=/sysroot',
            '-B/sysroot/usr/lib/arm-linux-gnueabihf/',
            '-L/sysroot/lib/arm-linux-gnueabihf', '-L/sysroot/usr/lib/arm-linux-gnueabihf',
            '-Wl,-rpath-link,/sysroot/lib/arm-linux-gnueabihf:/sysroot/usr/lib/arm-linux-gnueabihf',
            '-mcpu=cortex-a53', '-mfpu=neon-fp-armv8', '-mfloat-abi=hard',
            *flags, '-I/core', '/tools/rings/' + harness,
            *(['-I/numberz/core/include', '-I/numberz', '/numberz/core/src/core/engine.cpp'] if with_numberz else []),
            *(['/tools/rings/marbles_lag.cc'] if with_motion else []),
            *['/core/' + name for name in sources],
            '-nodefaultlibs', *(['/sysroot/usr/lib/arm-linux-gnueabihf/libstdc++.so.6'] if with_numberz else []),
            *(['-Wl,--no-as-needed', '-lpthread'] if with_numberz else []),
            '-lc', '-lm', '-lgcc_s', '-lgcc', '-o', '/out/' + output.name,
        ]
    else:
        command = [os.environ.get('CXX', 'c++'), *flags, '-I' + str(source), str(ROOT / 'tools/rings' / harness),
                   *(['-I' + str(numberz / 'core/include'), '-I' + str(numberz), str(numberz / 'core/src/core/engine.cpp')] if with_numberz else []),
                   *([str(ROOT / 'tools/rings/marbles_lag.cc')] if with_motion else []),
                   *[str(source / name) for name in sources], '-o', str(output)]
    subprocess.run(command, check=True)
    if args.library:
        # Preserve each distinct upstream copyright/permission header used by
        # this DSP tree; no proprietary engine content is included.
        headers = set()
        for folder in [source/'rings/dsp', source/'stmlib/dsp', source/'stmlib/utils',source/'tides2',source/'marbles',source/'streams']:
            for path in sorted(folder.rglob('*')):
                if path.suffix not in ('.h','.cc','.c'): continue
                lines=[]
                for line in path.read_text(errors='replace').splitlines():
                    if not line.startswith('//'): break
                    lines.append(line[2:].lstrip())
                header='\n'.join(lines).strip()
                if 'Copyright' in header: headers.add(header)
        (output.parent/'RINGS-DSP-LICENSE.txt').write_text(
            f'Original Rings, Tides 2, Marbles and Streams DSP by Emilie Gillet. eurorack {REVISION}; stmlib {STMLIB_REVISION}.\nMarbles lag interpolation has an exact-endpoint guard in tools/rings/marbles_lag.cc; the post-effects Griesinger reverb scales Rings delay taps to 44.1 kHz in tools/rings/post_fx.h.\n\n'+
            '\n\n'.join(sorted(headers))+'\n')
        notices = [ROOT/'tools/numberz/LICENSE.core',
                   *sorted((ROOT/'tools/numberz/programs/licenses').iterdir())]
        (output.parent/'NUMBERZ-LICENSE.txt').write_text(
            'NumberZ uses Spin FV-1 Emulator under MPL-2.0, with local native catalog and interpreter optimizations.\n'
            'The pinned source and core-performance.patch record the modification.\n'
            'Exact core and program sources are in NUMBERZ-SOURCE.tar.gz.\n'
            'Program source/provenance and each imported license remain separate.\n\n'+
            '\n\n'.join(p.read_text() for p in notices))
        with tarfile.open(output.parent/'NUMBERZ-SOURCE.tar.gz', 'w:gz') as archive:
            for name in ['src/core/engine.cpp', 'src/core/native-programs.inc', 'include/fv1/fv1.h', 'LICENSE']:
                archive.add(numberz/'core'/name, arcname='core/'+name)
            archive.add(numberz/'reference-engine.cpp', arcname='core/reference-engine.cpp')
            for path in sorted((ROOT/'tools/numberz').rglob('*')):
                if path.is_file() and '__pycache__' not in path.parts:
                    archive.add(path, arcname='numberz/'+str(path.relative_to(ROOT/'tools/numberz')))
            archive.add(ROOT/'tools/dsp/converter.h', arcname='dsp/converter.h')
            archive.add(ROOT/'tools/dsp/converter_check.cc', arcname='dsp/converter_check.cc')
            archive.add(ROOT/'tools/dsp/matrix.h', arcname='dsp/matrix.h')
            archive.add(numberz/'programs.h', arcname='numberz/programs.h')
            for name in ['catalog.json', 'programs.bin']:
                archive.add(ROOT/'ui/assets/numberz'/name, arcname='assets/'+name)
    print(f'{"Streams controllers" if args.streams else "Rings"} {REVISION}, stmlib {STMLIB_REVISION}')
    print(f'{output}: {output.stat().st_size} bytes; SHA256 {hashlib.sha256(output.read_bytes()).hexdigest()}')


if __name__ == '__main__':
    main()
