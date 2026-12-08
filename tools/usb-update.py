#!/usr/bin/env python3
"""Prepare a private stock-updater archive without executing vendor software."""
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import tarfile

spec = importlib.util.spec_from_file_location('prepare_core', Path(__file__).with_name('prepare-core.py'))
core = importlib.util.module_from_spec(spec)
spec.loader.exec_module(core)

RECOVERY_NAME = 'gr1-use-original.txt'
RECOVERY_TEXT = b'Keep this file, named gr1-use-original.txt, in the root of a USB stick to start\nthe original GR-1 interface. Remove it and restart to start GR-1 Phoenix again.\n'

# Stock's /root/rungr.new still performs the hardware setup and calls run.sh.
# Select exactly one host, before either host opens audio or the panel UART.
LAUNCHER = b'''#!/bin/sh
trap '' USR1 USR2
cd /home/sysop/GR-1/grui || exit 1
stock() { exec /bin/sh ./run-stock.sh; }
case "$(uname -m)" in armv7l) ;; *) stock ;; esac
# Pi 3 Model B and Model B Plus share the Cortex-A53 the build targets; any
# other board keeps the original interface.
grep -q 'Raspberry Pi 3 Model B' /proc/device-tree/model || stock
# usbmount mounts a stick about five seconds after this service starts. Wait
# while an attached USB disk or partition is not mounted yet, up to 30 seconds.
pending() {
    for disk in /sys/block/sd*; do
        [ -e "$disk" ] || continue
        parts=$(ls -d "$disk"/sd* 2>/dev/null) || parts=$disk
        for part in $parts; do
            grep -q "^/dev/${part##*/} " /proc/mounts || return 0
        done
    done
    return 1
}
attempt=0
while :; do
    waiting=0
    pending && waiting=1
    for drive in /media/usb/.usb0 /media/usb/.usb1 /media/usb/.usb2 /media/usb/.usb3; do
        [ ! -f "$drive/gr1-use-original.txt" ] || stock
    done
    attempt=$((attempt + 1))
    [ "$waiting" = 1 ] && [ "$attempt" -le 30 ] || break
    sleep 1
done
# An update file on a stick never decides the boot: Phoenix offers it and
# installs it itself (System > Firmware).
(cd gr1-ui && sha256sum -c SHA256SUMS >/dev/null 2>&1) || stock
exec ./gr1-ui/run-device.sh --data-root /media/internal
'''

RUNTIME = (
    'gr1-ui', 'gr1-nes-worker', 'lib/fceumm_libretro.so',
    'nes/fceumm-source.tar.gz', 'nes/bridge.c', 'nes/ppu-palette-cache.patch', 'nes/COPYING',
    'run-device.sh', 'lib/libSDL2-2.0.so.0', 'lib/libgr.so.1.0.1',
    'lib/libgr1-resonator.so', 'lib/RINGS-DSP-LICENSE.txt',
    'lib/NUMBERZ-LICENSE.txt', 'lib/NUMBERZ-SOURCE.tar.gz',
    'fonts/DejaVuSans.ttf', 'fonts/DejaVuSans-Bold.ttf', 'fonts/DejaVuSansCondensed.ttf',
    'FONT-LICENSE.txt', 'FONT-LICENSE-DejaVu-2.37.txt', 'SDL-LICENSE.txt',
    'LICENSE', 'COPYRIGHT', 'THIRD-PARTY-NOTICES.md', 'DEPENDENCY-LICENSES.txt',
    'SOURCE_REVISION',
)


def prepare(download, firmware, output):
    payload = core.prepare_files(download, firmware)
    revision = payload['SOURCE_REVISION'][0].decode().strip()
    files = {}
    with tarfile.open(firmware) as archive:
        for member in archive:
            name = member.name
            if name.startswith('/') or any(p in ('', '.', '..') for p in name.split('/')):
                raise ValueError('Unexpected official archive path')
            if member.isdir():
                continue
            if not member.isfile() or name in files:
                raise ValueError('Unexpected official archive entry')
            files[name] = (archive.extractfile(member).read(), member.mode)
    if 'grui/run-stock.sh' in files or any(n.startswith('grui/gr1-ui/') for n in files):
        raise ValueError('Expected an unmodified official firmware archive')
    files['grui/run-stock.sh'] = files['grui/run.sh']
    files['grui/run.sh'] = (LAUNCHER, 0o755)
    runtime = {name: payload[name] for name in RUNTIME}
    sums = ''.join(f'{hashlib.sha256(data).hexdigest()}  {name}\n'
                   for name, (data, _) in sorted(runtime.items())).encode()
    runtime['SHA256SUMS'] = (sums, 0o644)
    files.update({'grui/gr1-ui/' + name: value for name, value in runtime.items()})
    files['grui/GR1_UI_USB.json'] = (json.dumps({
        'firmware': '3.4.4', 'source_revision': revision,
        'recovery_file': RECOVERY_NAME,
        'hardware_tested': False,
    }, indent=2).encode() + b'\n', 0o644)
    with output.open('xb') as destination, tarfile.open(fileobj=destination, mode='w:gz', format=tarfile.USTAR_FORMAT) as archive:
        for name, (data, mode) in sorted(files.items()):
            member = tarfile.TarInfo(name)
            member.size, member.mode = len(data), mode
            archive.addfile(member, io.BytesIO(data))
    return {
        'filename': f'gr1_firmware_3.4.4_ui_{revision[:7]}.tgz',
        'packageSha256': hashlib.sha256(output.read_bytes()).hexdigest(),
        'engineSha256': hashlib.sha256(payload[core.bundle.ENGINE][0]).hexdigest(),
        'sourceRevision': revision,
    }
