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
# Phoenix runs as a child so that an error or a crash falls back to stock.
LAUNCHER = b'''#!/bin/sh
trap '' USR1 USR2
cd /home/sysop/GR-1/grui || exit 1
stock() { exec /bin/sh ./run-stock.sh; }
detail=/dev/shm/gr1-phoenix-detail.txt
rm -f "$detail"
fail() {
    log=/dev/shm/gr1-phoenix-log.txt
    {
        echo "$1"
        echo 'Please attach this file to an issue at https://github.com/zsoltf/gr1-ui/issues.'
        echo
        cat gr1-ui/SOURCE_REVISION 2>/dev/null || true
        if [ -r /proc/device-tree/model ]; then
            tr -d '[:cntrl:]' < /proc/device-tree/model
            echo
        fi
        cat /etc/rpi-issue /etc/debian_version 2>/dev/null || true
        uname -a
        grep -E '^(Hardware|Revision|Model|model name)' /proc/cpuinfo 2>/dev/null || true
        ls /media/internal /media/internal/user/perf 2>/dev/null || true
        grep -E 'mmcblk| /media' /proc/mounts 2>/dev/null || true
        if [ -s "$detail" ]; then
            echo
            cat "$detail"
        fi
        echo
        journalctl -b -u rungr.service --no-pager -o cat 2>/dev/null | tail -n 200 || true
        echo
        dmesg 2>/dev/null | tail -n 30 || true
    } > "$log" 2>&1
    for drive in /media/usb/.usb0 /media/usb/.usb1 /media/usb/.usb2 /media/usb/.usb3; do
        ! grep -q " $drive " /proc/mounts || cp "$log" "$drive/gr1-phoenix-log.txt" 2>/dev/null || true
    done
    cp "$log" /media/internal/gr1-phoenix-log.txt 2>/dev/null || true
    sync
    stock
}
# usbmount mounts a stick about five seconds after this service starts, and
# skips EFI partitions on GPT sticks. Wait until each attached USB disk has at
# least one mounted volume, up to 10 seconds, so a stick receives any log too.
pending() {
    for disk in /sys/block/sd*; do
        [ -e "$disk" ] || continue
        grep -q "^/dev/${disk##*/}[0-9]* " /proc/mounts || return 0
    done
    return 1
}
attempt=0
while :; do
    waiting=0
    pending && waiting=1
    for drive in /media/usb/.usb0 /media/usb/.usb1 /media/usb/.usb2 /media/usb/.usb3; do
        if [ -f "$drive/gr1-use-original.txt" ]; then
            if [ -f /media/internal/gr1-phoenix-log.txt ] && [ ! -f "$drive/gr1-phoenix-log.txt" ] && grep -q " $drive " /proc/mounts; then
                cp /media/internal/gr1-phoenix-log.txt "$drive/gr1-phoenix-log.txt" 2>/dev/null || true
                sync
            fi
            stock
        fi
    done
    attempt=$((attempt + 1))
    [ "$waiting" = 1 ] && [ "$attempt" -le 10 ] || break
    sleep 1
done
arch=$(uname -m)
case "$arch" in
    armv7l|armv8l|aarch64) ;;
    *) fail "GR-1 Phoenix requires an ARMv7/ARMv8 kernel (found $arch); the original interface was started." ;;
esac
# Support the same GR-1 boards official firmware 3.4.4's get_hardware_revision
# accepts (Pi 3B, Pi 3B+, Pi 4B, CM3, CM3+ and Zero 2, all ARMv8); any other
# board logs its model/revision and starts the original interface.
model=$(tr -d '[:cntrl:]' < /proc/device-tree/model 2>/dev/null || true)
rev=$(sed -n 's/^Revision[[:space:]]*:[[:space:]]*//p' /proc/cpuinfo 2>/dev/null | tr '[:upper:]' '[:lower:]' | head -n 1)
board_ok=0
case "$model" in
    *'Raspberry Pi 3 Model B'*|*'Raspberry Pi 4 Model B'*|*'Raspberry Pi Compute Module 3'*|*'Raspberry Pi Zero 2'*)
        board_ok=1 ;;
esac
case "$rev" in
    *a02082|*a22082|*a32082|*a52082|*a22083|*a020d3|*a020d4|*a020a0|*a220a0|*a02100|*902120|*[abcd]0311[1245])
        board_ok=1 ;;
esac
[ "$board_ok" = 1 ] || fail "GR-1 Phoenix does not support this board (${model:-unknown}, revision ${rev:-unknown}); the original interface was started."
# An update file on a stick never decides the boot: Phoenix offers it and
# installs it itself (System > Firmware).
if ! (cd gr1-ui && sha256sum -c SHA256SUMS >"$detail" 2>&1); then
    fail 'GR-1 Phoenix runtime file check failed; the original interface was started.'
fi
rm -f "$detail"
GR1_PHOENIX_ERROR_FILE="$detail" ./gr1-ui/run-device.sh --data-root /media/internal
status=$?
# A quit, or a stop from outside such as shutdown, ends here. An error or a
# crash leaves Phoenix's log on the sticks and internal storage, then starts
# the original interface instead of a blank screen.
case $status in 0|129|130|137|143) exit 0 ;; esac
reason="status $status"
case $status in
    127) reason="status 127 (missing executable or shared library)"; ldd gr1-ui/gr1-ui >>"$detail" 2>&1 || true ;;
    132) reason="status 132 (SIGILL: unsupported CPU instruction)" ;;
    134) reason="status 134 (SIGABRT)" ;;
    139) reason="status 139 (SIGSEGV)" ;;
esac
sleep 1
fail "GR-1 Phoenix stopped ($reason); the original interface was started."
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
