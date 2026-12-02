#!/usr/bin/env python3
"""Build the isolated FCEUmm worker; never execute a synth or open audio."""
import argparse
import hashlib
from pathlib import Path
import platform
import shutil
import subprocess
import tarfile
import urllib.request

REVISION = 'ac0d00a7fc01166f84c7bac01d1084ebfd2b865e'
SHA256 = '364affeeea3d91ab8de4ef2a333cb0ca4d7d8e8992e94366a270b32e309485ca'
ROOT = Path(__file__).resolve().parents[2]
PPU_ORIGINAL_SHA256 = '4d761729bc871c7ad8d86f32f49db876d7cc58c0c5f91e500586c1cfa2cc6d15'
PPU_PATCHED_SHA256 = 'c8f8de8eedb0c1f21b9e9648c707819bd0ba71e15cc4989606a713eb11d92db0'


def apply_core_patch(source):
    ppu = source / 'src/ppu.c'
    digest = hashlib.sha256(ppu.read_bytes()).hexdigest()
    if digest == PPU_PATCHED_SHA256:
        return
    if digest != PPU_ORIGINAL_SHA256:
        raise ValueError('Cached FCEUmm PPU differs from the pinned source/patch')
    subprocess.run(['patch', '--batch', '--forward', '-p1', '-i',
                    str(ROOT / 'tools/nes/ppu-palette-cache.patch')],
                   cwd=source, check=True)
    if hashlib.sha256(ppu.read_bytes()).hexdigest() != PPU_PATCHED_SHA256:
        raise ValueError('FCEUmm palette-cache patch result differs')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--cross', action='store_true')
    args = parser.parse_args()
    output = args.output.resolve()
    cache = output.parent / 'nes-core-build'
    cache.mkdir(parents=True, exist_ok=True)
    archive = cache / 'fceumm-source.tar.gz'
    if not archive.exists():
        url = f'https://codeload.github.com/libretro/libretro-fceumm/tar.gz/{REVISION}'
        with urllib.request.urlopen(url, timeout=60) as response:
            data = response.read(8 * 1024 * 1024)
        if hashlib.sha256(data).hexdigest() != SHA256:
            raise ValueError('FCEUmm source checksum differs')
        archive.write_bytes(data)
    if hashlib.sha256(archive.read_bytes()).hexdigest() != SHA256:
        raise ValueError('Cached FCEUmm source checksum differs')
    source = cache / ('libretro-fceumm-' + REVISION)
    if not source.exists():
        with tarfile.open(archive) as tar:
            # No links, devices or paths escaping the pinned source directory.
            for member in tar.getmembers():
                if not (member.name == source.name or member.name.startswith(source.name + '/')) or '..' in Path(member.name).parts:
                    raise ValueError('Unexpected core source path')
                if not (member.isfile() or member.isdir()):
                    raise ValueError('Unexpected core source entry')
            tar.extractall(cache)
    apply_core_patch(source)
    system = platform.system()
    make = ['make', '-j4', '-f', 'Makefile.libretro', f'GIT_VERSION={REVISION[:7]}']
    cc = str(ROOT / 'tools/device/linker.sh') if args.cross else 'cc'
    make += ['platform=rpi3' if args.cross else ('platform=osx' if system == 'Darwin' else 'platform=unix'), 'CC=' + cc]
    log = cache / 'build.log'
    with log.open('wb') as stream:
        result = subprocess.run(make, cwd=source, stdout=stream, stderr=subprocess.STDOUT)
    if result.returncode:
        raise RuntimeError(log.read_text())
    output.mkdir(parents=True, exist_ok=True)
    (output / 'lib').mkdir(exist_ok=True)
    suffix = 'dylib' if not args.cross and system == 'Darwin' else 'so'
    shutil.copyfile(source / f'fceumm_libretro.{suffix}', output / 'lib/fceumm_libretro.so')
    include = source / 'src/drivers/libretro/libretro-common/include'
    command = [cc, '-O3', '-std=gnu99', '-Wall', '-Wextra', '-I' + str(include),
               str(ROOT / 'tools/nes/bridge.c'), '-o', str(output / 'gr1-nes-worker')]
    if args.cross:
        command += ['-mcpu=cortex-a53', '-mfpu=neon-fp-armv8', '-mfloat-abi=hard']
    if args.cross or system != 'Darwin':
        command += ['-ldl']
    subprocess.run(command, check=True)
    (output / 'nes').mkdir(exist_ok=True)
    shutil.copyfile(archive, output / 'nes/fceumm-source.tar.gz')
    shutil.copyfile(ROOT / 'tools/nes/bridge.c', output / 'nes/bridge.c')
    shutil.copyfile(ROOT / 'tools/nes/ppu-palette-cache.patch',
                    output / 'nes/ppu-palette-cache.patch')
    # FCEUmm names its licence 'Copying'; Linux file systems match case exactly.
    shutil.copyfile(source / 'Copying', output / 'nes/COPYING')
    print(f'FCEUmm {REVISION[:7]}: isolated worker and core built in {output}')


if __name__ == '__main__':
    main()
